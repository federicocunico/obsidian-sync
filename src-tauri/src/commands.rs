//! IPC commands exposed to the `main` window (design D13). The frontend has no other access.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::accounts::oauth::{self, OauthState};
use crate::accounts::profiles::{self, OauthClient};
use crate::accounts::validate::ValidationReport;
use crate::app_state::{AppCore, Boot};
use crate::config::{self, paths, PauseReason, Profile, ProfileKind, RemoteTarget};
use crate::obsidian::{launch, registry, uri};
use crate::rclone::runner::{CancelHandle, Engine};
use crate::sync::classify::{Preview, RunSummary};
use crate::sync::coordinator::{Job, JobResult, Rejection, Status, SyncKind, ValidateArgs};

type Core<'a> = State<'a, Arc<AppCore>>;
type Res<T> = Result<T, String>;

fn coord(core: &AppCore) -> Res<&crate::sync::coordinator::CoordinatorHandle> {
    core.coord
        .get()
        .ok_or_else(|| "The launcher is still starting".to_string())
}

pub fn rejection_text(r: &Rejection) -> String {
    match r {
        Rejection::Paused(p) => format!("Automatic sync is paused ({})", pause_text(*p)),
        Rejection::Skipped => "A sync is already running".into(),
        Rejection::Coalesced => "Merged with a sync that was already queued".into(),
        Rejection::NotConfigured => "Finish setup first".into(),
        Rejection::ShuttingDown => "The launcher is quitting".into(),
        Rejection::EngineMissing => crate::rclone::runner::ENGINE_MISSING.into(),
    }
}

pub fn pause_text(p: PauseReason) -> &'static str {
    match p {
        PauseReason::NeedsResync => "resync required",
        PauseReason::SafetyStop => "safety stop",
        PauseReason::AuthError => "login required",
        PauseReason::ConfigError => "configuration problem",
        PauseReason::BaselineChanged => "settings changed, resync required",
    }
}

#[derive(Serialize)]
pub struct StatusDto {
    pub coord: Option<Status>,
    pub boot: Boot,
    pub app_version: String,
    pub engine_version: Option<String>,
    pub engine_error: Option<String>,
    pub update_available: Option<crate::update_check::UpdateInfo>,
    pub bound_label: Option<String>,
}

#[tauri::command]
pub fn get_status(app: AppHandle, core: Core<'_>) -> StatusDto {
    let cfg = core.config();
    StatusDto {
        coord: core.coord.get().map(|c| c.status()),
        boot: core.boot.lock().unwrap().clone(),
        app_version: app.package_info().version.to_string(),
        engine_version: core.runner.version(),
        engine_error: core.runner.engine_error(),
        update_available: core.update_available.lock().unwrap().clone(),
        bound_label: cfg
            .vault
            .as_ref()
            .and_then(|v| profiles::find(&cfg, &v.profile_id))
            .map(|p| p.label.clone()),
    }
}

#[tauri::command]
pub fn get_config(core: Core<'_>) -> config::Config {
    core.config()
}

#[derive(Serialize)]
pub struct VaultCheck {
    pub path: String,
    pub has_obsidian_dir: bool,
    pub warning: Option<String>,
}

/// Vault step: exists, is a directory, is writable; warn when there is no `.obsidian`.
pub fn check_vault_path(input: &str) -> Res<VaultCheck> {
    let path = paths::normalize(input)?;
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err("Folder does not exist".into());
    }
    if !p.is_dir() {
        return Err("This is not a folder".into());
    }
    let probe = p.join(format!(".ogl-write-test-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
        }
        Err(_) => return Err("Folder is not writable".into()),
    }
    let has = p.join(".obsidian").is_dir();
    Ok(VaultCheck {
        path,
        has_obsidian_dir: has,
        warning: (!has)
            .then(|| "No Obsidian vault found here — it will be downloaded from the remote".into()),
    })
}

#[tauri::command]
pub fn check_vault(path: String) -> Res<VaultCheck> {
    check_vault_path(&path)
}

#[derive(Deserialize)]
pub struct SettingsInput {
    pub vault_path: Option<String>,
    pub interval_min: Option<i64>,
    pub extra_excludes: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct SaveResult {
    /// The baseline changed: automatic sync is paused until the guided resync completes.
    pub resync_required: bool,
}

#[tauri::command]
pub async fn save_settings(core: Core<'_>, input: SettingsInput) -> Res<SaveResult> {
    let before = core.fingerprint();
    let mut cfg = core.config();
    if let Some(v) = input.vault_path {
        let checked = check_vault_path(&v)?;
        match &mut cfg.vault {
            Some(b) => b.path = checked.path,
            None => {
                return Err("Choose an account before saving the vault folder".into());
            }
        }
    }
    if let Some(i) = input.interval_min {
        cfg.sync.interval_min = config::validate_interval(i)?;
    }
    if let Some(x) = input.extra_excludes {
        let mut clean = Vec::new();
        for p in x.iter().filter(|p| !p.trim().is_empty()) {
            clean.push(config::filters::validate_pattern(p)?);
        }
        cfg.sync.extra_excludes = clean;
    }
    let after = AppCore::fingerprint_of(&cfg);
    core.persist(cfg, None).await?;
    let resync_required = before != after && after.is_some();
    if resync_required {
        if let Some(c) = core.coord.get() {
            if c.status().initialized || before.is_some() {
                c.set_paused(Some(PauseReason::BaselineChanged));
            }
        }
    }
    Ok(SaveResult { resync_required })
}

/// Wizard: store the vault folder and interval before an account is bound.
#[tauri::command]
pub async fn set_vault(core: Core<'_>, path: String, interval_min: i64) -> Res<VaultCheck> {
    let checked = check_vault_path(&path)?;
    let interval = config::validate_interval(interval_min)?;
    let mut cfg = core.config();
    cfg.sync.interval_min = interval;
    match &mut cfg.vault {
        Some(v) => v.path = checked.path.clone(),
        None => {
            // Remember the path until an account is bound.
            *core.pending_vault.lock().unwrap() = Some(checked.path.clone());
        }
    }
    core.persist(cfg, None).await?;
    Ok(checked)
}

#[derive(Serialize)]
pub struct ProfilesDto {
    pub profiles: Vec<Profile>,
    pub bound: Option<String>,
    pub pending_vault: Option<String>,
    /// Google browser login works without the user's own OAuth client in this build.
    pub google_login_ready: bool,
}

#[tauri::command]
pub fn list_profiles(core: Core<'_>) -> ProfilesDto {
    let cfg = core.config();
    ProfilesDto {
        bound: profiles::bound_profile_id(&cfg).map(String::from),
        profiles: cfg.profiles,
        pending_vault: core.pending_vault.lock().unwrap().clone(),
        google_login_ready: crate::accounts::oauth_clients::login_ready(ProfileKind::DriveOauth),
    }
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
    let client = custom
        .clone()
        .or_else(|| crate::accounts::oauth_clients::bundled(kind));
    if kind == ProfileKind::DriveOauth && client.is_none() {
        return Err(crate::accounts::oauth_clients::GOOGLE_NOT_CONFIGURED.into());
    }
    let (handle, rx) = CancelHandle::new();
    *core.oauth.lock().unwrap() = Some(handle.clone());
    let (_, log_path) = core
        .runlog
        .new_log_file("validation", &uuid::Uuid::new_v4().to_string());
    let a1 = app.clone();
    let a2 = app.clone();
    let res = oauth::login(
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
    .await;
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
    core.persist(cfg, Some((profile.id.clone(), login.token)))
        .await?;
    // Account identity, when the provider exposes it (Dropbox does; Drive does not).
    let identity = userinfo(&core, &profile.id).await;
    let mut cfg = core.config();
    if let Some(p) = profiles::find_mut(&mut cfg, &profile.id) {
        p.identity = identity;
    }
    let out = profiles::find(&cfg, &profile.id)
        .cloned()
        .ok_or("Account not found")?;
    core.persist(cfg, None).await?;
    // A successful re-login clears an auth pause.
    if let Some(c) = core.coord.get() {
        if c.status().paused == Some(PauseReason::AuthError) {
            c.set_paused(None);
        }
    }
    Ok(out)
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

#[tauri::command]
pub async fn set_profile_target(
    core: Core<'_>,
    id: String,
    input: String,
    as_folder_ref: bool,
) -> Res<RemoteTarget> {
    let mut cfg = core.config();
    let kind = profiles::find(&cfg, &id).ok_or("Account not found")?.kind;
    let t = profiles::parse_target(kind, &input, as_folder_ref)?;
    profiles::set_target(&mut cfg, &id, t.clone())?;
    core.persist(cfg, None).await?;
    Ok(t)
}

#[tauri::command]
pub async fn validate_profile(
    app: AppHandle,
    core: Core<'_>,
    id: String,
    create_missing: bool,
) -> Res<ValidationReport> {
    let cfg = core.config();
    let p = profiles::find(&cfg, &id).ok_or("Account not found")?;
    let target = p
        .target
        .clone()
        .ok_or("Choose the remote folder for this account first")?;
    let res = coord(&core)?
        .request(Job::Validate(ValidateArgs {
            profile_id: id.clone(),
            target: target.clone(),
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
        profiles::mark_validated(
            &mut cfg,
            &id,
            &target,
            report.validated_at.as_deref().unwrap_or(""),
        )?;
        core.persist(cfg, None).await?;
    }
    let _ = app.emit("profiles://changed", ());
    Ok(report)
}

#[tauri::command]
pub async fn bind_profile(core: Core<'_>, id: String) -> Res<SaveResult> {
    let before = core.fingerprint();
    let mut cfg = core.config();
    let pending = core.pending_vault.lock().unwrap().clone();
    let changed = profiles::bind_profile(&mut cfg, &id, pending.as_deref())?;
    core.persist(cfg, None).await?;
    *core.pending_vault.lock().unwrap() = None;
    if changed && before.is_some() {
        coord(&core)?.set_paused(Some(PauseReason::BaselineChanged));
    }
    Ok(SaveResult {
        resync_required: changed,
    })
}

#[derive(Serialize)]
pub struct PreviewDto {
    pub summary: RunSummary,
    pub preview: Preview,
}

#[tauri::command]
pub async fn preview_resync(core: Core<'_>) -> Res<PreviewDto> {
    match coord(&core)?.request(Job::Preview { resync: true }).await {
        JobResult::Preview(summary, preview) => Ok(PreviewDto { summary, preview }),
        JobResult::Rejected(r) => Err(rejection_text(&r)),
        _ => Err("Unexpected result".into()),
    }
}

async fn run_job(core: &AppCore, job: Job) -> Res<RunSummary> {
    match coord(core)?.request(job).await {
        JobResult::Run(s) => Ok(s),
        JobResult::Rejected(r) => Err(rejection_text(&r)),
        _ => Err("Unexpected result".into()),
    }
}

#[tauri::command]
pub async fn run_resync(core: Core<'_>) -> Res<RunSummary> {
    run_job(&core, Job::Resync).await
}

#[tauri::command]
pub async fn confirm_deletions(core: Core<'_>) -> Res<RunSummary> {
    run_job(&core, Job::ForceDeletions).await
}

#[tauri::command]
pub async fn sync_now(core: Core<'_>) -> Res<RunSummary> {
    run_job(&core, Job::Sync(SyncKind::Manual)).await
}

#[derive(Serialize)]
pub struct OpenResult {
    pub opened: bool,
    pub installed: bool,
    pub registration: registry::Registration,
    pub vault_path: String,
    pub download_url: &'static str,
}

/// Open Obsidian on the vault, with the installation and registration checks.
pub fn open_obsidian_now(app: &AppHandle, core: &AppCore) -> Res<OpenResult> {
    let cfg = core.config();
    let vault = cfg.vault.as_ref().ok_or("Finish setup first")?.path.clone();
    let installed = launch::obsidian_installed();
    let registration = registry::check(&vault);
    let mut opened = false;
    if installed {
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

#[tauri::command]
pub async fn open_obsidian(app: AppHandle, core: Core<'_>) -> Res<OpenResult> {
    open_obsidian_now(&app, &core)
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

/// Open the installer download (or release page) of the available update in the browser.
#[tauri::command]
pub fn open_update(app: AppHandle, core: Core<'_>) -> Res<()> {
    let info = core
        .update_available
        .lock()
        .unwrap()
        .clone()
        .ok_or("No update available")?;
    let url = info.download_url.unwrap_or(info.page_url);
    if !crate::update_check::is_allowed_url(&url) {
        return Err("Unexpected download link".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_external(app: AppHandle, which: String) -> Res<()> {
    let url = match which.as_str() {
        "obsidian_download" => launch::OBSIDIAN_DOWNLOAD_URL,
        "readme_accounts" => "https://github.com/federicocunico/obsidian-sync#accounts",
        "readme_install" => "https://github.com/federicocunico/obsidian-sync#install",
        _ => return Err("Unknown link".into()),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Pre-launch decision screen actions.
#[tauri::command]
pub async fn prelaunch_action(app: AppHandle, core: Core<'_>, action: String) -> Res<()> {
    match action.as_str() {
        "retry" => {
            let core = core.inner().clone();
            tauri::async_runtime::spawn(crate::startup_flow::prelaunch_and_open(app, core));
            Ok(())
        }
        "open_anyway" => {
            let r = open_obsidian_now(&app, &core)?;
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

/// Wizard finished its initial resync: continue into the standard launch.
#[tauri::command]
pub async fn finish_onboarding(app: AppHandle, core: Core<'_>) -> Res<OpenResult> {
    let r = open_obsidian_now(&app, &core)?;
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
    app.state::<Arc<AppCore>>()
        .pending_route
        .lock()
        .unwrap()
        .take()
}
