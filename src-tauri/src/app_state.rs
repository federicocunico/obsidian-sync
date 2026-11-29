//! Shared application state: configuration, engine, coordinator handle (design D1 `app_state`).

use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::Serialize;

use crate::accounts::profiles;
use crate::accounts::validate::ValidateContext;
use crate::config::store::{self, AppPaths};
use crate::config::{self, filters, rclone_conf, Config, ProfileKind, RemoteTarget};
use crate::rclone::args;
use crate::rclone::runner::{CancelHandle, Engine, RcloneRunner};
use crate::startup::BootDecision;
use crate::sync::coordinator::{CoordinatorHandle, Rejection, ValidateArgs};
use crate::sync::engine::{ContextProvider, SyncContext};
use crate::sync::runs::RunLog;

/// Where the launcher currently is in its startup flow (shown by the status window).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Boot {
    Starting,
    Onboarding {
        decision: BootDecision,
    },
    CheckingUpdates,
    Updating {
        downloaded: u64,
        total: Option<u64>,
    },
    Syncing,
    /// Pre-launch sync did not succeed: Retry / Open anyway / View log / Recover.
    Decision {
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
    /// Last update-check problem shown in the status view ("Update could not be verified").
    pub update_error: Mutex<Option<String>>,
    /// Vault folder chosen in the wizard before an account is bound.
    pub pending_vault: Mutex<Option<String>>,
    /// Route the window should show once it has loaded.
    pub pending_route: Mutex<Option<String>>,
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
            update_error: Mutex::new(None),
            pending_vault: Mutex::new(None),
            pending_route: Mutex::new(None),
        }
    }

    pub fn coord(&self) -> &CoordinatorHandle {
        self.coord.get().expect("coordinator started")
    }

    pub fn config(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn filters_text(cfg: &Config) -> Result<String, String> {
        filters::render(&cfg.sync.extra_excludes)
    }

    /// Current baseline fingerprint, `None` when the vault is not fully configured.
    pub fn fingerprint_of(cfg: &Config) -> Option<String> {
        let v = cfg.vault.as_ref()?;
        let f = Self::filters_text(cfg).ok()?;
        Some(config::baseline_fingerprint(
            &v.path,
            &v.profile_id,
            &v.remote_target,
            &f,
        ))
    }

    pub fn fingerprint(&self) -> Option<String> {
        Self::fingerprint_of(&self.config.read().unwrap())
    }

    /// Persist config.json and filters.txt atomically, then rewrite rclone.conf under the
    /// engine lock. `new_token` replaces one profile's stored token after a login.
    pub async fn persist(
        &self,
        cfg: Config,
        new_token: Option<(String, String)>,
    ) -> Result<(), String> {
        let filters_txt = Self::filters_text(&cfg)?;
        store::save_config(&self.paths, &cfg)
            .map_err(|e| format!("Could not save settings: {e}"))?;
        store::write_atomic(&self.paths.filters_txt(), filters_txt.as_bytes())
            .map_err(|e| format!("Could not save filters: {e}"))?;
        *self.config.write().unwrap() = cfg.clone();
        let conf_path = self.paths.rclone_conf();
        let paths = self.paths.clone();
        let res = self
            .runner
            .with_lock(move || -> std::io::Result<()> {
                let clients: Vec<_> = cfg
                    .profiles
                    .iter()
                    .map(|p| {
                        profiles::load_client(&paths, &p.id).map(|c| (c.client_id, c.client_secret))
                    })
                    .collect();
                let inputs: Vec<_> =
                    cfg.profiles
                        .iter()
                        .zip(clients)
                        .map(|(p, client)| rclone_conf::SectionInput {
                            profile: p,
                            target: target_for(&cfg, &p.id),
                            service_account_file: (p.kind == ProfileKind::DriveServiceAccount)
                                .then(|| {
                                    profiles::sa_key_path(&paths, &p.id)
                                        .to_string_lossy()
                                        .into_owned()
                                }),
                            client,
                            new_token: new_token
                                .as_ref()
                                .filter(|(id, _)| id == &p.id)
                                .map(|(_, t)| t.clone()),
                        })
                        .collect();
                rclone_conf::write(&conf_path, &inputs)
            })
            .await;
        res.map_err(|e| format!("Could not write the rclone configuration: {e}"))?;
        // Debug builds only: end-to-end smoke tests point every profile at a local folder.
        #[cfg(debug_assertions)]
        if std::env::var_os("OGL_E2E_LOCAL_REMOTE").is_some() {
            let text: String = self
                .config
                .read()
                .unwrap()
                .profiles
                .iter()
                .map(|p| format!("[{}]\ntype = local\n", p.section()))
                .collect();
            let _ = store::write_atomic(&self.paths.rclone_conf(), text.as_bytes());
        }
        if let Some(c) = self.coord.get() {
            c.config_changed();
        }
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

/// The bound profile uses the vault's target; others use their own chosen target.
pub fn target_for<'a>(cfg: &'a Config, profile_id: &str) -> Option<&'a RemoteTarget> {
    match &cfg.vault {
        Some(v) if v.profile_id == profile_id => Some(&v.remote_target),
        _ => profiles::find(cfg, profile_id).and_then(|p| p.target.as_ref()),
    }
}

pub fn remote_string(profile_id: &str, target: &RemoteTarget) -> String {
    args::remote_target(&config::section_name(profile_id), &target.path)
}

impl ContextProvider for AppCore {
    fn sync_context(&self) -> Result<SyncContext, Rejection> {
        let cfg = self.config.read().unwrap();
        let v = cfg.vault.as_ref().ok_or(Rejection::NotConfigured)?;
        let mut excludes: Vec<String> = filters::DEFAULT_EXCLUDES
            .iter()
            .map(|s| s.to_string())
            .collect();
        excludes.extend(cfg.sync.extra_excludes.iter().cloned());
        Ok(SyncContext {
            vault: v.path.clone().into(),
            remote: remote_string(&v.profile_id, &v.remote_target),
            filters_file: self.paths.filters_txt(),
            workdir: self.paths.bisync_workdir(),
            cache_dir: self.paths.cache_dir(),
            excludes,
            windows: cfg!(windows),
        })
    }

    fn validate_context(&self, a: &ValidateArgs) -> Result<ValidateContext, String> {
        let cfg = self.config.read().unwrap();
        let p = profiles::find(&cfg, &a.profile_id)
            .ok_or("Account not found")?
            .clone();
        let section = config::section_name(&p.id);
        Ok(ValidateContext {
            remote_root: format!("{section}:"),
            target: remote_string(&p.id, &a.target),
            is_path_target: a.target.folder_id.is_none(),
            sa_key: (p.kind == ProfileKind::DriveServiceAccount)
                .then(|| profiles::sa_key_path(&self.paths, &p.id)),
            section_exists: self.section_exists(&p.id),
            has_token: self.section_has(&p.id, "token"),
            vault: cfg.vault.as_ref().map(|v| v.path.clone().into()),
            profile: p,
        })
    }
}
