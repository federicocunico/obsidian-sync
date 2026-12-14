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

/// Paths of the vaults Obsidian marks as open (`"open": true`). `None` when the document is not
/// a readable registry.
pub fn open_vault_paths(json: &str) -> Option<Vec<String>> {
    let v = serde_json::from_str::<serde_json::Value>(json).ok()?;
    let m = v.get("vaults")?.as_object()?;
    Some(
        m.values()
            .filter(|e| e.get("open").and_then(|o| o.as_bool()) == Some(true))
            .filter_map(|e| e.get("path").and_then(|p| p.as_str()).map(String::from))
            .collect(),
    )
}

/// Is `vault` open in Obsidian according to `json`? `None` when unreadable.
pub fn is_open_in(json: &str, vault: &str) -> Option<bool> {
    Some(
        open_vault_paths(json)?
            .iter()
            .any(|p| same(p, vault, CASE_INSENSITIVE)),
    )
}

/// Path comparison mode of the supported platforms' file systems.
pub const CASE_INSENSITIVE: bool = cfg!(any(windows, target_os = "macos"));

/// Source of the open-vault set (the real `obsidian.json` in production, a fake in tests).
pub trait RegistrySource: Send + 'static {
    /// Paths currently marked open, or `None` when the registry cannot be read.
    fn open_paths(&mut self) -> Option<Vec<String>>;
}

/// Reads `obsidian.json` again only when its modification time changes.
#[derive(Default)]
pub struct FileRegistry {
    file: Option<PathBuf>,
    seen: Option<(std::time::SystemTime, Option<Vec<String>>)>,
}

impl FileRegistry {
    pub fn new() -> Self {
        Self::at(registry_path())
    }
    pub fn at(file: Option<PathBuf>) -> Self {
        Self { file, seen: None }
    }
}

impl RegistrySource for FileRegistry {
    fn open_paths(&mut self) -> Option<Vec<String>> {
        let f = self.file.as_ref()?;
        let mtime = std::fs::metadata(f).and_then(|m| m.modified()).ok()?;
        if let Some((t, paths)) = &self.seen {
            if *t == mtime {
                return paths.clone();
            }
        }
        let paths = std::fs::read_to_string(f)
            .ok()
            .and_then(|j| open_vault_paths(&j));
        self.seen = Some((mtime, paths.clone()));
        paths
    }
}

/// Compare two paths to the same folder (obsidian-launcher spec): symbolic links and aliases
/// resolved when the folder exists, then lexically normalized and NFC (macOS file names are
/// often NFD), and case-insensitive only on case-insensitive filesystems (Windows, macOS).
pub fn same(a: &str, b: &str, case_insensitive: bool) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let norm = |s: &str| {
        // `dunce` keeps Windows paths free of the `\\?\` prefix that canonicalize adds.
        let resolved = dunce::canonicalize(s)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| s.to_string());
        let style = if resolved.contains('\\') || resolved.get(1..2) == Some(":") {
            paths::Style::Windows
        } else {
            paths::Style::Posix
        };
        let lexical = paths::normalize_lexical(&resolved, style).unwrap_or(resolved);
        lexical.nfc().collect::<String>()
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

/// `json` without the entries of `vault`, or `None` when it has none (or is unreadable).
pub fn without_vault(json: &str, vault: &str) -> Option<String> {
    let mut root = serde_json::from_str::<serde_json::Value>(json).ok()?;
    let vaults = root.get_mut("vaults")?.as_object_mut()?;
    let before = vaults.len();
    vaults.retain(|_, e| {
        !e.get("path")
            .and_then(|p| p.as_str())
            .is_some_and(|p| same(p, vault, CASE_INSENSITIVE))
    });
    (vaults.len() != before).then(|| serde_json::to_string(&root).ok())?
}

/// Unregister a deleted vault (the caller makes sure Obsidian is not running). Keeps
/// `obsidian.json.bak` and writes atomically, like `register_at`.
pub fn unregister_at(file: &Path, vault: &str) -> Result<(), String> {
    let current = std::fs::read_to_string(file)
        .map_err(|e| format!("Could not read {}: {e}", file.display()))?;
    let Some(next) = without_vault(&current, vault) else {
        return Ok(());
    };
    std::fs::copy(file, file.with_extension("json.bak"))
        .map_err(|e| format!("Could not back up {}: {e}", file.display()))?;
    let tmp = file.with_extension("json.om-tmp");
    std::fs::write(&tmp, next).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Could not write {}: {e}", file.display())
    })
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

    #[test]
    fn open_flags() {
        assert_eq!(
            open_vault_paths(MAC).unwrap(),
            vec!["/Users/me/My Notes #1".to_string()]
        );
        let win = r#"{"vaults":{"a":{"path":"C:\\Users\\Me\\Lavoro","open":true},"b":{"path":"C:\\X","open":false},"c":{"path":"C:\\Y"}}}"#;
        assert_eq!(open_vault_paths(win).unwrap().len(), 1);
        assert_eq!(open_vault_paths("not json"), None);
        assert_eq!(open_vault_paths(r#"{"frame":"x"}"#), None);
        if CASE_INSENSITIVE {
            assert_eq!(is_open_in(win, r"c:\users\me\lavoro"), Some(true));
        }
        assert_eq!(is_open_in(win, r"C:\X"), Some(false));
        assert_eq!(is_open_in("{", r"C:\X"), None);
    }

    #[test]
    fn file_registry_rereads_on_change() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("obsidian.json");
        let mut r = FileRegistry::at(Some(f.clone()));
        assert_eq!(r.open_paths(), None);
        std::fs::write(&f, r#"{"vaults":{"a":{"path":"/a","open":true}}}"#).unwrap();
        assert_eq!(r.open_paths().unwrap(), vec!["/a".to_string()]);
        std::fs::write(&f, r#"{"vaults":{"a":{"path":"/a","open":false}}}"#).unwrap();
        let t = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(t)
            .unwrap();
        assert_eq!(r.open_paths().unwrap(), Vec::<String>::new());
    }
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
            Registration::Registered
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

    /// A vault opened in Obsidian through a symbolic link is the same vault as its resolved
    /// path (obsidian-launcher spec).
    #[test]
    #[cfg(unix)]
    fn same_resolves_symlinks() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        std::fs::create_dir_all(real.join("Lavoro")).unwrap();
        let link = d.path().join("Documents");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let via_link = link.join("Lavoro").to_string_lossy().into_owned();
        let resolved = std::fs::canonicalize(real.join("Lavoro")).unwrap();
        let resolved = resolved.to_string_lossy();
        assert!(same(&via_link, &resolved, false));
        let json = format!(r#"{{"vaults":{{"a":{{"path":{via_link:?},"open":true}}}}}}"#);
        assert_eq!(is_open_in(&json, &resolved), Some(true));
        assert!(is_registered_in(&json, &resolved, false));
        assert!(without_vault(&json, &resolved).is_some());
    }

    #[test]
    fn same_ignores_unicode_normalization() {
        let nfd = "/Users/me/Cafe\u{301}";
        let nfc = "/Users/me/Café";
        assert!(same(nfd, nfc, false));
        let json = format!(r#"{{"vaults":{{"a":{{"path":"{nfd}"}}}}}}"#);
        assert!(is_registered_in(&json, nfc, true));
    }

    #[test]
    fn same_windows_drive_letter_case() {
        assert!(same(r"C:\Users\me\Vault", r"c:\users\ME\Vault\", true));
        assert!(!same(r"C:\Users\me\Vault", r"C:\Users\me\Other", true));
    }
}
