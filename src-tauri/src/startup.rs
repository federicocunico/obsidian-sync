//! Boot decision (design D12): onboarding at the right step, or the standard launch flow.

use serde::Serialize;

use crate::config::store::Loaded;
use crate::config::{Config, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WizardStep {
    Vault,
    Account,
    Interval,
    InitialResync,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BootDecision {
    Onboarding {
        step: WizardStep,
        /// Shown to the user (e.g. why the config was reset).
        notice: Option<String>,
    },
    Launch,
}

/// Decide where startup goes. `fingerprint` is the current config's baseline fingerprint.
pub fn decide(loaded: &Loaded<Config>, state: &State, fingerprint: Option<&str>) -> BootDecision {
    let cfg = match loaded {
        Loaded::Missing => {
            return BootDecision::Onboarding {
                step: WizardStep::Vault,
                notice: None,
            };
        }
        Loaded::Corrupt { backup, error } => {
            return BootDecision::Onboarding {
                step: WizardStep::Vault,
                notice: Some(format!(
                    "The saved configuration could not be read ({error}). It was kept as {} and setup starts again.",
                    backup.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                )),
            };
        }
        Loaded::Ok(c) => c,
    };
    let Some(vault) = &cfg.vault else {
        return BootDecision::Onboarding {
            step: WizardStep::Vault,
            notice: None,
        };
    };
    let bound_ok = cfg
        .profiles
        .iter()
        .any(|p| p.id == vault.profile_id && p.validated_at.is_some());
    if !bound_ok {
        return BootDecision::Onboarding {
            step: WizardStep::Account,
            notice: None,
        };
    }
    if !state.is_initialized_for(fingerprint) {
        let notice = (state.initialized).then(|| {
            "The vault, account, remote folder or exclusions changed since the last sync. Review the preview and run the initial sync again.".to_string()
        });
        return BootDecision::Onboarding {
            step: WizardStep::InitialResync,
            notice,
        };
    }
    BootDecision::Launch
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Profile, ProfileKind, RemoteTarget, VaultBinding};

    fn cfg(validated: bool) -> Config {
        Config {
            vault: Some(VaultBinding {
                path: "/v".into(),
                profile_id: "p".into(),
                remote_target: RemoteTarget::default(),
            }),
            profiles: vec![Profile {
                id: "p".into(),
                label: "P".into(),
                kind: ProfileKind::DropboxOauth,
                client_email: None,
                shared_drive_id: None,
                custom_client: false,
                identity: None,
                target: Some(RemoteTarget::default()),
                validated_at: validated.then(|| "t".into()),
            }],
            ..Config::default()
        }
    }

    fn init(fp: &str) -> State {
        State {
            initialized: true,
            baseline_fingerprint: Some(fp.into()),
            ..State::default()
        }
    }

    #[test]
    fn fresh_install() {
        assert_eq!(
            decide(&Loaded::Missing, &State::default(), None),
            BootDecision::Onboarding {
                step: WizardStep::Vault,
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
            &State::default(),
            None,
        );
        match d {
            BootDecision::Onboarding {
                step: WizardStep::Vault,
                notice: Some(n),
            } => {
                assert!(n.contains("config.json.corrupt-20261129-1") && n.contains("EOF"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn partial_configs_resume_at_right_step() {
        let mut c = Config::default();
        assert!(matches!(
            decide(&Loaded::Ok(c.clone()), &State::default(), None),
            BootDecision::Onboarding {
                step: WizardStep::Vault,
                ..
            }
        ));
        c = cfg(false);
        assert!(matches!(
            decide(&Loaded::Ok(c), &State::default(), Some("fp")),
            BootDecision::Onboarding {
                step: WizardStep::Account,
                ..
            }
        ));
    }

    #[test]
    fn interrupted_onboarding_reopens_at_initial_resync() {
        assert_eq!(
            decide(&Loaded::Ok(cfg(true)), &State::default(), Some("fp")),
            BootDecision::Onboarding {
                step: WizardStep::InitialResync,
                notice: None
            }
        );
    }

    #[test]
    fn fingerprint_mismatch_requires_resync() {
        let d = decide(&Loaded::Ok(cfg(true)), &init("old"), Some("new"));
        assert!(matches!(
            d,
            BootDecision::Onboarding {
                step: WizardStep::InitialResync,
                notice: Some(_)
            }
        ));
    }

    #[test]
    fn initialized_launches() {
        assert_eq!(
            decide(&Loaded::Ok(cfg(true)), &init("fp"), Some("fp")),
            BootDecision::Launch
        );
    }
}
