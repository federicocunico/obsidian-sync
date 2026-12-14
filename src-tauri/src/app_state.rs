//! Shared application state: configuration, engine, coordinator handle.

use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::Serialize;

use crate::accounts::profiles;
use crate::accounts::validate::ValidateContext;
use crate::config::store::{self, AppPaths};
use crate::config::{self, filters, rclone_conf, Config, ProfileKind, Vault};
use crate::library;
use crate::rclone::args;
use crate::rclone::runner::{CancelHandle, Engine, RcloneRunner};
use crate::startup::BootDecision;
use crate::sync::coordinator::{CoordinatorHandle, Job, ListArgs, Rejection, ValidateArgs};
use crate::sync::engine::{ContextProvider, DeleteContext, ListContext, SyncContext, TokenRefresh};
use crate::sync::runs::RunLog;

/// Where the launcher currently is in its startup flow (shown by the status window).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Boot {
    Starting,
    Onboarding {
        decision: BootDecision,
    },
    /// Pre-launch sync of a vault.
    Syncing {
        vault: String,
    },
    /// Pre-launch sync did not succeed: Retry / Open anyway / View log / Recover.
    Decision {
        vault: String,
        summary: Box<crate::sync::classify::RunSummary>,
    },
    Launching,
    Resident,
}

pub struct AppCore {
    pub paths: AppPaths,
    pub config: RwLock<Config>,
    pub runner: Arc<RcloneRunner>,
    pub runlog: Arc<RunLog>,
    pub coord: OnceLock<CoordinatorHandle>,
    pub boot: Mutex<Boot>,
    pub oauth: Mutex<Option<CancelHandle>>,
    /// A newer release found on GitHub and its download (updater-ci spec).
    pub updates: crate::update_check::Updates,
    /// Screen the window shows: pending route and latest notification's (design D5).
    pub routes: Mutex<crate::routes::Routes>,
    /// Tests and debug end-to-end runs only (`OM_E2E_REMOTE_ROOT`): accounts become aliases
    /// onto this local folder instead of real cloud remotes.
    pub test_remote_root: Option<std::path::PathBuf>,
    /// Vaults whose deletion the user cancelled while it waited for a sync to end.
    pub delete_cancelled: Mutex<std::collections::HashSet<String>>,
    /// Vaults with a pre-launch sync-then-open in progress: a second launch of the same vault
    /// waits on the first instead of opening Obsidian twice (design D15).
    pub prelaunching: Arc<InFlight>,
}

/// A set of keys with work in progress; the guard removes its key when dropped.
#[derive(Default)]
pub struct InFlight(Mutex<std::collections::HashSet<String>>);

pub struct InFlightGuard(Arc<InFlight>, String);

impl InFlight {
    /// `None` when `key` is already in progress.
    pub fn begin(self: &Arc<Self>, key: &str) -> Option<InFlightGuard> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string())
            .then(|| InFlightGuard(self.clone(), key.to_string()))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0 .0.lock().unwrap().remove(&self.1);
    }
}

impl AppCore {
    pub fn new(paths: AppPaths, config: Config, runner: Arc<RcloneRunner>) -> Self {
        let runlog = Arc::new(RunLog::new(paths.runs_dir()));
        Self {
            paths,
            config: RwLock::new(config),
            runner,
            runlog,
            coord: OnceLock::new(),
            boot: Mutex::new(Boot::Starting),
            oauth: Mutex::new(None),
            updates: Default::default(),
            routes: Mutex::default(),
            delete_cancelled: Mutex::new(Default::default()),
            prelaunching: Default::default(),
            test_remote_root: if cfg!(debug_assertions) {
                std::env::var_os("OM_E2E_REMOTE_ROOT").map(Into::into)
            } else {
                None
            },
        }
    }

    pub fn coord(&self) -> &CoordinatorHandle {
        self.coord.get().expect("coordinator started")
    }

    pub fn config(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn filters_text(vault: &Vault) -> Result<String, String> {
        filters::render(vault.defaults_version, &vault.extra_excludes)
    }

    /// A vault's current baseline fingerprint, `None` when the vault or its account is missing.
    pub fn fingerprint_of(cfg: &Config, vault_id: &str) -> Option<String> {
        let v = cfg.vault(vault_id)?;
        let target = cfg.vault_target(v)?;
        let f = Self::filters_text(v).ok()?;
        Some(config::baseline_fingerprint(
            &v.local_path,
            &v.account_id,
            &target,
            &f,
        ))
    }

    pub fn fingerprint(&self, vault_id: &str) -> Option<String> {
        Self::fingerprint_of(&self.config.read().unwrap(), vault_id)
    }

    /// Vault ids, last used first, then library order.
    pub fn vault_order(cfg: &Config) -> Vec<String> {
        let mut out: Vec<String> = cfg
            .last_used_vault
            .iter()
            .filter(|l| cfg.vault(l).is_some())
            .cloned()
            .collect();
        out.extend(
            cfg.vaults
                .iter()
                .filter(|v| Some(&v.id) != cfg.last_used_vault.as_ref())
                .map(|v| v.id.clone()),
        );
        out
    }

    /// Persist config.json and every vault's filters file atomically, then rewrite
    /// rclone.conf under the engine lock. `new_secret` replaces one account's stored secret
    /// (OAuth token after a login, obscured MEGA password).
    pub async fn persist(
        &self,
        cfg: Config,
        new_secret: Option<(String, String)>,
    ) -> Result<(), String> {
        let mut filter_files = vec![];
        for v in &cfg.vaults {
            filter_files.push((self.paths.vault_filters(&v.id), Self::filters_text(v)?));
        }
        store::save_config(&self.paths, &cfg)
            .map_err(|e| format!("Could not save settings: {e}"))?;
        for (path, text) in filter_files {
            // Unchanged content keeps bisync's filters .md5 check quiet.
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                store::write_atomic(&path, text.as_bytes())
                    .map_err(|e| format!("Could not save filters: {e}"))?;
            }
        }
        *self.config.write().unwrap() = cfg.clone();
        let conf_path = self.paths.rclone_conf();
        let paths = self.paths.clone();
        let res = self
            .runner
            .with_lock(move || -> std::io::Result<()> {
                let clients: Vec<_> = cfg
                    .accounts
                    .iter()
                    .map(|p| {
                        crate::accounts::oauth_clients::effective(&paths, p)
                            .map(|c| (c.client_id, c.client_secret))
                    })
                    .collect();
                let inputs: Vec<_> =
                    cfg.accounts
                        .iter()
                        .zip(clients)
                        .map(|(p, client)| rclone_conf::SectionInput {
                            profile: p,
                            service_account_file: (p.kind == ProfileKind::DriveServiceAccount)
                                .then(|| {
                                    profiles::sa_key_path(&paths, &p.id)
                                        .to_string_lossy()
                                        .into_owned()
                                }),
                            client,
                            new_secret: new_secret
                                .as_ref()
                                .filter(|(id, _)| id == &p.id)
                                .map(|(_, t)| t.clone()),
                        })
                        .collect();
                rclone_conf::write(&conf_path, &inputs)
            })
            .await;
        res.map_err(|e| format!("Could not write the rclone configuration: {e}"))?;
        // Tests and debug end-to-end runs: every account is an alias onto a local folder.
        if let Some(root) = &self.test_remote_root {
            let text: String = self
                .config
                .read()
                .unwrap()
                .accounts
                .iter()
                .map(|p| {
                    format!(
                        "[{}]\ntype = alias\nremote = {}\n",
                        p.section(),
                        root.to_string_lossy()
                    )
                })
                .collect();
            let _ = store::write_atomic(&self.paths.rclone_conf(), text.as_bytes());
        }
        if let Some(c) = self.coord.get() {
            c.config_changed();
        }
        Ok(())
    }

    /// Run a short rclone command outside the queue (it still takes the engine lock).
    pub async fn run_simple(&self, argv: Vec<String>) -> Result<(), String> {
        let out = self
            .runner
            .run(crate::rclone::runner::RunSpec {
                deadline: Some(std::time::Duration::from_secs(60)),
                ..crate::rclone::runner::RunSpec::new(argv)
            })
            .await;
        if out.exit_code() == Some(0) {
            Ok(())
        } else {
            let c = crate::rclone::errors::match_lines(out.acc.error_messages())
                .unwrap_or_else(|| crate::rclone::errors::unrecognised(&out.acc.errors.join("\n")));
            Err(c.cause)
        }
    }

    /// Add a vault (open an existing remote vault, or create one). Remote writes stay under
    /// the account's vault root (checked by `library::add_vault`).
    pub async fn add_vault(&self, input: library::AddVaultInput) -> Result<Vault, String> {
        let mut cfg = self.config();
        let local = library::check_local_folder(&cfg, &input.local_path, None)?;
        let vault = library::add_vault(
            &mut cfg,
            &input.account_id,
            &input.remote_path,
            &input.name,
            &local,
        )?;
        let remote = |p: &str| remote_string(&vault.account_id, p);
        if input.create {
            self.run_simple(args::mkdir(&remote(&format!(
                "{}/.obsidian",
                vault.remote_path
            ))))
            .await?;
        } else {
            // bisync needs both sides to exist; opening never creates anything else remotely.
            self.run_simple(args::mkdir(&remote(&vault.remote_path)))
                .await?;
        }
        std::fs::create_dir_all(&vault.local_path)
            .map_err(|e| format!("Could not create the local folder: {e}"))?;
        if input.create {
            let _ =
                std::fs::create_dir_all(std::path::Path::new(&vault.local_path).join(".obsidian"));
        }
        self.persist(cfg, None).await?;
        Ok(vault)
    }

    /// Forget a vault: its entry, state, workdir and filters file. No file is deleted.
    pub async fn remove_vault(&self, vault_id: &str) -> Result<(), String> {
        let mut cfg = self.config();
        library::remove_vault(&mut cfg, vault_id)?;
        self.persist(cfg, None).await?;
        let _ = std::fs::remove_dir_all(self.paths.vault_dir(vault_id));
        let filters = self.paths.vault_filters(vault_id);
        let _ = std::fs::remove_file(crate::config::import::md5_path(&filters));
        let _ = std::fs::remove_file(filters);
        Ok(())
    }

    fn section_has(&self, profile_id: &str, key: &str) -> bool {
        let text = std::fs::read_to_string(self.paths.rclone_conf()).unwrap_or_default();
        rclone_conf::parse(&text)
            .get(&config::section_name(profile_id))
            .is_some_and(|s| s.iter().any(|(k, v)| k == key && !v.is_empty()))
    }

    pub fn section_exists(&self, profile_id: &str) -> bool {
        self.section_has(profile_id, "type")
    }
}

pub fn remote_string(profile_id: &str, path: &str) -> String {
    args::remote_target(&config::section_name(profile_id), path)
}

impl ContextProvider for AppCore {
    fn token_refresh(&self, job: &Job) -> Option<TokenRefresh> {
        let cfg = self.config.read().unwrap();
        let account = match job {
            Job::Validate(a) => a.profile_id.clone(),
            Job::List(a) => a.account_id.clone(),
            _ => cfg.vault(job.vault()?)?.account_id.clone(),
        };
        let p = cfg.account(&account)?;
        if !p.app_client || p.custom_client {
            return None;
        }
        let provider = crate::accounts::pkce::Provider::for_kind(p.kind)?;
        let client = crate::accounts::oauth_clients::public_client(p.kind)?;
        Some(TokenRefresh {
            provider,
            client_id: client.client_id,
            conf_path: self.paths.rclone_conf(),
            section: p.section(),
        })
    }

    fn sync_context(&self, vault_id: &str) -> Result<SyncContext, Rejection> {
        let cfg = self.config.read().unwrap();
        let v = cfg.vault(vault_id).ok_or(Rejection::NotConfigured)?;
        let target = cfg.vault_target(v).ok_or(Rejection::NotConfigured)?;
        let mut excludes: Vec<String> = filters::defaults(v.defaults_version)
            .iter()
            .map(|s| s.to_string())
            .collect();
        excludes.extend(v.extra_excludes.iter().cloned());
        let kind = cfg
            .account(&v.account_id)
            .ok_or(Rejection::NotConfigured)?
            .kind;
        let workdir = self.paths.vault_workdir(&v.id);
        let _ = std::fs::create_dir_all(&workdir);
        Ok(SyncContext {
            vault: v.local_path.clone().into(),
            remote: remote_string(&v.account_id, &target.path),
            filters_file: self.paths.vault_filters(&v.id),
            workdir,
            cache_dir: self.paths.cache_dir(),
            excludes,
            windows: cfg!(windows),
            max_file: kind
                .max_file_bytes()
                .map(|n| (n, kind.provider_name().to_string())),
        })
    }

    fn delete_context(&self, vault_id: &str) -> Result<DeleteContext, Rejection> {
        let cfg = self.config.read().unwrap();
        let v = cfg.vault(vault_id).ok_or(Rejection::NotConfigured)?;
        let acc = cfg.account(&v.account_id).ok_or(Rejection::NotConfigured)?;
        // A Drive service account's root is a folder ID: its path part may be empty, and the
        // vault path is then relative to that folder.
        if !crate::sync::engine::deletable_remote_path(&acc.root.path, &v.remote_path) {
            log::error!(
                "refusing to delete {}: outside the vault folder",
                v.remote_path
            );
            return Err(Rejection::NotConfigured);
        }
        Ok(DeleteContext {
            remote: remote_string(&v.account_id, &v.remote_path),
            drive: acc.kind.rclone_backend() == "drive",
        })
    }

    fn list_context(&self, a: &ListArgs) -> Result<ListContext, Rejection> {
        let cfg = self.config.read().unwrap();
        cfg.account(&a.account_id).ok_or(Rejection::NotConfigured)?;
        Ok(ListContext {
            remote: remote_string(&a.account_id, &a.path),
            base: a.path.trim_matches('/').to_string(),
        })
    }

    fn validate_context(&self, a: &ValidateArgs) -> Result<ValidateContext, String> {
        let cfg = self.config.read().unwrap();
        let p = cfg
            .account(&a.profile_id)
            .ok_or("Account not found")?
            .clone();
        let section = config::section_name(&p.id);
        Ok(ValidateContext {
            remote_root: format!("{section}:"),
            target: remote_string(&p.id, &a.target.path),
            is_path_target: a.target.folder_id.is_none() || !a.target.path.is_empty(),
            sa_key: (p.kind == ProfileKind::DriveServiceAccount)
                .then(|| profiles::sa_key_path(&self.paths, &p.id)),
            section_exists: self.section_exists(&p.id),
            // Test remotes (aliases onto a local folder) need no login.
            has_token: self.test_remote_root.is_some()
                || match rclone_conf::secret_key(p.kind) {
                    Some(key) => self.section_has(&p.id, key),
                    None => true,
                },
            vault: None,
            profile: p,
        })
    }
}

/// The real deletion steps (vault-deletion spec, design D2).
impl crate::deletion::DeleteOps for AppCore {
    fn obsidian(&self, local_path: &str) -> crate::deletion::ObsidianGate {
        use crate::deletion::ObsidianGate::*;
        if !crate::obsidian::monitor::obsidian_running_now() {
            return NotRunning;
        }
        let json = crate::obsidian::registry::registry_path()
            .and_then(|f| std::fs::read_to_string(f).ok());
        match json.and_then(|j| crate::obsidian::registry::is_open_in(&j, local_path)) {
            Some(true) => RunningVaultOpen,
            Some(false) => RunningVaultClosed,
            None => RunningUnknown,
        }
    }
    fn account_root(&self, account_id: &str) -> Option<String> {
        self.config()
            .account(account_id)
            .map(|a| a.root.path.clone())
    }
    async fn retire(&self, vault_id: &str) -> bool {
        self.delete_cancelled.lock().unwrap().remove(vault_id);
        match self.coord.get() {
            Some(c) => c.retire(vault_id).await,
            None => false,
        }
    }
    fn cancelled(&self, vault_id: &str) -> bool {
        self.delete_cancelled.lock().unwrap().remove(vault_id)
    }
    fn unretire(&self, vault_id: &str) {
        if let Some(c) = self.coord.get() {
            c.unretire(vault_id);
        }
    }
    async fn delete_remote(&self, vault_id: &str) -> Result<(), String> {
        match self
            .coord()
            .request(Job::DeleteRemote(vault_id.to_string()))
            .await
        {
            crate::sync::coordinator::JobResult::Deleted(Ok(())) => Ok(()),
            crate::sync::coordinator::JobResult::Deleted(Err(c)) => Err(c.cause),
            crate::sync::coordinator::JobResult::Rejected(r) => {
                Err(crate::commands::rejection_text(&r))
            }
            other => Err(format!("unexpected result {other:?}")),
        }
    }
    fn trash_local(&self, path: &str) -> Result<(), String> {
        library::trash_local(std::path::Path::new(path))
    }
    fn local_exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }
    async fn remove_from_library(&self, vault_id: &str) -> Result<(), String> {
        self.remove_vault(vault_id).await
    }
    fn mark_incomplete(&self, vault_id: &str) {
        if let Some(c) = self.coord.get() {
            c.set_paused(vault_id, Some(config::PauseReason::DeletionIncomplete));
        }
    }
    fn unregister(&self, local_path: &str) {
        if let Some(f) = crate::obsidian::registry::registry_path() {
            if f.exists() {
                if let Err(e) = crate::obsidian::registry::unregister_at(&f, local_path) {
                    log::warn!("could not unregister the deleted vault from Obsidian: {e}");
                }
            }
        }
    }
}

#[cfg(test)]
mod in_flight_tests {
    use super::*;

    #[test]
    fn one_launch_per_vault_at_a_time() {
        let f = Arc::new(InFlight::default());
        let g = f.begin("v").unwrap();
        assert!(f.begin("v").is_none());
        assert!(f.begin("w").is_some());
        drop(g);
        assert!(f.begin("v").is_some());
    }
}
