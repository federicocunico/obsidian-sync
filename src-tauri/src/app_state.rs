//! Shared application state: configuration, engine, coordinator handle.

use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::Serialize;

use crate::accounts::profiles;
use crate::accounts::validate::ValidateContext;
use crate::config::store::{self, AppPaths};
use crate::config::{self, filters, rclone_conf, Config, ProfileKind, Vault};
use crate::rclone::args;
use crate::rclone::runner::{CancelHandle, Engine, RcloneRunner};
use crate::startup::BootDecision;
use crate::sync::coordinator::{CoordinatorHandle, ListArgs, Rejection, ValidateArgs};
use crate::sync::engine::{ContextProvider, ListContext, SyncContext};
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
    /// A newer release found on GitHub (shown as a banner; the user installs it).
    pub update_available: Mutex<Option<crate::update_check::UpdateInfo>>,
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
            update_available: Mutex::new(None),
            pending_route: Mutex::new(None),
        }
    }

    pub fn coord(&self) -> &CoordinatorHandle {
        self.coord.get().expect("coordinator started")
    }

    pub fn config(&self) -> Config {
        self.config.read().unwrap().clone()
    }

    pub fn filters_text(vault: &Vault) -> Result<String, String> {
        filters::render(&vault.extra_excludes)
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
        // Debug builds only: end-to-end smoke tests point every account at a local folder.
        #[cfg(debug_assertions)]
        if std::env::var_os("OGL_E2E_LOCAL_REMOTE").is_some() {
            let text: String = self
                .config
                .read()
                .unwrap()
                .accounts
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

pub fn remote_string(profile_id: &str, path: &str) -> String {
    args::remote_target(&config::section_name(profile_id), path)
}

impl ContextProvider for AppCore {
    fn sync_context(&self, vault_id: &str) -> Result<SyncContext, Rejection> {
        let cfg = self.config.read().unwrap();
        let v = cfg.vault(vault_id).ok_or(Rejection::NotConfigured)?;
        let target = cfg.vault_target(v).ok_or(Rejection::NotConfigured)?;
        let mut excludes: Vec<String> = filters::DEFAULT_EXCLUDES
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
            has_token: match rclone_conf::secret_key(p.kind) {
                Some(key) => self.section_has(&p.id, key),
                None => true,
            },
            vault: None,
            profile: p,
        })
    }
}
