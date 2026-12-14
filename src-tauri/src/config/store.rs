//! Atomic JSON persistence with corrupt-file backup and schema versioning (design D2).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use super::model::{Config, State, CONFIG_SCHEMA_VERSION, STATE_SCHEMA_VERSION};

/// All launcher-owned directories (Tauri path resolver dirs, keyed by bundle identifier).
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    pub fn config_json(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }
    pub fn rclone_conf(&self) -> PathBuf {
        self.config_dir.join("rclone.conf")
    }
    /// v0.1 layout only (read by the import).
    pub fn filters_txt(&self) -> PathBuf {
        self.config_dir.join("filters.txt")
    }
    pub fn filters_dir(&self) -> PathBuf {
        self.config_dir.join("filters")
    }
    /// Per-vault filters file (design D1).
    pub fn vault_filters(&self, vault_id: &str) -> PathBuf {
        self.filters_dir().join(format!("{vault_id}.txt"))
    }
    pub fn vault_dir(&self, vault_id: &str) -> PathBuf {
        self.data_dir.join("vaults").join(vault_id)
    }
    pub fn vault_state(&self, vault_id: &str) -> PathBuf {
        self.vault_dir(vault_id).join("state.json")
    }
    /// Per-vault bisync `--workdir`.
    pub fn vault_workdir(&self, vault_id: &str) -> PathBuf {
        self.vault_dir(vault_id).join("bisync")
    }
    pub fn credentials_dir(&self) -> PathBuf {
        self.config_dir.join("credentials")
    }
    /// v0.1 layout only (read by the import).
    pub fn state_json(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }
    /// v0.1 layout only (read by the import).
    pub fn bisync_workdir(&self) -> PathBuf {
        self.data_dir.join("bisync")
    }
    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join("rclone-cache")
    }
    pub fn runs_dir(&self) -> PathBuf {
        self.log_dir.join("runs")
    }

    pub fn ensure(&self) -> io::Result<()> {
        for d in [
            &self.config_dir,
            &self.data_dir,
            &self.log_dir,
            &self.credentials_dir(),
            &self.filters_dir(),
            &self.cache_dir(),
            &self.runs_dir(),
        ] {
            fs::create_dir_all(d)?;
        }
        Ok(())
    }
}

/// Write `data` to `path` atomically: `*.tmp` → fsync → rename.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    write_atomic_with_hook(path, data, |_| Ok(()))
}

/// Same as [`write_atomic`], with a hook called after the temp file is synced and before the
/// rename. Tests use it to simulate a crash mid-write.
pub(crate) fn write_atomic_with_hook(
    path: &Path,
    data: &[u8],
    before_rename: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = tmp_path(path);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    if let Err(e) = before_rename(&tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, path)?;
    // Persist the rename itself where the platform allows syncing a directory.
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        if let Ok(d) = fs::File::open(parent) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

#[derive(Debug)]
pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// The file could not be parsed. It was moved to `backup`.
    Corrupt {
        backup: PathBuf,
        error: String,
    },
}

/// Load JSON; a file that fails to parse is renamed to `<name>.corrupt-<ts>`.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<Loaded<T>> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Loaded::Missing),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => Ok(Loaded::Ok(v)),
        Err(e) => {
            let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(format!(".corrupt-{ts}"));
            let backup = path.with_file_name(name);
            fs::rename(path, &backup)?;
            Ok(Loaded::Corrupt {
                backup,
                error: e.to_string(),
            })
        }
    }
}

/// Load `config.json`, applying forward migrations (and keeping a backup of the old version).
pub fn load_config(paths: &AppPaths) -> io::Result<Loaded<Config>> {
    let path = paths.config_json();
    match load_json::<serde_json::Value>(&path)? {
        Loaded::Missing => Ok(Loaded::Missing),
        Loaded::Corrupt { backup, error } => Ok(Loaded::Corrupt { backup, error }),
        Loaded::Ok(value) => {
            let version = value
                .get("schema_version")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            if version > CONFIG_SCHEMA_VERSION {
                return corrupt(
                    &path,
                    format!("config schema {version} is newer than this app supports"),
                );
            }
            if version < 2 {
                // v0.1 configurations live under the old app identifier and are imported from
                // there (config::import); a v1 file here is unexpected.
                return corrupt(
                    &path,
                    format!("config schema {version} is not supported here"),
                );
            }
            let migrated = migrate_config(value, version);
            match serde_json::from_value::<Config>(migrated) {
                Ok(cfg) => {
                    if version != CONFIG_SCHEMA_VERSION {
                        let mut name = path.file_name().unwrap_or_default().to_os_string();
                        name.push(format!(".v{version}.bak"));
                        fs::copy(&path, path.with_file_name(name))?;
                        write_json(&path, &cfg)?;
                    }
                    Ok(Loaded::Ok(cfg))
                }
                Err(e) => corrupt(&path, e.to_string()),
            }
        }
    }
}

fn corrupt<T>(path: &Path, error: String) -> io::Result<Loaded<T>> {
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{ts}"));
    let backup = path.with_file_name(name);
    fs::rename(path, &backup)?;
    Ok(Loaded::Corrupt { backup, error })
}

/// Step-by-step forward migrations from schema 2 on; each future version adds one
/// `if version < N { … }` block. (Schema 1 is handled by the import from v0.1.)
fn migrate_config(mut value: serde_json::Value, version: u32) -> serde_json::Value {
    let _ = version;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("schema_version".into(), CONFIG_SCHEMA_VERSION.into());
    }
    value
}

pub fn save_config(paths: &AppPaths, cfg: &Config) -> io::Result<()> {
    write_json(&paths.config_json(), cfg)
}

/// A vault's `state.json` is derived data: a corrupt one is backed up and replaced by a fresh
/// default.
pub fn load_vault_state(paths: &AppPaths, vault_id: &str) -> io::Result<State> {
    load_state_at(&paths.vault_state(vault_id))
}

pub fn save_vault_state(paths: &AppPaths, vault_id: &str, state: &State) -> io::Result<()> {
    write_json(&paths.vault_state(vault_id), state)
}

pub fn load_state_at(path: &Path) -> io::Result<State> {
    Ok(match load_json::<State>(path)? {
        Loaded::Ok(s) if s.schema_version <= STATE_SCHEMA_VERSION => s,
        Loaded::Ok(_) | Loaded::Missing | Loaded::Corrupt { .. } => State::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::model::*;

    fn paths(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.join("cfg"),
            data_dir: dir.join("data"),
            log_dir: dir.join("log"),
        }
    }

    fn sample() -> Config {
        Config {
            schema_version: CONFIG_SCHEMA_VERSION,
            accounts: vec![Profile {
                id: "abc".into(),
                label: "Work".into(),
                kind: ProfileKind::DriveOauth,
                client_email: None,
                shared_drive_id: None,
                custom_client: false,
                identity: Some("me@example.com".into()),
                root: RemoteTarget {
                    folder_id: None,
                    path: "Obsidian".into(),
                },
                drive_id: None,
                app_client: false,
                validated_at: None,
            }],
            vaults: vec![Vault {
                id: "v1".into(),
                name: "My Vault".into(),
                account_id: "abc".into(),
                remote_path: "Obsidian/My Vault".into(),
                local_path: "/Users/me/My Vault".into(),
                interval_min: 7,
                closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
                extra_excludes: vec!["*.pdf".into()],
                added_at: None,
                group_id: None,
                defaults_version: 1,
            }],
            last_used_vault: Some("v1".into()),
            library: Default::default(),
            appearance: Default::default(),
            updates: Default::default(),
        }
    }

    #[test]
    fn v1_file_in_new_location_is_not_loaded() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        p.ensure().unwrap();
        fs::write(p.config_json(), br#"{"schema_version":1,"profiles":[]}"#).unwrap();
        assert!(matches!(load_config(&p).unwrap(), Loaded::Corrupt { .. }));
    }

    #[test]
    fn config_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        p.ensure().unwrap();
        let c = sample();
        save_config(&p, &c).unwrap();
        match load_config(&p).unwrap() {
            Loaded::Ok(back) => assert_eq!(back, c),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn missing_config() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(
            load_config(&paths(d.path())).unwrap(),
            Loaded::Missing
        ));
    }

    #[test]
    fn simulated_crash_mid_write_keeps_previous_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.json");
        write_atomic(&f, b"{\"old\":true}").unwrap();
        let err = write_atomic_with_hook(&f, b"{\"new\":tr", |_| {
            Err(io::Error::other("simulated crash"))
        });
        assert!(err.is_err());
        assert_eq!(fs::read(&f).unwrap(), b"{\"old\":true}");
        assert!(!d.path().join("config.json.tmp").exists());
    }

    #[test]
    fn corrupt_config_is_backed_up() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        p.ensure().unwrap();
        fs::write(p.config_json(), b"{ not json").unwrap();
        match load_config(&p).unwrap() {
            Loaded::Corrupt { backup, .. } => {
                assert!(backup
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("config.json.corrupt-"));
                assert_eq!(fs::read(&backup).unwrap(), b"{ not json");
                assert!(!p.config_json().exists());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn state_round_trip_and_corrupt_reset() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        p.ensure().unwrap();
        let s = State {
            initialized: true,
            baseline_fingerprint: Some("ff".into()),
            paused: Some(PauseReason::SafetyStop),
            consecutive_transient: 2,
            ..State::default()
        };
        save_vault_state(&p, "v1", &s).unwrap();
        assert_eq!(load_vault_state(&p, "v1").unwrap(), s);
        assert_eq!(
            load_vault_state(&p, "v2").unwrap(),
            State::default(),
            "per vault"
        );
        fs::write(p.vault_state("v1"), b"garbage").unwrap();
        assert_eq!(load_vault_state(&p, "v1").unwrap(), State::default());
    }
}
