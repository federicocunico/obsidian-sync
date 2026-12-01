//! Vault library rules (vault-library and vault-browser specs): adding and removing vaults,
//! local folder proposal and checks, and dropping files into a vault. Pure where possible so
//! the rules are unit-tested; the IPC layer in `commands` only wires them up.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::accounts::profiles;
use crate::config::{paths, Config, ProfileKind, Vault, DEFAULT_INTERVAL_MIN};

/// Characters refused in vault names (reserved on Windows, or path separators).
const BAD_NAME_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

pub fn check_vault_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Enter a name for the vault".into());
    }
    if n.len() > 100 {
        return Err("The name is too long (100 characters at most)".into());
    }
    if n.starts_with('.')
        || n.chars()
            .any(|c| BAD_NAME_CHARS.contains(&c) || c.is_control())
    {
        return Err("The name cannot start with a dot or contain / \\ : * ? \" < > |".into());
    }
    Ok(n.to_string())
}

/// Default local folder for a vault: `<Documents>/Obsidian/<name>`.
pub fn propose_local_folder(documents: &Path, name: &str) -> PathBuf {
    documents.join("Obsidian").join(name)
}

fn is_inside(child: &str, parent: &str) -> bool {
    let ci = cfg!(any(windows, target_os = "macos"));
    let norm = |s: &str| {
        let s = s.replace('\\', "/");
        let s = s.trim_end_matches('/').to_string();
        if ci {
            s.to_lowercase()
        } else {
            s
        }
    };
    let (c, p) = (norm(child), norm(parent));
    c == p || c.starts_with(&format!("{p}/"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalCheck {
    pub path: String,
    /// The folder does not exist yet and will be created.
    pub will_create: bool,
    /// Contains files but no `.obsidian`: they will be uploaded into the vault.
    pub warning: Option<String>,
}

/// Local vault folder checks (onboarding spec): exists or creatable, writable, not used by or
/// nested with another vault (`except` = the vault being edited), warn about unrelated files.
pub fn check_local_folder(
    cfg: &Config,
    input: &str,
    except: Option<&str>,
) -> Result<LocalCheck, String> {
    let path = paths::normalize(input)?;
    for v in cfg.vaults.iter().filter(|v| Some(v.id.as_str()) != except) {
        // Normalize the stored path the same way (symlinks such as macOS /var → /private/var
        // resolve once the folder exists).
        let other = paths::normalize(&v.local_path).unwrap_or_else(|_| v.local_path.clone());
        if is_inside(&path, &other) || is_inside(&other, &path) {
            return Err(format!(
                "This folder overlaps the folder of the vault \"{}\". Vaults cannot be nested or share a folder.",
                v.name
            ));
        }
    }
    let p = Path::new(&path);
    if p.exists() && !p.is_dir() {
        return Err("This is not a folder".into());
    }
    if !p.exists() {
        // Creatable: the nearest existing ancestor must be a writable directory.
        let mut anc = p.parent();
        while let Some(a) = anc {
            if a.exists() {
                if !a.is_dir() || !writable(a) {
                    return Err("The folder cannot be created here".into());
                }
                break;
            }
            anc = a.parent();
        }
        return Ok(LocalCheck {
            path,
            will_create: true,
            warning: None,
        });
    }
    if !writable(p) {
        return Err("Folder is not writable".into());
    }
    let has_files = std::fs::read_dir(p)
        .map(|mut rd| rd.any(|e| e.is_ok()))
        .unwrap_or(false);
    let warning = (has_files && !p.join(".obsidian").is_dir()).then(|| {
        "This folder already contains files that are not an Obsidian vault. They will be uploaded into the vault.".to_string()
    });
    Ok(LocalCheck {
        path,
        will_create: false,
        warning,
    })
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".om-write-test-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddVaultInput {
    pub account_id: String,
    /// Remote folder, relative to the account base.
    pub remote_path: String,
    pub name: String,
    pub local_path: String,
    /// "New vault" / "Create vault here": create the remote folder and its `.obsidian`.
    #[serde(default)]
    pub create: bool,
}

/// Add a vault to the library. `remote_path` must lie under the account's vault root.
pub fn add_vault(
    cfg: &mut Config,
    account_id: &str,
    remote_path: &str,
    name: &str,
    local: &LocalCheck,
) -> Result<Vault, String> {
    let name = check_vault_name(name)?;
    let acc = cfg.account(account_id).ok_or("Account not found")?;
    let remote_path = remote_path.trim_matches('/').to_string();
    if remote_path.is_empty() || !profiles::is_under(&acc.root.path, &remote_path) {
        return Err("The vault must be inside the account's vault folder".into());
    }
    if let Some(v) = cfg
        .vaults
        .iter()
        .find(|v| v.account_id == account_id && v.remote_path == remote_path)
    {
        return Err(format!(
            "This folder is already in the library as \"{}\"",
            v.name
        ));
    }
    let vault = Vault {
        id: profiles::new_id(),
        name,
        account_id: account_id.to_string(),
        remote_path,
        local_path: local.path.clone(),
        interval_min: DEFAULT_INTERVAL_MIN,
        closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
        extra_excludes: vec![],
    };
    cfg.vaults.push(vault.clone());
    Ok(vault)
}

/// Forget a vault (no file is deleted anywhere).
pub fn remove_vault(cfg: &mut Config, id: &str) -> Result<Vault, String> {
    let i = cfg
        .vaults
        .iter()
        .position(|v| v.id == id)
        .ok_or("Vault not found")?;
    let v = cfg.vaults.remove(i);
    if cfg.last_used_vault.as_deref() == Some(id) {
        cfg.last_used_vault = None;
    }
    Ok(v)
}

/// Human-readable size limit, e.g. "250 GB" or "2 TB".
pub fn format_limit(bytes: u64) -> String {
    const TIB: u64 = 1024 * 1024 * 1024 * 1024;
    if bytes % TIB == 0 {
        format!("{} TB", bytes / TIB)
    } else if bytes >= 1_000_000_000_000 {
        format!("{} TB", bytes / 1_000_000_000_000)
    } else {
        format!("{} GB", bytes / 1_000_000_000)
    }
}

/// Refuse a file bigger than the provider accepts (vault-browser spec: over the limit).
pub fn check_size(kind: ProfileKind, size: u64) -> Result<(), String> {
    match kind.max_file_bytes() {
        Some(max) if size > max => Err(format!(
            "{} accepts files up to {}",
            kind.provider_name(),
            format_limit(max)
        )),
        _ => Ok(()),
    }
}

/// A destination name that does not exist yet: `report.pdf` → `report (2).pdf`, `(3)`, …
pub fn free_name(dir: &Path, file_name: &str) -> PathBuf {
    let first = dir.join(file_name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (file_name.to_string(), String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("unbounded")
}

/// Copy a dropped file into the vault folder `dest_dir` without overwriting anything, calling
/// `progress(copied, total)` along the way. Returns the final path.
pub fn copy_into(
    src: &Path,
    dest_dir: &Path,
    kind: ProfileKind,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(src).map_err(|e| format!("Cannot read {}: {e}", src.display()))?;
    if !meta.is_file() {
        return Err("Only files can be dropped (not folders)".into());
    }
    let total = meta.len();
    check_size(kind, total)?;
    let name = src
        .file_name()
        .ok_or("Invalid file name")?
        .to_string_lossy()
        .to_string();
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let dest = free_name(dest_dir, &name);
    // Write under a temporary name so a half-copied file is never synced.
    let tmp = dest_dir.join(format!(".{name}.om-partial"));
    let res = (|| -> std::io::Result<()> {
        let mut r = std::fs::File::open(src)?;
        let mut w = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 1024 * 1024];
        let mut done = 0u64;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        w.sync_all()?;
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Copy failed: {e}"));
    }
    // `free_name` again in case something appeared meanwhile; never overwrite.
    let dest = if dest.exists() {
        free_name(dest_dir, &name)
    } else {
        dest
    };
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Copy failed: {e}")
    })?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile;

    fn cfg_with_account() -> Config {
        let mut cfg = Config::default();
        cfg.accounts.push(Profile {
            id: "a".into(),
            label: "Dropbox".into(),
            kind: ProfileKind::DropboxOauth,
            client_email: None,
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            root: crate::config::RemoteTarget {
                folder_id: None,
                path: "Obsidian".into(),
            },
            drive_id: None,
            app_client: false,
            validated_at: Some("t".into()),
        });
        cfg
    }

    fn local(p: &Path) -> LocalCheck {
        LocalCheck {
            path: p.to_string_lossy().into(),
            will_create: true,
            warning: None,
        }
    }

    #[test]
    fn names() {
        assert_eq!(check_vault_name("  Lavoro ").unwrap(), "Lavoro");
        assert!(check_vault_name("").is_err());
        assert!(check_vault_name(".hidden").is_err());
        assert!(check_vault_name("a/b").is_err());
        assert!(check_vault_name("a:b").is_err());
    }

    #[test]
    fn default_folder() {
        assert_eq!(
            propose_local_folder(Path::new("/home/me/Documents"), "Lavoro"),
            PathBuf::from("/home/me/Documents/Obsidian/Lavoro")
        );
    }

    #[test]
    fn several_vaults_same_and_other_account() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let a = add_vault(
            &mut cfg,
            "a",
            "Obsidian/Lavoro",
            "Lavoro",
            &local(&d.path().join("L")),
        )
        .unwrap();
        let b = add_vault(
            &mut cfg,
            "a",
            "/Obsidian/Personale/",
            "Personale",
            &local(&d.path().join("P")),
        )
        .unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(b.remote_path, "Obsidian/Personale");
        assert_eq!(cfg.vaults.len(), 2);
        // Same remote folder twice is refused; outside the root too.
        assert!(add_vault(
            &mut cfg,
            "a",
            "Obsidian/Lavoro",
            "X",
            &local(&d.path().join("X"))
        )
        .is_err());
        assert!(add_vault(&mut cfg, "a", "Other/X", "X", &local(&d.path().join("X"))).is_err());
        assert!(add_vault(
            &mut cfg,
            "zz",
            "Obsidian/Y",
            "Y",
            &local(&d.path().join("Y"))
        )
        .is_err());
    }

    #[test]
    fn nested_or_shared_local_folders_refused() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let lav = d.path().join("Obsidian").join("Lavoro");
        let v = add_vault(&mut cfg, "a", "Obsidian/Lavoro", "Lavoro", &local(&lav)).unwrap();
        let nested = lav.join("Progetti");
        let err = check_local_folder(&cfg, &nested.to_string_lossy(), None).unwrap_err();
        assert!(err.contains("cannot be nested"), "{err}");
        assert!(check_local_folder(&cfg, &lav.to_string_lossy(), None).is_err());
        assert!(
            check_local_folder(&cfg, &d.path().join("Obsidian").to_string_lossy(), None).is_err()
        );
        // Editing the same vault may keep its folder.
        assert!(check_local_folder(&cfg, &lav.to_string_lossy(), Some(&v.id)).is_ok());
        // A sibling is fine and will be created.
        let sib = check_local_folder(
            &cfg,
            &d.path().join("Obsidian").join("Lavoro2").to_string_lossy(),
            None,
        )
        .unwrap();
        assert!(sib.will_create && sib.warning.is_none());
    }

    #[test]
    fn unrelated_files_warn() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("x.txt"), "x").unwrap();
        let c = check_local_folder(&Config::default(), &d.path().to_string_lossy(), None).unwrap();
        assert!(c.warning.unwrap().contains("uploaded"));
        std::fs::create_dir(d.path().join(".obsidian")).unwrap();
        let c = check_local_folder(&Config::default(), &d.path().to_string_lossy(), None).unwrap();
        assert!(c.warning.is_none() && !c.will_create);
        let f = d.path().join("x.txt");
        assert!(check_local_folder(&Config::default(), &f.to_string_lossy(), None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn read_only_folder_refused() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let ro = d.path().join("ro");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        if !writable(&ro) {
            let e =
                check_local_folder(&Config::default(), &ro.to_string_lossy(), None).unwrap_err();
            assert_eq!(e, "Folder is not writable");
        } // else: running as root, permissions are not enforced
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn remove_forgets_only_the_entry() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let v = add_vault(
            &mut cfg,
            "a",
            "Obsidian/P",
            "P",
            &local(&d.path().join("P")),
        )
        .unwrap();
        std::fs::create_dir_all(d.path().join("P")).unwrap();
        std::fs::write(d.path().join("P/n.md"), "x").unwrap();
        cfg.last_used_vault = Some(v.id.clone());
        remove_vault(&mut cfg, &v.id).unwrap();
        assert!(cfg.vaults.is_empty() && cfg.last_used_vault.is_none());
        assert!(d.path().join("P/n.md").exists());
        assert!(remove_vault(&mut cfg, &v.id).is_err());
    }

    #[test]
    fn provider_limits() {
        assert!(check_size(ProfileKind::OnedrivePersonal, 249_000_000_000).is_ok());
        let e = check_size(ProfileKind::OnedrivePersonal, 300_000_000_000).unwrap_err();
        assert_eq!(e, "OneDrive accepts files up to 250 GB");
        let e = check_size(ProfileKind::DropboxOauth, 3 * 1024 * 1024 * 1024 * 1024).unwrap_err();
        assert_eq!(e, "Dropbox accepts files up to 2 TB");
        assert!(check_size(ProfileKind::Mega, u64::MAX).is_ok());
    }

    #[test]
    fn drop_keeps_both_on_collision() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let f = src.path().join("report.pdf");
        std::fs::write(&f, vec![7u8; 3 * 1024 * 1024 + 5]).unwrap();
        std::fs::write(vault.path().join("report.pdf"), "old").unwrap();
        let mut calls = vec![];
        let out = copy_into(&f, vault.path(), ProfileKind::DropboxOauth, |d, t| {
            calls.push((d, t))
        })
        .unwrap();
        assert_eq!(out, vault.path().join("report (2).pdf"));
        assert_eq!(
            std::fs::read_to_string(vault.path().join("report.pdf")).unwrap(),
            "old"
        );
        assert_eq!(std::fs::metadata(&out).unwrap().len(), 3 * 1024 * 1024 + 5);
        assert_eq!(
            calls.last(),
            Some(&(3 * 1024 * 1024 + 5, 3 * 1024 * 1024 + 5))
        );
        assert!(calls.len() >= 4);
        let again = copy_into(&f, vault.path(), ProfileKind::DropboxOauth, |_, _| {}).unwrap();
        assert_eq!(again, vault.path().join("report (3).pdf"));
        let noext = src.path().join("README");
        std::fs::write(&noext, "x").unwrap();
        std::fs::write(vault.path().join("README"), "y").unwrap();
        assert_eq!(
            copy_into(&noext, vault.path(), ProfileKind::DropboxOauth, |_, _| {}).unwrap(),
            vault.path().join("README (2)")
        );
        assert!(copy_into(
            src.path(),
            vault.path(),
            ProfileKind::DropboxOauth,
            |_, _| {}
        )
        .is_err());
        // No partial file left behind.
        assert!(!std::fs::read_dir(vault.path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("om-partial")));
    }
}
