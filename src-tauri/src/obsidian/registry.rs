//! Read-only check of Obsidian's vault registry (`obsidian.json`). The launcher never writes it.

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
}
