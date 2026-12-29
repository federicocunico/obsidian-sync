//! IPC commands exposed to the `main` window. The frontend has no other access.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::accounts::oauth::{self, OauthState};
use crate::accounts::profiles::{self, OauthClient};
use crate::accounts::validate::ValidationReport;
use crate::app_state::{AppCore, Boot};
use crate::config::{self, store, PauseReason, Profile, ProfileKind, RemoteTarget, Vault};
use crate::library::{self, LocalCheck};
use crate::obsidian::{launch, monitor, registry, uri};
use crate::rclone::runner::{CancelHandle, Engine};
use crate::sync::classify::{Preview, RunSummary};
use crate::sync::coordinator::{
    Job, JobResult, ListArgs, Rejection, RemoteEntry, Status, SyncKind, ValidateArgs,
};

type Core<'a> = State<'a, Arc<AppCore>>;
type Res<T> = Result<T, String>;

fn coord(core: &AppCore) -> Res<&crate::sync::coordinator::CoordinatorHandle> {
    core.coord
        .get()
        .ok_or_else(|| "Obsidian Manager is still starting".to_string())
}

pub fn rejection_text(r: &Rejection) -> String {
    match r {
        Rejection::Paused(p) => format!("Automatic sync is paused ({})", pause_text(*p)),
        Rejection::Skipped => "A sync is already running".into(),
        Rejection::NotConfigured => "Finish setup first".into(),
        Rejection::ShuttingDown => "Obsidian Manager is quitting".into(),
        Rejection::EngineMissing => crate::rclone::runner::ENGINE_MISSING.into(),
        Rejection::Retiring => "This vault is being deleted".into(),
    }
}

pub fn pause_text(p: PauseReason) -> &'static str {
    match p {
        PauseReason::NeedsResync => "resync required",
        PauseReason::SafetyStop => "safety stop",
        PauseReason::AuthError => "login required",
        PauseReason::ConfigError => "configuration problem",
        PauseReason::BaselineChanged => "settings changed, resync required",
        PauseReason::Deleting => "being deleted",
        PauseReason::DeletionIncomplete => "deletion incomplete",
        PauseReason::Unknown => "paused",
    }
}

#[derive(Serialize)]
pub struct StatusDto {
    pub coord: Option<Status>,
    pub boot: Boot,
    pub app_version: String,
    pub engine_version: Option<String>,
    pub engine_error: Option<String>,
    pub update: Option<crate::update_check::UpdateStatus>,
}

#[tauri::command]
pub fn get_status(app: AppHandle, core: Core<'_>) -> StatusDto {
    StatusDto {
        coord: core.coord.get().map(|c| c.status()),
        boot: core.boot.lock().unwrap().clone(),
        app_version: app.package_info().version.to_string(),
        engine_version: core.runner.version(),
        engine_error: core.runner.engine_error(),
        update: core
            .updates
            .status(core.config.read().unwrap().updates.auto_download),
    }
}

#[tauri::command]
pub fn get_config(core: Core<'_>) -> config::Config {
    core.config()
}

// ---- vault library ----------------------------------------------------------------------

fn documents_dir(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
}

/// Proposed local folder for a vault: `<Documents>/Obsidian/<name>`.
#[tauri::command]
pub fn propose_local_folder(app: AppHandle, name: String) -> Res<String> {
    let name = library::check_vault_name(&name)?;
    Ok(library::propose_local_folder(&documents_dir(&app), &name)
        .to_string_lossy()
        .into_owned())
}

#[tauri::command]
pub fn check_local_folder(
    core: Core<'_>,
    path: String,
    vault_id: Option<String>,
) -> Res<LocalCheck> {
    library::check_local_folder(&core.config(), &path, vault_id.as_deref())
}

async fn rclone_simple(core: &AppCore, argv: Vec<String>) -> Res<()> {
    core.run_simple(argv).await
}

/// Add a vault to the library (vault-browser spec: open a remote vault, create a vault). The
/// caller then runs the guided preview and initial resync for it.
#[tauri::command]
pub async fn add_vault(core: Core<'_>, input: library::AddVaultInput) -> Res<Vault> {
    core.add_vault(input).await
}

/// Forget a vault: stops syncing it, deletes its settings and sync state, keeps every file.
#[tauri::command]
pub async fn remove_vault(core: Core<'_>, vault_id: String) -> Res<()> {
    core.remove_vault(&vault_id).await
}

/// Delete a vault (vault-deletion spec). `Err`: refused or cancelled, nothing deleted.
/// `Ok(report)`: what was deleted; a partial report leaves the vault in the library, paused.
#[tauri::command]
pub async fn delete_vault(
    core: Core<'_>,
    vault_id: String,
    scope: crate::deletion::Scope,
    confirm_name: String,
) -> Res<crate::deletion::DeleteReport> {
    let vault = core
        .config()
        .vault(&vault_id)
        .cloned()
        .ok_or("Vault not found")?;
    let core: &AppCore = &core;
    let report = crate::deletion::run(core, &vault, scope, &confirm_name).await?;
    log::info!("delete {} ({scope:?}): {report:?}", vault.name);
    Ok(report)
}

/// Cancel a deletion still waiting for the vault's current sync to end.
#[tauri::command]
pub fn cancel_delete(core: Core<'_>, vault_id: String) {
    core.delete_cancelled
        .lock()
        .unwrap()
        .insert(vault_id.clone());
    if let Some(c) = core.coord.get() {
        c.unretire(&vault_id);
    }
}

/// Re-check a vault's unresolved conflicts against its folder (conflict-tracking spec): the
/// vault view calls it when opened, so copies the user deleted drop out of the list.
#[tauri::command]
pub fn refresh_conflicts(core: Core<'_>, vault_id: String) -> Res<()> {
    coord(&core)?.refresh_conflicts(&vault_id);
    Ok(())
}

/// Resume a vault left paused by an incomplete or interrupted deletion.
#[tauri::command]
pub fn resume_vault(core: Core<'_>, vault_id: String) -> Res<()> {
    let c = core
        .coord
        .get()
        .ok_or("Obsidian Manager is still starting")?;
    let paused = c.status().vault(&vault_id).and_then(|v| v.paused);
    match paused {
        Some(PauseReason::DeletionIncomplete | PauseReason::Deleting | PauseReason::Unknown) => {
            c.set_paused(&vault_id, None);
            Ok(())
        }
        _ => Err("This vault is not paused by a deletion".into()),
    }
}

/// Library layout, sort and groups (library-organization spec). Display only.
#[tauri::command]
pub async fn set_library_view(core: Core<'_>, view: config::LibraryView) -> Res<config::Config> {
    let mut cfg = core.config();
    cfg.set_library_view(view)?;
    core.persist(cfg, None).await?;
    Ok(core.config())
}

/// Light/dark theme choice (appearance spec): saved, then applied to the native window frame.
#[tauri::command]
pub async fn set_theme(
    app: AppHandle,
    core: Core<'_>,
    theme: config::Theme,
) -> Res<config::Config> {
    let mut cfg = core.config();
    cfg.appearance.theme = theme;
    core.persist(cfg, None).await?;
    crate::startup_flow::apply_theme(&app, theme);
    Ok(core.config())
}

/// Move a vault into a library group (`None`: ungrouped). Display only.
#[tauri::command]
pub async fn set_vault_group(
    core: Core<'_>,
    vault_id: String,
    group_id: Option<String>,
) -> Res<config::Config> {
    let mut cfg = core.config();
    cfg.set_vault_group(&vault_id, group_id.as_deref())?;
    core.persist(cfg, None).await?;
    Ok(core.config())
}

#[derive(Deserialize)]
pub struct SettingsInput {
    pub name: Option<String>,
    pub local_path: Option<String>,
    pub interval_min: Option<i64>,
    pub closed_interval_min: Option<i64>,
    pub extra_excludes: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct SaveResult {
    /// The baseline changed: automatic sync is paused until the guided resync completes.
    pub resync_required: bool,
}

#[tauri::command]
pub async fn save_vault_settings(
    core: Core<'_>,
    vault_id: String,
    input: SettingsInput,
) -> Res<SaveResult> {
    let before = core.fingerprint(&vault_id);
    let mut cfg = core.config();
    let local = match &input.local_path {
        Some(p) => Some(library::check_local_folder(&cfg, p, Some(&vault_id))?),
        None => None,
    };
    let v = cfg.vault_mut(&vault_id).ok_or("Vault not found")?;
    if let Some(n) = input.name {
        v.name = library::check_vault_name(&n)?;
    }
    if let Some(l) = local {
        std::fs::create_dir_all(&l.path)
            .map_err(|e| format!("Could not create the local folder: {e}"))?;
        v.local_path = l.path;
    }
    if let Some(i) = input.interval_min {
        v.interval_min = config::validate_interval(i)?;
    }
    if let Some(i) = input.closed_interval_min {
        v.closed_interval_min = config::validate_interval(i)?;
    }
    if let Some(x) = input.extra_excludes {
        let mut clean = Vec::new();
        for p in x.iter().filter(|p| !p.trim().is_empty()) {
            clean.push(config::filters::validate_pattern(p)?);
        }
        v.extra_excludes = clean;
    }
    let after = AppCore::fingerprint_of(&cfg, &vault_id);
    core.persist(cfg, None).await?;
    let resync_required = before != after && after.is_some();
    if resync_required {
        if let Some(c) = core.coord.get() {
            c.set_paused(&vault_id, Some(PauseReason::BaselineChanged));
        }
    }
    Ok(SaveResult { resync_required })
}

// ---- accounts ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ProviderDto {
    pub kind: ProfileKind,
    pub name: &'static str,
    /// Shown before connecting (MEGA).
    pub warning: Option<&'static str>,
    /// main, advanced or experimental.
    pub tier: &'static str,
    /// One-click login available (this build carries the public app ID).
    pub one_click: bool,
}

#[tauri::command]
pub fn list_providers() -> Vec<ProviderDto> {
    [
        ProfileKind::DropboxOauth,
        ProfileKind::OnedrivePersonal,
        ProfileKind::DriveOauth,
        ProfileKind::DriveServiceAccount,
        ProfileKind::Mega,
    ]
    .into_iter()
    .map(|k| ProviderDto {
        kind: k,
        name: k.display_name(),
        warning: (k == ProfileKind::Mega).then_some(crate::accounts::mega::EXPERIMENTAL_WARNING),
        tier: k.tier(),
        one_click: crate::accounts::oauth_clients::public_client(k).is_some(),
    })
    .collect()
}

#[derive(Serialize)]
pub struct AccountDto {
    #[serde(flatten)]
    pub profile: Profile,
    /// Names of the vaults that use the account.
    pub vaults: Vec<String>,
}

#[tauri::command]
pub fn list_profiles(core: Core<'_>) -> Vec<AccountDto> {
    let cfg = core.config();
    cfg.accounts
        .iter()
        .map(|p| AccountDto {
            profile: p.clone(),
            vaults: profiles::vaults_using(&cfg, &p.id),
        })
        .collect()
}

#[tauri::command]
pub async fn add_sa_profile(
    core: Core<'_>,
    label: String,
    key_path: String,
    folder_ref: String,
    shared_drive_id: Option<String>,
) -> Res<Profile> {
    let mut cfg = core.config();
    let p = profiles::add_sa_profile(
        &mut cfg,
        &core.paths,
        &label,
        std::path::Path::new(&key_path),
        &folder_ref,
        shared_drive_id.as_deref(),
    )?;
    core.persist(cfg, None).await?;
    Ok(p)
}

/// Connect a MEGA account (experimental). The password is obscured and stored only in the
/// user-only rclone.conf; it is never logged.
#[tauri::command]
pub async fn add_mega_profile(
    core: Core<'_>,
    label: String,
    email: String,
    password: String,
    profile_id: Option<String>,
) -> Res<Profile> {
    let obscured = crate::accounts::mega::obscure(core.runner.binary(), &password).await?;
    let mut cfg = core.config();
    let p = match profile_id.and_then(|id| profiles::find(&cfg, &id).cloned()) {
        Some(p) if p.kind == ProfileKind::Mega => p,
        Some(_) => return Err("Not a MEGA account".into()),
        None => profiles::add_mega_profile(&mut cfg, &label, &email)?,
    };
    core.persist(cfg, Some((p.id.clone(), obscured))).await?;
    Ok(p)
}

#[derive(Deserialize)]
pub struct OauthInput {
    pub kind: ProfileKind,
    pub label: String,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    /// "Log in again" for an existing profile.
    pub profile_id: Option<String>,
}

#[tauri::command]
pub async fn start_oauth(app: AppHandle, core: Core<'_>, input: OauthInput) -> Res<Profile> {
    let core = core.inner().clone();
    let existing = input
        .profile_id
        .as_ref()
        .and_then(|id| profiles::find(&core.config(), id).cloned());
    let kind = existing.as_ref().map(|p| p.kind).unwrap_or(input.kind);
    if !kind.is_oauth() {
        return Err("Not a user-login account type".into());
    }
    // The user's own client (advanced setting), stored with the profile.
    let custom = match (&input.client_id, &input.client_secret) {
        (Some(id), Some(s)) if !id.trim().is_empty() && !s.trim().is_empty() => Some(OauthClient {
            client_id: id.trim().into(),
            client_secret: s.trim().into(),
        }),
        _ => existing
            .as_ref()
            .and_then(|p| profiles::load_client(&core.paths, &p.id)),
    };
    let client = custom.clone();
    if crate::accounts::oauth_clients::requires_own_client(kind) && client.is_none() {
        return Err(crate::accounts::oauth_clients::GOOGLE_CLIENT_REQUIRED.into());
    }
    // Dropbox and OneDrive without the user's own app: the project's public app with PKCE.
    let public = custom
        .is_none()
        .then(|| crate::accounts::oauth_clients::public_client(kind))
        .flatten();
    if kind == ProfileKind::OnedrivePersonal && custom.is_none() && public.is_none() {
        return Err(
            "This build has no OneDrive app ID. See the README, \"App registrations\".".into(),
        );
    }
    let (handle, rx) = CancelHandle::new();
    *core.oauth.lock().unwrap() = Some(handle.clone());
    let (_, log_path) = core
        .runlog
        .new_log_file("validation", &uuid::Uuid::new_v4().to_string());
    let a1 = app.clone();
    let a2 = app.clone();
    let mut pkce_extra: Option<(Option<String>, Option<String>)> = None;
    let res = if let Some(pc) = &public {
        let r = pkce_login(&app, kind, &pc.client_id, rx).await;
        r.map(|(token, drive_id, identity)| {
            pkce_extra = Some((drive_id, identity));
            oauth::Login { token }
        })
    } else {
        oauth::login(
            &*core.runner,
            kind.rclone_backend(),
            kind.drive_scope(),
            client
                .as_ref()
                .map(|c| (c.client_id.clone(), c.client_secret.clone())),
            handle,
            rx,
            oauth::LOGIN_TIMEOUT,
            Some(log_path.clone()),
            Arc::new(move |s: OauthState| {
                let _ = a1.emit("oauth://state", s);
            }),
            Arc::new(move |url: &str| {
                if let Err(e) = a2.opener().open_url(url, None::<&str>) {
                    log::warn!("could not open the browser: {e}");
                }
            }),
        )
        .await
    };
    *core.oauth.lock().unwrap() = None;
    let login = match res {
        Ok(l) => l,
        Err(state) => {
            let reason = match &state {
                OauthState::Cancelled => "Login cancelled".to_string(),
                OauthState::TimedOut => "Login timed out after 5 minutes".to_string(),
                OauthState::Failed { reason } => reason.clone(),
                _ => "Login failed".to_string(),
            };
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .open(&log_path)
                .and_then(|mut f| {
                    std::io::Write::write_all(
                        &mut f,
                        format!("-- login ended: {reason}\n").as_bytes(),
                    )
                });
            return Err(reason);
        }
    };
    let mut cfg = core.config();
    let profile = match existing {
        Some(p) => p,
        None => {
            profiles::add_oauth_profile(&mut cfg, &core.paths, kind, &input.label, custom, None)?
        }
    };
    if let Some(p) = profiles::find_mut(&mut cfg, &profile.id) {
        // The token's issuer decides which client rclone.conf names (see `app_client`).
        p.app_client = public.is_some();
        if let Some((drive_id, _)) = &pkce_extra {
            p.drive_id = drive_id.clone();
        }
    }
    core.persist(cfg, Some((profile.id.clone(), login.token)))
        .await?;
    // Account identity, when the provider exposes it (Dropbox and OneDrive do; Drive does not).
    let identity = match pkce_extra {
        Some((_, Some(id))) => Some(id),
        _ => userinfo(&core, &profile.id).await,
    };
    let mut cfg = core.config();
    if let Some(p) = profiles::find_mut(&mut cfg, &profile.id) {
        p.identity = identity;
    }
    let out = profiles::find(&cfg, &profile.id)
        .cloned()
        .ok_or("Account not found")?;
    core.persist(cfg, None).await?;
    // A successful re-login clears the auth pause of the account's vaults.
    if let Some(c) = core.coord.get() {
        let st = c.status();
        for v in core
            .config()
            .vaults
            .iter()
            .filter(|v| v.account_id == out.id)
        {
            if st.vault(&v.id).and_then(|s| s.paused) == Some(PauseReason::AuthError) {
                c.set_paused(&v.id, None);
            }
        }
    }
    Ok(out)
}

/// PKCE login with the project's public app: returns (rclone token JSON, OneDrive drive ID,
/// account identity).
async fn pkce_login(
    app: &AppHandle,
    kind: ProfileKind,
    client_id: &str,
    cancel: tokio::sync::watch::Receiver<Option<std::time::Duration>>,
) -> Result<(String, Option<String>, Option<String>), OauthState> {
    use crate::accounts::pkce::{self, Provider};
    let fail = |reason: String| OauthState::Failed { reason };
    let provider = Provider::for_kind(kind).ok_or_else(|| fail("Not a PKCE provider".into()))?;
    let _ = app.emit("oauth://state", OauthState::Starting);
    let listener = pkce::bind().await.map_err(fail)?;
    let (verifier, challenge) = pkce::pkce_pair();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = pkce::authorize_url(provider, client_id, &challenge, &state);
    let _ = app.emit(
        "oauth://state",
        OauthState::WaitingForBrowser { url: url.clone() },
    );
    if let Err(e) = app.opener().open_url(&url, None::<&str>) {
        log::warn!("could not open the browser: {e}");
    }
    let code =
        pkce::wait_for_code(listener, provider, &state, oauth::LOGIN_TIMEOUT, cancel).await?;
    let token = pkce::exchange_code(provider, client_id, &code, &verifier)
        .await
        .map_err(fail)?;
    let access = pkce::access_token_of(&token).unwrap_or_default();
    let (drive_id, identity) = match provider {
        Provider::OneDrive => {
            let (id, name) = pkce::onedrive_drive(&access).await.map_err(fail)?;
            (Some(id), name)
        }
        Provider::Dropbox => (None, pkce::dropbox_identity(&access).await),
    };
    let _ = app.emit("oauth://state", OauthState::Connected);
    Ok((token, drive_id, identity))
}

async fn userinfo(core: &AppCore, id: &str) -> Option<String> {
    let out = core
        .runner
        .run(crate::rclone::runner::RunSpec {
            capture_stdout: true,
            deadline: Some(std::time::Duration::from_secs(20)),
            ..crate::rclone::runner::RunSpec::new(vec![
                "config".into(),
                "userinfo".into(),
                format!("{}:", config::section_name(id)),
                "--json".into(),
            ])
        })
        .await;
    if out.exit_code() != Some(0) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(out.stdout.trim()).ok()?;
    ["Email", "email", "Name", "Login"].iter().find_map(|k| {
        v.get(*k)
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
    })
}

#[tauri::command]
pub fn cancel_oauth(core: Core<'_>) {
    if let Some(h) = core.oauth.lock().unwrap().as_ref() {
        h.cancel(std::time::Duration::from_secs(2));
    }
}

#[tauri::command]
pub async fn delete_profile(core: Core<'_>, id: String) -> Res<()> {
    let mut cfg = core.config();
    profiles::delete_profile(&mut cfg, &core.paths, &id)?;
    core.persist(cfg, None).await
}

#[tauri::command]
pub async fn rename_profile(core: Core<'_>, id: String, label: String) -> Res<()> {
    let mut cfg = core.config();
    profiles::rename(&mut cfg, &id, &label)?;
    core.persist(cfg, None).await
}

/// Change an account's vault root (vault-browser spec); vaults outside it are refused.
#[tauri::command]
pub async fn set_account_root(
    core: Core<'_>,
    id: String,
    input: String,
    as_folder_ref: bool,
) -> Res<RemoteTarget> {
    let mut cfg = core.config();
    let kind = profiles::find(&cfg, &id).ok_or("Account not found")?.kind;
    let t = profiles::parse_target(kind, &input, as_folder_ref)?;
    profiles::set_root(&mut cfg, &id, t.clone())?;
    core.persist(cfg, None).await?;
    Ok(t)
}

/// Validate an account against its vault root (created when missing and confirmed).
#[tauri::command]
pub async fn validate_profile(
    app: AppHandle,
    core: Core<'_>,
    id: String,
    create_missing: bool,
) -> Res<ValidationReport> {
    let cfg = core.config();
    let p = profiles::find(&cfg, &id).ok_or("Account not found")?;
    let res = coord(&core)?
        .request(Job::Validate(ValidateArgs {
            profile_id: id.clone(),
            target: p.root.clone(),
            create_missing,
        }))
        .await;
    let report = match res {
        JobResult::Validation(r) => r,
        JobResult::Rejected(r) => return Err(rejection_text(&r)),
        _ => return Err("Unexpected result".into()),
    };
    if report.passed {
        let mut cfg = core.config();
        profiles::mark_validated(&mut cfg, &id, report.validated_at.as_deref().unwrap_or(""))?;
        core.persist(cfg, None).await?;
    }
    let _ = app.emit("profiles://changed", ());
    Ok(report)
}

// ---- vault browser ----------------------------------------------------------------------

/// List a folder of an account (two levels deep, vaults marked). Only the vault root and
/// what is below it can be listed; the root is created on its first listing.
#[tauri::command]
pub async fn list_remote(
    core: Core<'_>,
    account_id: String,
    path: Option<String>,
) -> Res<Vec<RemoteEntry>> {
    let cfg = core.config();
    let acc = profiles::find(&cfg, &account_id).ok_or("Account not found")?;
    let root = acc.root.path.trim_matches('/').to_string();
    let path = path
        .map(|p| p.trim_matches('/').to_string())
        .unwrap_or_else(|| root.clone());
    if !profiles::is_under(&root, &path) {
        return Err("Only the vault folder of this account can be browsed".into());
    }
    if path == root && !root.is_empty() {
        // Idempotent: creates the root (e.g. `/Obsidian`) when it does not exist yet.
        rclone_simple(
            &core,
            crate::rclone::args::mkdir(&crate::app_state::remote_string(&account_id, &root)),
        )
        .await?;
    }
    match coord(&core)?
        .request(Job::List(ListArgs { account_id, path }))
        .await
    {
        JobResult::Listing(Ok(entries)) => Ok(entries),
        JobResult::Listing(Err(cause)) => Err(cause.cause),
        JobResult::Rejected(r) => Err(rejection_text(&r)),
        _ => Err("Unexpected result".into()),
    }
}

#[derive(Serialize, Clone)]
pub struct DropProgress {
    pub vault_id: String,
    pub file: String,
    pub copied: u64,
    pub total: u64,
}

/// Copy dropped files and folders into a vault's local folder (never overwriting), then sync
/// it. The whole drop is checked first: on any refusal nothing is copied.
#[tauri::command]
pub async fn drop_files(
    app: AppHandle,
    core: Core<'_>,
    vault_id: String,
    files: Vec<String>,
    subfolder: Option<String>,
) -> Res<library::DropOutcome> {
    let cfg = core.config();
    let v = cfg.vault(&vault_id).ok_or("Vault not found")?.clone();
    let kind = cfg.account(&v.account_id).ok_or("Account not found")?.kind;
    let mut dest = std::path::PathBuf::from(&v.local_path);
    if let Some(sub) = subfolder.filter(|s| !s.trim().is_empty()) {
        if sub
            .split(['/', '\\'])
            .any(|seg| seg == ".." || seg.is_empty())
        {
            return Err("Invalid destination folder".into());
        }
        dest = dest.join(sub);
    }
    let sources: Vec<std::path::PathBuf> = files.into_iter().map(Into::into).collect();
    let vid = vault_id.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        // Walk and check everything before the first byte is written.
        let plan = library::plan_drop(&sources, &dest, kind)?;
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        library::run_drop(&plan, kind, |file, copied, total| {
            if copied == total || last.elapsed() >= std::time::Duration::from_millis(200) {
                last = std::time::Instant::now();
                let _ = app.emit(
                    "drop://progress",
                    DropProgress {
                        vault_id: vid.clone(),
                        file: file.to_string_lossy().into_owned(),
                        copied,
                        total,
                    },
                );
            }
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(c) = core.coord.get() {
        c.submit(Job::Sync(vault_id, SyncKind::Manual));
    }
    Ok(out)
}

// ---- sync jobs --------------------------------------------------------------------------

#[derive(Serialize)]
pub struct PreviewDto {
    pub summary: RunSummary,
    pub preview: Preview,
}

#[tauri::command]
pub async fn preview_resync(core: Core<'_>, vault_id: String) -> Res<PreviewDto> {
    match coord(&core)?
        .request(Job::Preview {
            vault: vault_id,
            resync: true,
        })
        .await
    {
        JobResult::Preview(summary, preview) => Ok(PreviewDto { summary, preview }),
        JobResult::Rejected(r) => Err(rejection_text(&r)),
        _ => Err("Unexpected result".into()),
    }
}

async fn run_job(core: &AppCore, job: Job) -> Res<RunSummary> {
    run_result(coord(core)?.request(job).await)
}

fn run_result(r: JobResult) -> Res<RunSummary> {
    match r {
        JobResult::Run(s) => Ok(s),
        JobResult::Rejected(r) => Err(rejection_text(&r)),
        _ => Err("Unexpected result".into()),
    }
}

#[tauri::command]
pub async fn run_resync(core: Core<'_>, vault_id: String) -> Res<RunSummary> {
    run_job(&core, Job::Resync(vault_id)).await
}

#[tauri::command]
pub async fn confirm_deletions(core: Core<'_>, vault_id: String) -> Res<RunSummary> {
    run_job(&core, Job::ForceDeletions(vault_id)).await
}

#[tauri::command]
pub async fn sync_now(core: Core<'_>, vault_id: String) -> Res<RunSummary> {
    run_job(&core, Job::Sync(vault_id, SyncKind::Manual)).await
}

/// "Try again" on a vault paused because a sync could not finish: a normal sync, no resync.
#[tauri::command]
pub async fn retry_sync(core: Core<'_>, vault_id: String) -> Res<RunSummary> {
    match coord(&core)?.retry(&vault_id).await {
        Some(r) => run_result(r),
        None => Err("This vault is not waiting for a resync".into()),
    }
}

/// Request a sync of every vault that is not paused.
#[tauri::command]
pub fn sync_all(core: Core<'_>) -> Res<()> {
    let c = coord(&core)?;
    let st = c.status();
    for id in AppCore::vault_order(&core.config()) {
        if st
            .vault(&id)
            .is_some_and(|v| v.paused.is_none() && v.initialized)
        {
            c.submit(Job::Sync(id, SyncKind::Manual));
        }
    }
    Ok(())
}

#[derive(Serialize, Clone)]
pub struct OpenResult {
    pub opened: bool,
    pub installed: bool,
    pub registration: registry::Registration,
    pub vault_path: String,
    pub download_url: &'static str,
}

/// Open Obsidian on a vault, with the installation and registration checks. The vault becomes
/// the last used one.
pub fn open_obsidian_now(app: &AppHandle, core: &AppCore, vault_id: &str) -> Res<OpenResult> {
    let vault = {
        let mut cfg = core.config.write().unwrap();
        let path = cfg
            .vault(vault_id)
            .ok_or("Vault not found")?
            .local_path
            .clone();
        if cfg.last_used_vault.as_deref() != Some(vault_id) {
            cfg.last_used_vault = Some(vault_id.to_string());
            if let Err(e) = store::save_config(&core.paths, &cfg) {
                log::warn!("could not save the last used vault: {e}");
            }
        }
        path
    };
    if let Some(c) = core.coord.get() {
        c.config_changed();
    }
    let installed = launch::obsidian_installed();
    let mut registration = registry::check(&vault);
    if installed && registration != registry::Registration::Registered {
        // `obsidian://open?path=` fails ("Unable to find a vault") for a folder Obsidian does not
        // list. Register it while Obsidian is closed; while it runs it would overwrite the file,
        // so the user is asked to quit it or use "Open folder as vault".
        if monitor::obsidian_running_now() {
            registration = registry::Registration::NotRegistered;
        } else {
            match registry::register(&vault) {
                Ok(()) => {
                    log::info!("registered {vault} in Obsidian's vault list");
                    registration = registry::Registration::Registered;
                }
                Err(e) => {
                    log::warn!("could not register {vault} in Obsidian: {e}");
                    registration = registry::Registration::NotRegistered;
                }
            }
        }
    }
    let mut opened = false;
    if installed && registration == registry::Registration::Registered {
        let link = uri::open_vault_uri(&vault);
        log::info!("opening {link}");
        app.opener()
            .open_url(link, None::<&str>)
            .map_err(|e| format!("Could not open Obsidian: {e}"))?;
        opened = true;
    }
    Ok(OpenResult {
        opened,
        installed,
        registration,
        vault_path: vault,
        download_url: launch::OBSIDIAN_DOWNLOAD_URL,
    })
}

/// "Open in Obsidian" on a vault: directly when Obsidian runs (periodic syncs cover it),
/// otherwise after its pre-launch sync.
#[tauri::command]
pub async fn open_vault(
    app: AppHandle,
    core: Core<'_>,
    vault_id: String,
) -> Res<Option<OpenResult>> {
    let running = core
        .coord
        .get()
        .map(|c| c.status().obsidian_running)
        .unwrap_or(false);
    if running {
        return open_obsidian_now(&app, &core, &vault_id).map(Some);
    }
    let core = core.inner().clone();
    tauri::async_runtime::spawn(crate::startup_flow::prelaunch_and_open(app, core, vault_id));
    Ok(None)
}

#[tauri::command]
pub fn show_vault_folder(app: AppHandle, core: Core<'_>, vault_id: String) -> Res<()> {
    let path = core
        .config()
        .vault(&vault_id)
        .ok_or("Vault not found")?
        .local_path
        .clone();
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_runs(core: Core<'_>) -> Vec<RunSummary> {
    core.runlog.list_newest_first()
}

#[tauri::command]
pub fn read_run_log(core: Core<'_>, file: String) -> Res<String> {
    core.runlog.read(&file).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_log_dir(app: AppHandle, core: Core<'_>) -> Res<()> {
    app.opener()
        .open_path(core.paths.runs_dir().to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |f| {
        let _ = tx.send(
            f.and_then(|p| p.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned()),
        );
    });
    rx.await.ok().flatten()
}

#[tauri::command]
pub async fn pick_key_file(app: AppHandle) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Service Account key", &["json"])
        .pick_file(move |f| {
            let _ = tx.send(
                f.and_then(|p| p.into_path().ok())
                    .map(|p| p.to_string_lossy().into_owned()),
            );
        });
    rx.await.ok().flatten()
}

/// Open the release page (release notes) of the available update in the browser.
#[tauri::command]
pub fn open_update(app: AppHandle, core: Core<'_>) -> Res<()> {
    let url = core
        .updates
        .status(true)
        .map(|s| s.info.page_url)
        .unwrap_or_else(|| crate::update_check::RELEASES_PAGE.to_string());
    if !crate::update_check::is_allowed_url(&url) {
        return Err("Unexpected release link".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// "Check for updates" (updater-ci spec): check now and explain the result.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    core: Core<'_>,
) -> Res<crate::update_check::UpdateCheckResult> {
    Ok(crate::startup_flow::refresh_update(&app, core.inner()).await)
}

/// Download the installer of `version` in the background (progress through events).
#[tauri::command]
pub fn download_update(app: AppHandle, core: Core<'_>, version: String) -> Res<()> {
    crate::startup_flow::start_update_download(&app, core.inner(), &version)
}

/// Pause the download: the partial file stays and the next download resumes from it.
#[tauri::command]
pub fn cancel_update_download(core: Core<'_>) {
    core.updates.cancel_download();
}

/// "Restart to update": finish syncs, start the verified installer, exit.
#[tauri::command]
pub async fn install_update(app: AppHandle, core: Core<'_>, version: String) -> Res<()> {
    crate::startup_flow::install_update(&app, core.inner(), &version).await
}

/// "Download updates automatically". Turning it on starts a pending download.
#[tauri::command]
pub async fn set_update_prefs(
    app: AppHandle,
    core: Core<'_>,
    auto_download: bool,
) -> Res<config::Config> {
    let mut cfg = core.config();
    cfg.updates.auto_download = auto_download;
    core.persist(cfg, None).await?;
    if let Some(s) = core.updates.status(auto_download) {
        let idle = matches!(
            s.phase,
            crate::update_check::UpdatePhase::Available
                | crate::update_check::UpdatePhase::Failed {
                    cancelled: false,
                    ..
                }
        );
        if auto_download && idle && s.info.installer.is_some() && s.release_build {
            let _ = crate::startup_flow::start_update_download(&app, core.inner(), &s.info.version);
        }
    }
    crate::startup_flow::emit_update(&app, core.inner());
    Ok(core.config())
}

#[tauri::command]
pub fn open_external(app: AppHandle, which: String) -> Res<()> {
    let url = match which.as_str() {
        "obsidian_download" => launch::OBSIDIAN_DOWNLOAD_URL,
        "readme_accounts" => "https://github.com/federicocunico/obsidian-sync#accounts",
        "privacy" => "https://github.com/federicocunico/obsidian-sync/blob/main/PRIVACY.md",
        "readme_install" => "https://github.com/federicocunico/obsidian-sync#install",
        _ => return Err("Unknown link".into()),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Pre-launch decision screen actions.
#[tauri::command]
pub async fn prelaunch_action(
    app: AppHandle,
    core: Core<'_>,
    action: String,
    vault_id: String,
) -> Res<()> {
    match action.as_str() {
        "retry" => {
            let core = core.inner().clone();
            tauri::async_runtime::spawn(crate::startup_flow::prelaunch_and_open(
                app, core, vault_id,
            ));
            Ok(())
        }
        "open_anyway" => {
            let r = open_obsidian_now(&app, &core, &vault_id)?;
            *core.boot.lock().unwrap() = Boot::Resident;
            crate::startup_flow::emit_boot(&app, &core);
            if r.opened && r.registration != registry::Registration::NotRegistered {
                crate::startup_flow::hide_main(&app);
            }
            Ok(())
        }
        _ => Err("Unknown action".into()),
    }
}

/// A vault finished its initial resync: open it and continue into the standard launch.
#[tauri::command]
pub async fn finish_onboarding(
    app: AppHandle,
    core: Core<'_>,
    vault_id: String,
) -> Res<OpenResult> {
    let r = open_obsidian_now(&app, &core, &vault_id)?;
    *core.boot.lock().unwrap() = Boot::Resident;
    crate::startup_flow::emit_boot(&app, &core);
    Ok(r)
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) {
    crate::startup_flow::quit(app).await;
}

#[tauri::command]
pub fn hide_window(app: AppHandle) {
    crate::startup_flow::hide_main(&app);
}

#[tauri::command]
pub fn route_ready(app: AppHandle) -> Option<String> {
    // The window asks once after loading which route it should show.
    app.state::<Arc<AppCore>>().routes.lock().unwrap().ready()
}
