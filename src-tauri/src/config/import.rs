//! One-time import of a v0.1 "Obsidian GDrive Launcher" installation (app-identity spec;
//! design D8). The old files are only read and copied, never changed, so reinstalling v0.1
//! keeps working.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::model::{self, Config, Profile, RemoteTarget, Vault, DEFAULT_ROOT_PATH};
use super::store::{self, AppPaths};
use super::v1;

/// Bundle identifier of v0.1, which names its config/data/log directories.
pub const OLD_IDENTIFIER: &str = "io.github.federicocunico.obsidian-gdrive-launcher";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    /// No v0.1 configuration found.
    Nothing,
    /// Imported; the named vault is the first library vault (if v0.1 had one).
    Imported { vault: Option<String> },
    /// The old configuration could not be read; nothing was imported.
    Failed { reason: String },
}

/// The v0.1 directories next to the new ones: same parents, old identifier.
pub fn legacy_paths(new: &AppPaths) -> Option<AppPaths> {
    let swap = |p: &Path| p.parent().map(|parent| parent.join(OLD_IDENTIFIER));
    Some(AppPaths {
        config_dir: swap(&new.config_dir)?,
        data_dir: swap(&new.data_dir)?,
        log_dir: swap(&new.log_dir)?,
    })
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

fn copy_if_exists(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_file() {
        if let Some(p) = to.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(from, to)?;
    }
    Ok(())
}

fn parent_path(path: &str) -> String {
    path.trim_matches('/')
        .rsplit_once('/')
        .map(|(p, _)| p.to_string())
        .unwrap_or_default()
}

fn last_segment(path: &str) -> Option<String> {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn account_from(p: &v1::Profile, root: RemoteTarget) -> Profile {
    Profile {
        id: p.id.clone(),
        label: p.label.clone(),
        kind: p.kind,
        client_email: p.client_email.clone(),
        shared_drive_id: p.shared_drive_id.clone(),
        custom_client: p.custom_client,
        identity: p.identity.clone(),
        root,
        drive_id: None,
        app_client: false,
        validated_at: p.validated_at.clone(),
    }
}

/// Import from `old` into `new`. Does nothing when `new` already has a configuration.
pub fn import_v01(old: &AppPaths, new: &AppPaths) -> ImportOutcome {
    if new.config_json().exists() {
        return ImportOutcome::Nothing;
    }
    let bytes = match fs::read(old.config_json()) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return ImportOutcome::Nothing,
        Err(e) => {
            return ImportOutcome::Failed {
                reason: e.to_string(),
            }
        }
    };
    let old_cfg: v1::Config = match serde_json::from_slice(&bytes) {
        Ok(c) => c,
        Err(e) => {
            return ImportOutcome::Failed {
                reason: format!("the v0.1 configuration could not be read ({e})"),
            }
        }
    };
    match do_import(old, new, &old_cfg) {
        Ok(vault) => ImportOutcome::Imported { vault },
        Err(e) => ImportOutcome::Failed {
            reason: e.to_string(),
        },
    }
}

fn do_import(old: &AppPaths, new: &AppPaths, old_cfg: &v1::Config) -> io::Result<Option<String>> {
    new.ensure()?;
    let mut cfg = Config::default();
    let bound = old_cfg.vault.as_ref();
    for p in &old_cfg.profiles {
        let root = match bound {
            Some(b) if b.profile_id == p.id => RemoteTarget {
                folder_id: b.remote_target.folder_id.clone(),
                path: parent_path(&b.remote_target.path),
            },
            _ => match &p.target {
                Some(t) => RemoteTarget {
                    folder_id: t.folder_id.clone(),
                    path: parent_path(&t.path),
                },
                None => RemoteTarget {
                    folder_id: None,
                    path: DEFAULT_ROOT_PATH.into(),
                },
            },
        };
        cfg.accounts.push(account_from(p, root));
    }

    // Secrets and remotes: same section names (p_<id>), so bisync listing names match.
    copy_if_exists(&old.rclone_conf(), &new.rclone_conf())?;
    copy_dir(&old.credentials_dir(), &new.credentials_dir())?;

    let mut imported = None;
    if let Some(b) = bound {
        let id = crate::accounts::profiles::new_id();
        let name = last_segment(&b.path)
            .or_else(|| last_segment(&b.remote_target.path))
            .unwrap_or_else(|| "Vault".into());
        let vault = Vault {
            id: id.clone(),
            name: name.clone(),
            account_id: b.profile_id.clone(),
            remote_path: b.remote_target.path.trim_matches('/').to_string(),
            local_path: b.path.clone(),
            interval_min: old_cfg.sync.interval_min,
            closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
            extra_excludes: old_cfg.sync.extra_excludes.clone(),
            added_at: None,
            group_id: None,
            defaults_version: 1,
        };

        // Filters: copied verbatim together with bisync's `.md5` sidecar.
        let old_filters = old.filters_txt();
        let new_filters = new.vault_filters(&id);
        copy_if_exists(&old_filters, &new_filters)?;
        copy_if_exists(&md5_path(&old_filters), &md5_path(&new_filters))?;
        copy_dir(&old.bisync_workdir(), &new.vault_workdir(&id))?;

        // State: keep "initialized" when v0.1 considered its baseline current.
        let mut state = store::load_state_at(&old.state_json())?;
        let filters_txt = fs::read_to_string(&old_filters).unwrap_or_default();
        let old_fp =
            model::baseline_fingerprint(&b.path, &b.profile_id, &b.remote_target, &filters_txt);
        if state.is_initialized_for(Some(&old_fp)) {
            let target = RemoteTarget {
                folder_id: b.remote_target.folder_id.clone(),
                path: vault.remote_path.clone(),
            };
            state.baseline_fingerprint = Some(model::baseline_fingerprint(
                &vault.local_path,
                &vault.account_id,
                &target,
                &filters_txt,
            ));
        } else {
            state.initialized = false;
        }
        store::save_vault_state(new, &id, &state)?;
        cfg.vaults.push(vault);
        cfg.last_used_vault = Some(id);
        imported = Some(name);
    }

    // The config is written last: an earlier failure leaves no configuration behind.
    store::save_config(new, &cfg)?;
    Ok(imported)
}

/// bisync keeps the hash of its filters file next to it as `<file>.md5`.
pub fn md5_path(filters: &Path) -> PathBuf {
    let mut name = filters.file_name().unwrap_or_default().to_os_string();
    name.push(".md5");
    filters.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::model::{ProfileKind, State};

    fn dirs(root: &Path, id: &str) -> AppPaths {
        AppPaths {
            config_dir: root.join("cfg").join(id),
            data_dir: root.join("data").join(id),
            log_dir: root.join("log").join(id),
        }
    }

    fn write_v1(old: &AppPaths, initialized: bool) {
        old.ensure().unwrap();
        let cfg = serde_json::json!({
            "schema_version": 1,
            "vault": {"path": "/Users/me/Notes", "profile_id": "p1",
                      "remote_target": {"folder_id": null, "path": "Obsidian/Notes"}},
            "sync": {"interval_min": 7, "extra_excludes": ["*.pdf"]},
            "profiles": [
                {"id": "p1", "label": "Dropbox", "kind": "dropbox_oauth",
                 "target": {"folder_id": null, "path": "Obsidian/Notes"},
                 "validated_at": "2026-11-29T00:00:00Z"},
                {"id": "p2", "label": "Drive", "kind": "drive_oauth", "custom_client": true}
            ]
        });
        fs::write(old.config_json(), serde_json::to_vec(&cfg).unwrap()).unwrap();
        fs::write(old.rclone_conf(), "[p_p1]\ntype = dropbox\ntoken = {}\n").unwrap();
        fs::write(old.credentials_dir().join("p2.client.json"), "{}").unwrap();
        let filters = crate::config::filters::render(1, &["*.pdf".into()]).unwrap();
        fs::write(old.filters_txt(), &filters).unwrap();
        fs::write(md5_path(&old.filters_txt()), "abc").unwrap();
        fs::create_dir_all(old.bisync_workdir()).unwrap();
        fs::write(old.bisync_workdir().join("x.path1.lst"), "L").unwrap();
        let t = RemoteTarget {
            folder_id: None,
            path: "Obsidian/Notes".into(),
        };
        let fp = model::baseline_fingerprint("/Users/me/Notes", "p1", &t, &filters);
        let st = State {
            initialized,
            baseline_fingerprint: Some(fp),
            ..State::default()
        };
        store::write_json(&old.state_json(), &st).unwrap();
    }

    #[test]
    fn imports_v01_and_keeps_baseline() {
        let d = tempfile::tempdir().unwrap();
        let old = dirs(d.path(), OLD_IDENTIFIER);
        let new = dirs(d.path(), "io.github.federicocunico.obsidian-manager");
        write_v1(&old, true);
        let before = fs::read(old.config_json()).unwrap();
        assert_eq!(legacy_paths(&new).unwrap().config_dir, old.config_dir);

        let out = import_v01(&old, &new);
        assert_eq!(
            out,
            ImportOutcome::Imported {
                vault: Some("Notes".into())
            }
        );
        let cfg = match store::load_config(&new).unwrap() {
            store::Loaded::Ok(c) => c,
            o => panic!("{o:?}"),
        };
        assert_eq!(cfg.accounts.len(), 2);
        let a = cfg.account("p1").unwrap();
        assert_eq!(a.kind, ProfileKind::DropboxOauth);
        assert_eq!(a.root.path, "Obsidian");
        let v = &cfg.vaults[0];
        assert_eq!(
            (v.name.as_str(), v.remote_path.as_str()),
            ("Notes", "Obsidian/Notes")
        );
        assert_eq!(
            (v.interval_min, v.extra_excludes.clone()),
            (7, vec!["*.pdf".to_string()])
        );
        assert_eq!(cfg.last_used_vault.as_deref(), Some(v.id.as_str()));
        // Baseline kept: state initialized for the new fingerprint.
        let st = store::load_vault_state(&new, &v.id).unwrap();
        let filters = fs::read_to_string(new.vault_filters(&v.id)).unwrap();
        let fp = model::baseline_fingerprint(
            &v.local_path,
            &v.account_id,
            &cfg.vault_target(v).unwrap(),
            &filters,
        );
        assert!(st.is_initialized_for(Some(&fp)));
        // Files copied.
        assert!(new.rclone_conf().is_file());
        assert!(new.credentials_dir().join("p2.client.json").is_file());
        assert_eq!(
            fs::read_to_string(md5_path(&new.vault_filters(&v.id))).unwrap(),
            "abc"
        );
        assert!(new.vault_workdir(&v.id).join("x.path1.lst").is_file());
        // Old files untouched.
        assert_eq!(fs::read(old.config_json()).unwrap(), before);
        // Second start: nothing more to import.
        assert_eq!(import_v01(&old, &new), ImportOutcome::Nothing);
    }

    #[test]
    fn uninitialized_stays_uninitialized() {
        let d = tempfile::tempdir().unwrap();
        let old = dirs(d.path(), OLD_IDENTIFIER);
        let new = dirs(d.path(), "new");
        write_v1(&old, false);
        import_v01(&old, &new);
        let cfg = match store::load_config(&new).unwrap() {
            store::Loaded::Ok(c) => c,
            o => panic!("{o:?}"),
        };
        assert!(
            !store::load_vault_state(&new, &cfg.vaults[0].id)
                .unwrap()
                .initialized
        );
    }

    #[test]
    fn corrupt_or_missing_imports_nothing() {
        let d = tempfile::tempdir().unwrap();
        let old = dirs(d.path(), OLD_IDENTIFIER);
        let new = dirs(d.path(), "new");
        assert_eq!(import_v01(&old, &new), ImportOutcome::Nothing);
        old.ensure().unwrap();
        fs::write(old.config_json(), "{ broken").unwrap();
        assert!(matches!(
            import_v01(&old, &new),
            ImportOutcome::Failed { .. }
        ));
        assert!(!new.config_json().exists());
        assert_eq!(fs::read_to_string(old.config_json()).unwrap(), "{ broken");
    }
}
