//! Vault library rules (vault-library and vault-browser specs): adding and removing vaults,
//! local folder proposal and checks, and dropping files into a vault. Pure where possible so
//! the rules are unit-tested; the IPC layer in `commands` only wires them up.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::accounts::profiles;
use crate::config::{paths, Config, Profile, ProfileKind, Vault, DEFAULT_INTERVAL_MIN};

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
    if let Some(e) = unsafe_vault_folder(Path::new(&path), home_dir().as_deref()) {
        return Err(e);
    }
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

/// Whether two connected accounts reach the same cloud storage: the same account, the same
/// OneDrive drive, or the same Dropbox user (vault-library spec: same cloud account connected
/// twice). Providers that report no identity (Google Drive, MEGA) only match themselves.
fn same_cloud_account(a: &Profile, b: &Profile) -> bool {
    if a.id == b.id {
        return true;
    }
    if a.kind != b.kind {
        return false;
    }
    match a.kind {
        ProfileKind::OnedrivePersonal => a.drive_id.is_some() && a.drive_id == b.drive_id,
        ProfileKind::DropboxOauth => match (&a.identity, &b.identity) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
            _ => false,
        },
        _ => false,
    }
}

/// Comparison key of a remote folder: NFC and lowercase, since Dropbox and OneDrive ignore case
/// (on Drive, folders differing only by case are refused too: design D13).
fn remote_key(p: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    p.trim_matches('/').nfc().collect::<String>().to_lowercase()
}

/// Refuse a remote folder that is, contains, or lies inside another vault's folder on the same
/// cloud storage (vault-library spec: vault entries).
fn check_remote_overlap(cfg: &Config, acc: &Profile, remote_path: &str) -> Result<(), String> {
    let new = remote_key(remote_path);
    for v in &cfg.vaults {
        let Some(other_acc) = cfg.account(&v.account_id) else {
            continue;
        };
        if !same_cloud_account(acc, other_acc) {
            continue;
        }
        let other = remote_key(&v.remote_path);
        if new == other {
            return Err(format!(
                "This folder is already in the library as \"{}\"",
                v.name
            ));
        }
        if new.starts_with(&format!("{other}/")) {
            return Err(format!(
                "This folder is inside the vault \"{}\". Vaults cannot be nested.",
                v.name
            ));
        }
        if other.starts_with(&format!("{new}/")) {
            return Err(format!(
                "This folder contains the vault \"{}\". Vaults cannot be nested.",
                v.name
            ));
        }
    }
    Ok(())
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
    check_remote_overlap(cfg, acc, &remote_path)?;
    let vault = Vault {
        id: profiles::new_id(),
        name,
        account_id: account_id.to_string(),
        remote_path,
        local_path: local.path.clone(),
        interval_min: DEFAULT_INTERVAL_MIN,
        closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
        extra_excludes: vec![],
        added_at: Some(chrono::Utc::now().to_rfc3339()),
        group_id: None,
        defaults_version: crate::config::filters::DEFAULTS_CURRENT,
    };
    cfg.vaults.push(vault.clone());
    Ok(vault)
}

/// Why `path` must never be moved to the trash as a vault folder, if it must not: a drive
/// root, the home folder or one of its ancestors, Documents or Desktop (vault-deletion spec:
/// safety gates).
pub fn protected_reason(path: &Path, home: Option<&Path>) -> Option<String> {
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        let s = s.trim_end_matches('/').to_string();
        if crate::obsidian::registry::CASE_INSENSITIVE {
            s.to_lowercase()
        } else {
            s
        }
    };
    if !path.is_absolute() {
        return Some("The vault folder path is not absolute".into());
    }
    if path.parent().is_none() {
        return Some("A drive root cannot be deleted".into());
    }
    if let Some(h) = home {
        let p = norm(path);
        let hs = norm(h);
        let inside_or_home = hs == p || hs.starts_with(&format!("{p}/"));
        if inside_or_home {
            return Some("Your home folder cannot be deleted".into());
        }
        for special in ["Documents", "Desktop"] {
            if p == norm(&h.join(special)) {
                return Some(format!("The {special} folder cannot be deleted"));
            }
        }
    }
    None
}

/// Why `path` cannot be a vault's local folder, if it cannot: the home folder or a folder that
/// contains it, or the root of a drive or volume (vault-library spec: unsafe local folders).
pub fn unsafe_vault_folder(path: &Path, home: Option<&Path>) -> Option<String> {
    const MSG: &str =
        "Choose a dedicated folder for the vault, not your home folder or the root of a drive";
    let norm = |p: &Path| {
        let p =
            paths::normalize(&p.to_string_lossy()).unwrap_or_else(|_| p.to_string_lossy().into());
        let s = p.replace('\\', "/").trim_end_matches('/').to_string();
        if crate::obsidian::registry::CASE_INSENSITIVE {
            s.to_lowercase()
        } else {
            s
        }
    };
    if path.parent().is_none() {
        return Some(MSG.into());
    }
    // A mounted volume's root on macOS.
    if cfg!(target_os = "macos") && path.parent() == Some(Path::new("/Volumes")) {
        return Some(MSG.into());
    }
    if let Some(h) = home {
        let (p, hs) = (norm(path), norm(h));
        if hs == p || hs.starts_with(&format!("{p}/")) {
            return Some(MSG.into());
        }
    }
    None
}

/// The current user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Windows moves files to the Recycle Bin only on fixed drives; elsewhere the shell deletes
/// them for good, so only fixed drives are allowed (design D2).
#[cfg(windows)]
fn on_fixed_drive(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let Some(std::path::Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let mut root: Vec<u16> = prefix.as_os_str().encode_wide().collect();
    root.extend("\\".encode_utf16());
    root.push(0);
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
}

/// Move a vault's local folder to the system trash, or refuse with the reason. Never deletes
/// permanently.
pub fn trash_local(path: &Path) -> Result<(), String> {
    if let Some(r) = protected_reason(path, home_dir().as_deref()) {
        return Err(r);
    }
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    #[cfg(windows)]
    if !on_fixed_drive(path) {
        return Err(
            "This folder is on a drive without a Recycle Bin, so it was not deleted. Delete it yourself if you are sure."
                .into(),
        );
    }
    trash::delete(path).map_err(|e| {
        let bin = if cfg!(windows) {
            "Recycle Bin"
        } else {
            "Trash"
        };
        format!("The folder could not be moved to the {bin}, so it was not deleted: {e}")
    })
}

/// Give vaults added before `added_at` existed the best estimate: when their state folder was
/// created (else last modified). Returns whether anything changed (design D5).
pub fn backfill_added_at(cfg: &mut Config, vault_dir: impl Fn(&str) -> PathBuf) -> bool {
    let mut changed = false;
    for v in cfg.vaults.iter_mut().filter(|v| v.added_at.is_none()) {
        let Ok(meta) = std::fs::metadata(vault_dir(&v.id)) else {
            continue;
        };
        if let Ok(t) = meta.created().or_else(|_| meta.modified()) {
            v.added_at = Some(chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
            changed = true;
        }
    }
    changed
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

/// One dropped item that will be copied.
#[derive(Debug)]
enum DropEntry {
    /// A file: its final name is chosen when copying (`free_name`).
    File { src: PathBuf, size: u64 },
    /// A folder copied into `target` (merged when it exists): every folder to create, and every
    /// file with the folder it goes into.
    Folder {
        target: PathBuf,
        /// `target` got a free name because a file already has the folder's name.
        renamed: bool,
        dirs: Vec<PathBuf>,
        files: Vec<(PathBuf, PathBuf, u64)>,
    },
}

/// A drop that passed every check (vault-browser spec: a drop is checked whole before copying).
#[derive(Debug)]
pub struct DropPlan {
    dest: PathBuf,
    entries: Vec<DropEntry>,
    /// Bytes of all the files to copy.
    pub total: u64,
    /// Links and other entries that are neither file nor folder, not copied.
    pub skipped: usize,
}

impl DropPlan {
    pub fn file_count(&self) -> usize {
        self.entries
            .iter()
            .map(|e| match e {
                DropEntry::File { .. } => 1,
                DropEntry::Folder { files, .. } => files.len(),
            })
            .sum()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DropOutcome {
    /// Final path of each dropped item that was copied, in drop order.
    pub paths: Vec<String>,
    /// Files copied, folders' contents included.
    pub files: usize,
    /// Dropped items that got a new name to keep both.
    pub renamed: usize,
    pub skipped: usize,
}

fn name_of(p: &Path) -> Result<String, String> {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| format!("Invalid name: {}", p.display()))
}

/// The folder `name` inside `dir` for a dropped folder: the existing folder (merge), or a free
/// name when a file already has that name.
fn folder_target(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if p.exists() && !p.is_dir() {
        free_name(dir, name)
    } else {
        p
    }
}

/// Walk the dropped `sources` and check all of them before anything is copied into `dest`:
/// every item readable, every file within the provider limit, no folder copied into itself.
pub fn plan_drop(sources: &[PathBuf], dest: &Path, kind: ProfileKind) -> Result<DropPlan, String> {
    plan_drop_with(sources, dest, |size| check_size(kind, size))
}

/// `plan_drop` with the size rule passed in (tests use a small limit instead of real files of
/// hundreds of gigabytes).
fn plan_drop_with(
    sources: &[PathBuf],
    dest: &Path,
    size_limit: impl Fn(u64) -> Result<(), String>,
) -> Result<DropPlan, String> {
    let mut plan = DropPlan {
        dest: dest.to_path_buf(),
        entries: vec![],
        total: 0,
        skipped: 0,
    };
    let read_meta = |p: &Path| {
        std::fs::symlink_metadata(p).map_err(|e| format!("Cannot read {}: {e}", p.display()))
    };
    let size_ok =
        |p: &Path, size: u64| size_limit(size).map_err(|e| format!("{}: {e}", p.display()));
    for src in sources {
        let meta = read_meta(src)?;
        let ft = meta.file_type();
        if ft.is_file() {
            size_ok(src, meta.len())?;
            plan.total += meta.len();
            plan.entries.push(DropEntry::File {
                src: src.clone(),
                size: meta.len(),
            });
            continue;
        }
        if !ft.is_dir() {
            plan.skipped += 1;
            continue;
        }
        let name = name_of(src)?;
        let target = folder_target(dest, &name);
        // `target` may not exist yet: canonicalize its folder, which does, the same way as `src`.
        let src_n = paths::normalize(&src.to_string_lossy())?;
        let target_n = Path::new(&paths::normalize(&dest.to_string_lossy())?)
            .join(target.file_name().unwrap_or_default())
            .to_string_lossy()
            .into_owned();
        if is_inside(&target_n, &src_n) {
            return Err(format!(
                "The folder \"{name}\" cannot be copied into itself"
            ));
        }
        let (mut dirs, mut files) = (vec![target.clone()], vec![]);
        let mut stack = vec![(src.clone(), target.clone())];
        while let Some((from, to)) = stack.pop() {
            let rd = std::fs::read_dir(&from)
                .map_err(|e| format!("Cannot read {}: {e}", from.display()))?;
            let mut children: Vec<PathBuf> = rd
                .map(|e| e.map(|e| e.path()))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("Cannot read {}: {e}", from.display()))?;
            children.sort();
            for child in children {
                let meta = read_meta(&child)?;
                let ft = meta.file_type();
                if ft.is_file() {
                    size_ok(&child, meta.len())?;
                    plan.total += meta.len();
                    files.push((child, to.clone(), meta.len()));
                } else if ft.is_dir() {
                    let sub = folder_target(&to, &name_of(&child)?);
                    dirs.push(sub.clone());
                    stack.push((child, sub));
                } else {
                    plan.skipped += 1;
                }
            }
        }
        plan.entries.push(DropEntry::Folder {
            renamed: target.file_name() != src.file_name(),
            target,
            dirs,
            files,
        });
    }
    Ok(plan)
}

/// Copy a checked drop, calling `progress(file, copied, total)` with bytes over the whole drop.
/// Files never overwrite: a collision keeps both (`copy_into`).
pub fn run_drop(
    plan: &DropPlan,
    kind: ProfileKind,
    mut progress: impl FnMut(&Path, u64, u64),
) -> Result<DropOutcome, String> {
    let mut out = DropOutcome {
        paths: vec![],
        files: 0,
        renamed: 0,
        skipped: plan.skipped,
    };
    let mut done = 0u64;
    let mut copy = |src: &Path, dir: &Path, size: u64, done: &mut u64| {
        let base = *done;
        let p = copy_into(src, dir, kind, |c, _| progress(src, base + c, plan.total))?;
        if size == 0 {
            progress(src, base, plan.total);
        }
        *done += size;
        Ok::<_, String>(p)
    };
    for entry in &plan.entries {
        match entry {
            DropEntry::File { src, size } => {
                let p = copy(src, &plan.dest, *size, &mut done)?;
                if p.file_name() != src.file_name() {
                    out.renamed += 1;
                }
                out.paths.push(p.to_string_lossy().into_owned());
                out.files += 1;
            }
            DropEntry::Folder {
                target,
                renamed,
                dirs,
                files,
            } => {
                for d in dirs {
                    std::fs::create_dir_all(d)
                        .map_err(|e| format!("Cannot create {}: {e}", d.display()))?;
                }
                for (src, dir, size) in files {
                    copy(src, dir, *size, &mut done)?;
                    out.files += 1;
                }
                if *renamed {
                    out.renamed += 1;
                }
                out.paths.push(target.to_string_lossy().into_owned());
            }
        }
    }
    Ok(out)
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
    fn added_at_set_on_add_and_backfilled_for_old_vaults() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let v = add_vault(
            &mut cfg,
            "a",
            "Obsidian/Nuovo",
            "Nuovo",
            &local(&d.path().join("n")),
        )
        .unwrap();
        assert!(v.added_at.is_some());
        // An old vault: no date, but a state folder on disk.
        let mut old = v.clone();
        old.id = "old".into();
        old.added_at = None;
        old.remote_path = "Obsidian/Old".into();
        cfg.vaults.push(old);
        std::fs::create_dir_all(d.path().join("old")).unwrap();
        let dir = d.path().to_path_buf();
        assert!(backfill_added_at(&mut cfg, |id| dir.join(id)));
        assert!(cfg.vault("old").unwrap().added_at.is_some());
        // Nothing left to fill.
        assert!(!backfill_added_at(&mut cfg, |id| dir.join(id)));
    }

    fn profile(
        id: &str,
        kind: ProfileKind,
        identity: Option<&str>,
        drive: Option<&str>,
    ) -> Profile {
        let mut p = cfg_with_account().accounts.remove(0);
        p.id = id.into();
        p.kind = kind;
        p.identity = identity.map(String::from);
        p.drive_id = drive.map(String::from);
        p
    }

    #[test]
    fn remote_folders_cannot_overlap() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let mut n = 0;
        let mut add = |cfg: &mut Config, acc: &str, path: &str| {
            n += 1;
            add_vault(
                cfg,
                acc,
                path,
                &format!("V{n}"),
                &local(&d.path().join(n.to_string())),
            )
        };
        add(&mut cfg, "a", "Obsidian/Work/Notes").unwrap();
        // Parent, same folder (case, NFC), child.
        assert!(add(&mut cfg, "a", "Obsidian/Work")
            .unwrap_err()
            .contains("contains the vault"));
        assert!(add(&mut cfg, "a", "Obsidian/work/notes")
            .unwrap_err()
            .contains("already in the library"));
        assert!(add(&mut cfg, "a", "Obsidian/Work/Notes/Sub")
            .unwrap_err()
            .contains("inside the vault"));
        add(&mut cfg, "a", "Obsidian/Café").unwrap();
        assert!(add(&mut cfg, "a", "Obsidian/Cafe\u{301}").is_err());
        // Siblings and look-alike prefixes are fine.
        add(&mut cfg, "a", "Obsidian/Work/Notes2").unwrap();
        add(&mut cfg, "a", "Obsidian/Personal").unwrap();
    }

    #[test]
    fn same_cloud_account_connected_twice() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        cfg.accounts[0].identity = Some("me@example.com".into());
        cfg.accounts.push(profile(
            "b",
            ProfileKind::DropboxOauth,
            Some("ME@example.com"),
            None,
        ));
        cfg.accounts
            .push(profile("c", ProfileKind::DropboxOauth, None, None));
        add_vault(
            &mut cfg,
            "a",
            "Obsidian/Lavoro",
            "Lavoro",
            &local(&d.path().join("1")),
        )
        .unwrap();
        // Same Dropbox user through another account: refused.
        assert!(add_vault(
            &mut cfg,
            "b",
            "Obsidian/Lavoro",
            "L2",
            &local(&d.path().join("2"))
        )
        .is_err());
        // No identity reported: the cross-account check is skipped.
        add_vault(
            &mut cfg,
            "c",
            "Obsidian/Lavoro",
            "L3",
            &local(&d.path().join("3")),
        )
        .unwrap();
        // OneDrive: matched by drive id.
        let od = |id: &str, drive: &str| {
            profile(id, ProfileKind::OnedrivePersonal, Some("Name"), Some(drive))
        };
        let (x, y, z) = (od("x", "D1"), od("y", "D1"), od("z", "D2"));
        assert!(same_cloud_account(&x, &y));
        assert!(!same_cloud_account(&x, &z));
        // Different providers never match.
        assert!(!same_cloud_account(&cfg.accounts[0], &x));
    }

    #[test]
    fn unsafe_local_folders_are_refused() {
        let (home, root) = if cfg!(windows) {
            (PathBuf::from(r"C:\Users\me"), PathBuf::from(r"C:\"))
        } else {
            (PathBuf::from("/Users/me"), PathBuf::from("/"))
        };
        let h = Some(home.as_path());
        assert!(unsafe_vault_folder(&root, h).is_some());
        assert!(unsafe_vault_folder(&home, h).is_some());
        assert!(unsafe_vault_folder(home.parent().unwrap(), h).is_some());
        assert_eq!(
            unsafe_vault_folder(&home.join("Documents").join("Vault"), h),
            None
        );
        if cfg!(target_os = "macos") {
            assert!(unsafe_vault_folder(Path::new("/Volumes/USB"), h).is_some());
            assert_eq!(
                unsafe_vault_folder(Path::new("/Volumes/USB/Vault"), h),
                None
            );
        }
        // Through check_local_folder: the real home folder is refused.
        if let Some(real) = home_dir() {
            let e =
                check_local_folder(&Config::default(), &real.to_string_lossy(), None).unwrap_err();
            assert!(e.contains("dedicated folder"), "{e}");
        }
    }

    #[test]
    fn protected_paths_are_refused() {
        let (home, root, other) = if cfg!(windows) {
            (
                PathBuf::from(r"C:\Users\me"),
                PathBuf::from(r"C:\"),
                PathBuf::from(r"C:\Users\me\Documents\Obsidian\Lavoro"),
            )
        } else {
            (
                PathBuf::from("/Users/me"),
                PathBuf::from("/"),
                PathBuf::from("/Users/me/Documents/Obsidian/Lavoro"),
            )
        };
        let h = Some(home.as_path());
        assert!(protected_reason(&root, h).unwrap().contains("drive root"));
        assert!(protected_reason(&home, h).unwrap().contains("home"));
        assert!(protected_reason(home.parent().unwrap(), h)
            .unwrap()
            .contains("home"));
        assert!(protected_reason(&home.join("Documents"), h)
            .unwrap()
            .contains("Documents"));
        assert!(protected_reason(&home.join("Desktop"), h)
            .unwrap()
            .contains("Desktop"));
        assert!(protected_reason(Path::new("relative"), h).is_some());
        assert_eq!(protected_reason(&other, h), None);
        if cfg!(windows) {
            assert!(protected_reason(Path::new(r"c:\users\ME\documents"), h).is_some());
        }
    }

    #[cfg(windows)]
    #[test]
    fn trash_local_moves_a_temp_folder_away() {
        let base = home_dir()
            .unwrap()
            .join("AppData")
            .join("Local")
            .join("Temp");
        let d = tempfile::tempdir_in(&base).unwrap();
        let v = d.path().join("om-trash-test");
        std::fs::create_dir_all(v.join(".obsidian")).unwrap();
        std::fs::write(v.join("note.md"), "x").unwrap();
        trash_local(&v).unwrap();
        assert!(!v.exists());
        assert!(trash_local(&v).is_err(), "a missing folder is refused");
    }

    #[test]
    fn remove_drops_group_membership() {
        let d = tempfile::tempdir().unwrap();
        let mut cfg = cfg_with_account();
        let v = add_vault(&mut cfg, "a", "Obsidian/P", "Personale", &local(d.path())).unwrap();
        cfg.set_library_view(crate::config::LibraryView {
            groups: vec![crate::config::Group {
                id: "g".into(),
                name: "Home".into(),
                collapsed: false,
            }],
            ..Default::default()
        })
        .unwrap();
        cfg.set_vault_group(&v.id, Some("g")).unwrap();
        remove_vault(&mut cfg, &v.id).unwrap();
        assert!(cfg
            .vaults
            .iter()
            .all(|x| x.group_id.as_deref() != Some("g")));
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

    fn write(p: &Path, content: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    /// Every path under `root`, relative, with `/` separators, folders ending in `/`.
    fn tree(root: &Path) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if p.is_dir() {
                    out.push(format!("{rel}/"));
                    walk(root, &p, out);
                } else {
                    out.push(rel);
                }
            }
        }
        let mut out = vec![];
        walk(root, root, &mut out);
        out.sort();
        out
    }

    #[test]
    fn drop_folder_keeps_structure_and_empty_folders() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&src.path().join("Campagna.md"), "note");
        write(&src.path().join("assets/mappa.png"), "png!");
        write(&src.path().join("assets/deep/x/stemma.png"), "s");
        std::fs::create_dir_all(src.path().join("assets/bozze")).unwrap();
        let sources = [src.path().join("Campagna.md"), src.path().join("assets")];
        let plan = plan_drop(&sources, vault.path(), ProfileKind::DropboxOauth).unwrap();
        assert_eq!(plan.total, 4 + 4 + 1);
        assert_eq!(plan.file_count(), 3);
        let mut seen = vec![];
        let out = run_drop(&plan, ProfileKind::DropboxOauth, |_, done, total| {
            seen.push((done, total))
        })
        .unwrap();
        assert_eq!(
            tree(vault.path()),
            vec![
                "Campagna.md",
                "assets/",
                "assets/bozze/",
                "assets/deep/",
                "assets/deep/x/",
                "assets/deep/x/stemma.png",
                "assets/mappa.png",
            ]
        );
        assert_eq!(out.files, 3);
        assert_eq!((out.skipped, out.renamed), (0, 0));
        assert_eq!(
            out.paths,
            vec![
                vault
                    .path()
                    .join("Campagna.md")
                    .to_string_lossy()
                    .to_string(),
                vault.path().join("assets").to_string_lossy().to_string(),
            ]
        );
        // Progress is cumulative over the whole drop.
        assert_eq!(seen.last(), Some(&(9, 9)));
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn drop_folder_merges_into_existing_folder() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&vault.path().join("assets/mappa.png"), "old");
        write(&src.path().join("assets/mappa.png"), "new");
        write(&src.path().join("assets/stemma.png"), "s");
        // A file in the vault with the name of a dropped subfolder: the folder gets a free name.
        write(&vault.path().join("assets/extra"), "file");
        write(&src.path().join("assets/extra/a.md"), "a");
        let plan = plan_drop(
            &[src.path().join("assets")],
            vault.path(),
            ProfileKind::DropboxOauth,
        )
        .unwrap();
        let out = run_drop(&plan, ProfileKind::DropboxOauth, |_, _, _| {}).unwrap();
        assert_eq!(
            tree(vault.path()),
            vec![
                "assets/",
                "assets/extra",
                "assets/extra (2)/",
                "assets/extra (2)/a.md",
                "assets/mappa (2).png",
                "assets/mappa.png",
                "assets/stemma.png",
            ]
        );
        let read = |p: &str| std::fs::read_to_string(vault.path().join(p)).unwrap();
        assert_eq!(read("assets/mappa.png"), "old");
        assert_eq!(read("assets/mappa (2).png"), "new");
        assert_eq!(out.files, 3);
        // The top-level folder kept its name: merged, not renamed.
        assert_eq!(out.renamed, 0);
    }

    #[test]
    fn drop_renamed_top_level_file_is_counted() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&src.path().join("report.pdf"), "new");
        write(&vault.path().join("report.pdf"), "old");
        let plan = plan_drop(
            &[src.path().join("report.pdf")],
            vault.path(),
            ProfileKind::DropboxOauth,
        )
        .unwrap();
        let out = run_drop(&plan, ProfileKind::DropboxOauth, |_, _, _| {}).unwrap();
        assert_eq!(out.renamed, 1);
        assert_eq!(
            out.paths,
            vec![vault
                .path()
                .join("report (2).pdf")
                .to_string_lossy()
                .to_string()]
        );
        assert!(!tree(vault.path()).iter().any(|p| p.contains("om-partial")));
    }

    #[test]
    fn drop_refused_whole_when_a_file_inside_is_too_big() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&src.path().join("notes.md"), "n");
        // A real 300 GB file does not fit on CI runners: an 11-byte file over a 10-byte limit
        // that answers with OneDrive's message stands in for it.
        write(&src.path().join("video/film.mkv"), "0123456789!");
        let onedrive_over_10_bytes = |size: u64| {
            if size > 10 {
                check_size(ProfileKind::OnedrivePersonal, u64::MAX)
            } else {
                Ok(())
            }
        };
        let e = plan_drop_with(
            &[src.path().join("notes.md"), src.path().join("video")],
            vault.path(),
            onedrive_over_10_bytes,
        )
        .unwrap_err();
        assert!(e.contains("film.mkv"), "{e}");
        assert!(e.contains("250 GB"), "{e}");
        assert!(tree(vault.path()).is_empty());
    }

    #[test]
    fn drop_refused_whole_when_an_item_is_missing() {
        let src = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&src.path().join("a.md"), "a");
        let e = plan_drop(
            &[src.path().join("a.md"), src.path().join("b.md")],
            vault.path(),
            ProfileKind::DropboxOauth,
        )
        .unwrap_err();
        assert!(e.contains("b.md"), "{e}");
        assert!(tree(vault.path()).is_empty());
    }

    #[test]
    fn drop_refused_when_folder_would_go_into_itself() {
        let root = tempfile::tempdir().unwrap();
        let vault = root.path().join("Vault");
        write(&vault.join("n.md"), "n");
        write(&vault.join("sub/a.md"), "a");
        for (src, dest) in [
            (vault.clone(), vault.clone()),
            (root.path().to_path_buf(), vault.clone()),
            (vault.join("sub"), vault.clone()),
            (vault.clone(), vault.join("sub")),
        ] {
            let e = plan_drop(std::slice::from_ref(&src), &dest, ProfileKind::DropboxOauth)
                .unwrap_err();
            assert!(e.contains("into itself"), "{src:?} -> {dest:?}: {e}");
        }
        assert_eq!(tree(&vault), vec!["n.md", "sub/", "sub/a.md"]);
    }

    #[test]
    fn drop_skips_links_inside_folders() {
        let src = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        write(&src.path().join("progetti/piano.md"), "p");
        write(&other.path().join("old.md"), "o");
        let link = src.path().join("progetti/archivio");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(other.path(), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(other.path(), &link).is_ok();
        if !made {
            eprintln!("cannot create symlinks here (Windows without developer mode); skipping");
            return;
        }
        let plan = plan_drop(
            &[src.path().join("progetti")],
            vault.path(),
            ProfileKind::DropboxOauth,
        )
        .unwrap();
        let out = run_drop(&plan, ProfileKind::DropboxOauth, |_, _, _| {}).unwrap();
        assert_eq!(tree(vault.path()), vec!["progetti/", "progetti/piano.md"]);
        assert_eq!((out.files, out.skipped), (1, 1));
    }
}
