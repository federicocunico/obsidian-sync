//! Obsidian's vault registry (`obsidian.json`): check whether a vault is registered, and register
//! one while Obsidian is closed. `obsidian://open?path=` only opens vaults listed there.
//!
//! Obsidian reads the file at start and rewrites it from memory, so it is written only while
//! Obsidian is not running, atomically, keeping every other field, after a backup copy.

use std::path::{Path, PathBuf};

use crate::config::paths;

/// Location of `obsidian.json` for the current OS user.
pub fn registry_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support/obsidian/obsidian.json"))
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("obsidian").join("obsidian.json"))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("obsidian/obsidian.json"))
    }
}

/// Registered vault paths in an `obsidian.json` document.
pub fn vault_paths(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return vec![];
    };
    v.get("vaults")
        .and_then(|m| m.as_object())
        .map(|m| {
            m.values()
                .filter_map(|e| e.get("path").and_then(|p| p.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Compare normalized paths: case-insensitive on Windows and macOS, exact elsewhere.
pub fn same(a: &str, b: &str, case_insensitive: bool) -> bool {
    let norm = |s: &str| {
        let style = if s.contains('\\') || s.get(1..2) == Some(":") {
            paths::Style::Windows
        } else {
            paths::Style::Posix
        };
        paths::normalize_lexical(s, style).unwrap_or_else(|_| s.to_string())
    };
    let (x, y) = (norm(a), norm(b));
    if case_insensitive {
        x.to_lowercase() == y.to_lowercase()
    } else {
        x == y
    }
}

pub fn is_registered_in(json: &str, vault: &str, case_insensitive: bool) -> bool {
    vault_paths(json)
        .iter()
        .any(|p| same(p, vault, case_insensitive))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    Registered,
    NotRegistered,
    /// `obsidian.json` missing or unreadable (Obsidian never ran).
    Unknown,
}

pub fn check(vault: &str) -> Registration {
    check_at(registry_path().as_deref(), vault)
}

pub fn check_at(file: Option<&Path>, vault: &str) -> Registration {
    let Some(f) = file else {
        return Registration::Unknown;
    };
    match std::fs::read_to_string(f) {
        Ok(json) => {
            if is_registered_in(&json, vault, cfg!(any(windows, target_os = "macos"))) {
                Registration::Registered
            } else {
                Registration::NotRegistered
            }
        }
        Err(_) => Registration::Unknown,
    }
}

/// `json` (the current `obsidian.json`, or `None` when there is none) with `vault` added under a
/// new 16-hex-digit id. Refuses a file that is not a JSON object, rather than replace it.
pub fn with_vault(json: Option<&str>, vault: &str, id: &str, ts_ms: u64) -> Result<String, String> {
    let mut root = match json.map(str::trim) {
        None | Some("") => serde_json::json!({}),
        Some(t) => serde_json::from_str::<serde_json::Value>(t)
            .map_err(|e| format!("obsidian.json is not valid JSON: {e}"))?,
    };
    let obj = root
        .as_object_mut()
        .ok_or("obsidian.json is not a JSON object")?;
    let vaults = obj
        .entry("vaults")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("obsidian.json: \"vaults\" is not an object")?;
    vaults.insert(
        id.to_string(),
        serde_json::json!({ "path": vault, "ts": ts_ms }),
    );
    serde_json::to_string(&root).map_err(|e| e.to_string())
}

/// Register `vault` in `obsidian.json` (the caller makes sure Obsidian is not running). A vault
/// already registered is left as is. The previous file is kept as `obsidian.json.bak`.
pub fn register(vault: &str) -> Result<(), String> {
    let file = registry_path().ok_or("Obsidian's settings folder is unknown")?;
    register_at(&file, vault)
}

pub fn register_at(file: &Path, vault: &str) -> Result<(), String> {
    let current = match std::fs::read_to_string(file) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Could not read {}: {e}", file.display())),
    };
    if let Some(c) = &current {
        if is_registered_in(c, vault, cfg!(any(windows, target_os = "macos"))) {
            return Ok(());
        }
    }
    let id: String = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let next = with_vault(current.as_deref(), vault, &id, ts)?;
    let dir = file.parent().ok_or("obsidian.json has no parent folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if current.is_some() {
        std::fs::copy(file, file.with_extension("json.bak"))
            .map_err(|e| format!("Could not back up obsidian.json: {e}"))?;
    }
    let tmp = file.with_extension("json.om-tmp");
    std::fs::write(&tmp, next).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Could not write {}: {e}", file.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = r#"{"vaults":{"a1b2c3d4e5f6a7b8":{"path":"/Users/me/My Notes #1","ts":1732870000000,"open":true},"ffff":{"path":"/Users/me/Work/","ts":1}},"frame":"hidden"}"#;
    const WIN: &str = r#"{"vaults":{"0123456789abcdef":{"path":"C:\\Users\\me\\Vault","ts":1732870000000,"open":true}}}"#;

    #[test]
    fn parses_fixture_registries() {
        assert_eq!(vault_paths(MAC).len(), 2);
        assert!(vault_paths("not json").is_empty());
        assert!(vault_paths(r#"{"frame":"x"}"#).is_empty());
    }

    #[test]
    fn normalized_case_insensitive_compare() {
        assert!(is_registered_in(MAC, "/Users/me/My Notes #1", true));
        assert!(
            is_registered_in(MAC, "/users/ME/work", true),
            "trailing slash + case"
        );
        assert!(!is_registered_in(MAC, "/users/ME/work", false));
        assert!(!is_registered_in(MAC, "/Users/me/Other", true));
        assert!(is_registered_in(WIN, r"c:\users\me\vault\", true));
        assert!(is_registered_in(WIN, r"C:/Users/me/Vault", true));
    }

    #[test]
    fn check_reads_but_never_writes() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("obsidian.json");
        std::fs::write(&f, MAC).unwrap();
        let before = std::fs::metadata(&f).unwrap().modified().unwrap();
        assert_eq!(
            check_at(Some(&f), "/Users/me/Work"),
            if cfg!(any(windows, target_os = "macos")) || true {
                Registration::Registered
            } else {
                Registration::NotRegistered
            }
        );
        assert_eq!(
            check_at(Some(&f), "/Users/me/Nope"),
            Registration::NotRegistered
        );
        assert_eq!(
            check_at(Some(&d.path().join("missing.json")), "/x"),
            Registration::Unknown
        );
        assert_eq!(std::fs::read_to_string(&f).unwrap(), MAC);
        assert_eq!(std::fs::metadata(&f).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn with_vault_keeps_other_fields() {
        let out = with_vault(Some(MAC), "/Users/me/New", "0011223344556677", 5).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["frame"], "hidden");
        assert_eq!(v["vaults"].as_object().unwrap().len(), 3);
        assert_eq!(v["vaults"]["0011223344556677"]["path"], "/Users/me/New");
        assert_eq!(v["vaults"]["a1b2c3d4e5f6a7b8"]["open"], true);
    }

    #[test]
    fn with_vault_creates_and_refuses_garbage() {
        let out = with_vault(None, r"C:\Users\me\V", "00", 1).unwrap();
        assert!(is_registered_in(&out, r"C:\Users\me\V", true));
        assert!(with_vault(Some("not json"), "/x", "00", 1).is_err());
        assert!(with_vault(Some("[1]"), "/x", "00", 1).is_err());
        assert!(with_vault(Some(r#"{"vaults":3}"#), "/x", "00", 1).is_err());
    }

    #[test]
    fn register_at_writes_once_with_backup() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("obsidian").join("obsidian.json");
        register_at(&f, "/Users/me/A").unwrap();
        assert_eq!(check_at(Some(&f), "/Users/me/A"), Registration::Registered);
        assert!(!f.with_extension("json.bak").exists(), "nothing to back up");
        register_at(&f, "/Users/me/B").unwrap();
        let json = std::fs::read_to_string(&f).unwrap();
        assert_eq!(vault_paths(&json).len(), 2);
        assert_eq!(
            vault_paths(&std::fs::read_to_string(f.with_extension("json.bak")).unwrap()).len(),
            1
        );
        register_at(&f, "/Users/me/B").unwrap();
        assert_eq!(
            vault_paths(&std::fs::read_to_string(&f).unwrap()).len(),
            2,
            "no duplicate"
        );
    }
}
