//! Boot decision (obsidian-manager-multicloud onboarding and launcher specs): first-run flow
//! at the right step, or the standard launch flow on the last used initialized vault.

use serde::Serialize;

use crate::config::store::Loaded;
use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WizardStep {
    /// "Connect an account".
    Account,
    /// Vault browser at the account's root: open or create a first vault.
    ChooseVault,
    /// A vault's initial resync never completed.
    InitialResync,
}

/// Per-vault baseline status used by [`decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultInit {
    /// Initialized for the current fingerprint.
    pub initialized: bool,
    /// Was initialized, but for another fingerprint (settings changed).
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BootDecision {
    Onboarding {
        step: WizardStep,
        /// The vault the step is about (initial resync).
        vault: Option<String>,
        /// Shown to the user (e.g. why the config was reset).
        notice: Option<String>,
    },
    /// Pre-launch sync of `vault`, then open it; `needs_resync` lists vaults still waiting for
    /// their initial resync (they do not block the others).
    Launch {
        vault: String,
        needs_resync: Vec<String>,
    },
}

/// Decide where startup goes. `init` reports each vault's baseline status.
pub fn decide(loaded: &Loaded<Config>, init: impl Fn(&str) -> VaultInit) -> BootDecision {
    let onboarding = |step, vault, notice| BootDecision::Onboarding {
        step,
        vault,
        notice,
    };
    let cfg = match loaded {
        Loaded::Missing => return onboarding(WizardStep::Account, None, None),
        Loaded::Corrupt { backup, error } => {
            return onboarding(
                WizardStep::Account,
                None,
                Some(format!(
                    "The saved configuration could not be read ({error}). It was kept as {} and setup starts again.",
                    backup.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                )),
            );
        }
        Loaded::Ok(c) => c,
    };
    if cfg.vaults.is_empty() {
        let step = if cfg.accounts.iter().any(|a| a.validated_at.is_some()) {
            WizardStep::ChooseVault
        } else {
            WizardStep::Account
        };
        return onboarding(step, None, None);
    }
    // Last used first, then library order.
    let mut order: Vec<&str> = vec![];
    if let Some(l) = cfg
        .last_used_vault
        .as_deref()
        .filter(|l| cfg.vault(l).is_some())
    {
        order.push(l);
    }
    order.extend(
        cfg.vaults
            .iter()
            .map(|v| v.id.as_str())
            .filter(|id| Some(*id) != cfg.last_used_vault.as_deref()),
    );
    let needs_resync: Vec<String> = order
        .iter()
        .filter(|id| !init(id).initialized)
        .map(|s| s.to_string())
        .collect();
    match order.iter().find(|id| init(id).initialized) {
        Some(v) => BootDecision::Launch {
            vault: v.to_string(),
            needs_resync,
        },
        None => {
            let v = order[0];
            let notice = init(v).stale.then(|| {
                "The vault, account, remote folder or exclusions changed since the last sync. Review the preview and run the initial sync again.".to_string()
            });
            onboarding(WizardStep::InitialResync, Some(v.to_string()), notice)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Profile, ProfileKind, Vault};

    fn account(validated: bool) -> Profile {
        Profile {
            id: "p".into(),
            label: "P".into(),
            kind: ProfileKind::DropboxOauth,
            client_email: None,
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            root: Default::default(),
            drive_id: None,
            app_client: false,
            validated_at: validated.then(|| "t".into()),
        }
    }

    fn vault(id: &str) -> Vault {
        Vault {
            id: id.into(),
            name: id.into(),
            account_id: "p".into(),
            remote_path: format!("Obsidian/{id}"),
            local_path: format!("/v/{id}"),
            interval_min: 5,
            closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
            extra_excludes: vec![],
            added_at: None,
            group_id: None,
            defaults_version: 1,
        }
    }

    fn cfg(vaults: &[&str], last: Option<&str>) -> Config {
        Config {
            accounts: vec![account(true)],
            vaults: vaults.iter().map(|v| vault(v)).collect(),
            last_used_vault: last.map(String::from),
            ..Config::default()
        }
    }

    const NEW: VaultInit = VaultInit {
        initialized: false,
        stale: false,
    };
    const OK: VaultInit = VaultInit {
        initialized: true,
        stale: false,
    };

    #[test]
    fn fresh_install_starts_at_account() {
        assert_eq!(
            decide(&Loaded::Missing, |_| NEW),
            BootDecision::Onboarding {
                step: WizardStep::Account,
                vault: None,
                notice: None
            }
        );
    }

    #[test]
    fn corrupt_config_explains_and_restarts() {
        let d = decide(
            &Loaded::Corrupt {
                backup: "/c/config.json.corrupt-20261129-1".into(),
                error: "EOF".into(),
            },
            |_| NEW,
        );
        match d {
            BootDecision::Onboarding {
                step: WizardStep::Account,
                notice: Some(n),
                ..
            } => assert!(n.contains("config.json.corrupt-20261129-1") && n.contains("EOF")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn account_without_vault_goes_to_vault_browser() {
        let mut c = cfg(&[], None);
        assert!(matches!(
            decide(&Loaded::Ok(c.clone()), |_| NEW),
            BootDecision::Onboarding {
                step: WizardStep::ChooseVault,
                ..
            }
        ));
        c.accounts[0].validated_at = None;
        assert!(matches!(
            decide(&Loaded::Ok(c), |_| NEW),
            BootDecision::Onboarding {
                step: WizardStep::Account,
                ..
            }
        ));
    }

    #[test]
    fn interrupted_onboarding_reopens_at_initial_resync() {
        assert_eq!(
            decide(&Loaded::Ok(cfg(&["a"], None)), |_| NEW),
            BootDecision::Onboarding {
                step: WizardStep::InitialResync,
                vault: Some("a".into()),
                notice: None
            }
        );
        let stale = decide(&Loaded::Ok(cfg(&["a"], None)), |_| VaultInit {
            initialized: false,
            stale: true,
        });
        assert!(matches!(
            stale,
            BootDecision::Onboarding {
                notice: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn launches_last_used_and_lists_uninitialized_without_blocking() {
        let c = cfg(&["a", "b", "c"], Some("b"));
        assert_eq!(
            decide(&Loaded::Ok(c.clone()), |_| OK),
            BootDecision::Launch {
                vault: "b".into(),
                needs_resync: vec![]
            }
        );
        assert_eq!(
            decide(&Loaded::Ok(c), |id| if id == "b" { NEW } else { OK }),
            BootDecision::Launch {
                vault: "a".into(),
                needs_resync: vec!["b".into()]
            }
        );
    }
}
