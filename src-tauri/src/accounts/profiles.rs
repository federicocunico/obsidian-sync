//! Account profile CRUD, Service Account key handling and remote target parsing
//! (remote-accounts spec).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::store::{write_atomic, AppPaths};
use crate::config::{Config, Profile, ProfileKind, RemoteTarget, DEFAULT_ROOT_PATH};

/// Make a file readable only by the current user (0600 on Unix, user-only ACL on Windows).
pub fn restrict_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let user = std::env::var("USERNAME").map_err(io::Error::other)?;
        // Remove inherited ACEs and grant full control to the current user only.
        let st = std::process::Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{user}:F"))
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !st.success() {
            return Err(io::Error::other(format!("icacls failed with {st}")));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaKeyInfo {
    pub client_email: String,
    pub project_id: Option<String>,
}

/// Check a Service Account key: valid JSON, `type == service_account`, `client_email` and
/// `private_key` present.
pub fn check_sa_key(bytes: &[u8]) -> Result<SaKeyInfo, String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
        "The file is not valid JSON, so it is not a Service Account key".to_string()
    })?;
    let ty = v.get("type").and_then(|t| t.as_str());
    if ty != Some("service_account") {
        let hint = if v.get("installed").is_some() || v.get("web").is_some() {
            " (it looks like an OAuth client-secret file)"
        } else {
            ""
        };
        return Err(format!(
            "The file is not a Service Account key{hint}: its \"type\" must be \"service_account\""
        ));
    }
    let email = v
        .get("client_email")
        .and_then(|e| e.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("The Service Account key has no client_email")?;
    v.get("private_key")
        .and_then(|e| e.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("The Service Account key has no private_key")?;
    Ok(SaKeyInfo {
        client_email: email.to_string(),
        project_id: v
            .get("project_id")
            .and_then(|p| p.as_str())
            .map(String::from),
    })
}

pub fn check_sa_key_file(path: &Path) -> Result<SaKeyInfo, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read the key file: {e}"))?;
    check_sa_key(&bytes)
}

pub fn sa_key_path(paths: &AppPaths, id: &str) -> PathBuf {
    paths.credentials_dir().join(format!("{id}.json"))
}

pub fn client_path(paths: &AppPaths, id: &str) -> PathBuf {
    paths.credentials_dir().join(format!("{id}.client.json"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OauthClient {
    pub client_id: String,
    pub client_secret: String,
}

pub fn load_client(paths: &AppPaths, id: &str) -> Option<OauthClient> {
    let bytes = std::fs::read(client_path(paths, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_secret(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic(path, bytes)?;
    restrict_permissions(path)
}

static DRIVE_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{5,}$").unwrap());
static DRIVE_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://drive\.google\.com/(?:drive/(?:u/\d+/)?(?:folders|shared-drives)/([A-Za-z0-9_-]+)|open\?(?:.*&)?id=([A-Za-z0-9_-]+))").unwrap()
});

pub const DRIVE_LOGIN_PATH_ONLY: &str = "With Google login, enter a folder path under My Drive (for example Obsidian/MyVault). The launcher creates it and can only see the files it syncs itself.";

pub const FOLDER_REF_FORMATS: &str = "Enter a Drive folder ID (e.g. 1AbCdEf…) or a folder URL such as https://drive.google.com/drive/folders/<id>";

/// Extract a Drive folder ID from a bare ID or a Drive folder URL.
pub fn parse_drive_folder_ref(input: &str) -> Result<String, String> {
    let s = input.trim();
    if let Some(c) = DRIVE_URL.captures(s) {
        let id = c.get(1).or_else(|| c.get(2)).unwrap().as_str();
        return Ok(id.to_string());
    }
    if DRIVE_ID.is_match(s) {
        return Ok(s.to_string());
    }
    Err(FOLDER_REF_FORMATS.into())
}

/// Normalize a remote path target (Dropbox path or path under My Drive): `/` separators,
/// no leading/trailing slash, no `.`/`..` segments.
pub fn parse_remote_path(input: &str) -> Result<String, String> {
    let s = input.trim().replace('\\', "/");
    let mut parts = Vec::new();
    for seg in s.split('/') {
        match seg.trim() {
            "" => {}
            "." | ".." => return Err("The folder path must not contain . or .. segments".into()),
            p => parts.push(p.to_string()),
        }
    }
    Ok(parts.join("/"))
}

/// Build a target from the user's input: for Drive, a folder ID/URL or a path; for Dropbox, a
/// path. `as_folder_ref` selects the ID/URL interpretation.
pub fn parse_target(
    kind: ProfileKind,
    input: &str,
    as_folder_ref: bool,
) -> Result<RemoteTarget, String> {
    match kind {
        ProfileKind::DriveServiceAccount => Ok(RemoteTarget {
            folder_id: Some(parse_drive_folder_ref(input)?),
            path: String::new(),
        }),
        // drive.file scope: the launcher only sees folders it created itself, so a folder chosen
        // by ID/URL would be invisible. Use a path; the launcher creates it.
        ProfileKind::DriveOauth if as_folder_ref => Err(DRIVE_LOGIN_PATH_ONLY.into()),
        ProfileKind::DriveOauth
        | ProfileKind::DropboxOauth
        | ProfileKind::OnedrivePersonal
        | ProfileKind::Mega => Ok(RemoteTarget {
            folder_id: None,
            path: parse_remote_path(input)?,
        }),
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn check_label(label: &str) -> Result<String, String> {
    let l = label.trim();
    if l.is_empty() {
        return Err("Enter a label for the account".into());
    }
    if l.chars().count() > 80 {
        return Err("The label is too long (max 80 characters)".into());
    }
    Ok(l.to_string())
}

/// Create a Service Account profile, copying the key into app storage with user-only access.
/// Its vault root is the shared folder (`folder_ref`).
pub fn add_sa_profile(
    cfg: &mut Config,
    paths: &AppPaths,
    label: &str,
    key_file: &Path,
    folder_ref: &str,
    shared_drive_id: Option<&str>,
) -> Result<Profile, String> {
    let label = check_label(label)?;
    let bytes = std::fs::read(key_file).map_err(|e| format!("Cannot read the key file: {e}"))?;
    let info = check_sa_key(&bytes)?;
    let root = parse_target(ProfileKind::DriveServiceAccount, folder_ref, true)?;
    let id = new_id();
    std::fs::create_dir_all(paths.credentials_dir()).map_err(|e| e.to_string())?;
    write_secret(&sa_key_path(paths, &id), &bytes)
        .map_err(|e| format!("Cannot store the key: {e}"))?;
    let p = Profile {
        id,
        label,
        kind: ProfileKind::DriveServiceAccount,
        client_email: Some(info.client_email),
        shared_drive_id: shared_drive_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        custom_client: false,
        identity: None,
        root,
        drive_id: None,
        app_client: false,
        validated_at: None,
    };
    cfg.accounts.push(p.clone());
    Ok(p)
}

fn default_root() -> RemoteTarget {
    RemoteTarget {
        folder_id: None,
        path: DEFAULT_ROOT_PATH.into(),
    }
}

/// Create a user-login profile after a successful login. The token goes to rclone.conf.
pub fn add_oauth_profile(
    cfg: &mut Config,
    paths: &AppPaths,
    kind: ProfileKind,
    label: &str,
    client: Option<OauthClient>,
    identity: Option<String>,
) -> Result<Profile, String> {
    if !kind.is_oauth() {
        return Err("Not a user-login account type".into());
    }
    let label = check_label(label)?;
    let id = new_id();
    if let Some(c) = &client {
        std::fs::create_dir_all(paths.credentials_dir()).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec(c).map_err(|e| e.to_string())?;
        write_secret(&client_path(paths, &id), &bytes).map_err(|e| e.to_string())?;
    }
    let p = Profile {
        id,
        label,
        kind,
        client_email: None,
        shared_drive_id: None,
        custom_client: client.is_some(),
        identity,
        root: default_root(),
        drive_id: None,
        app_client: false,
        validated_at: None,
    };
    cfg.accounts.push(p.clone());
    Ok(p)
}

/// Create an experimental MEGA account. The password goes (obscured) to rclone.conf only.
pub fn add_mega_profile(cfg: &mut Config, label: &str, email: &str) -> Result<Profile, String> {
    let label = check_label(label)?;
    let email = email.trim();
    if !email.contains('@') {
        return Err("Enter the email address of your MEGA account".into());
    }
    let p = Profile {
        id: new_id(),
        label,
        kind: ProfileKind::Mega,
        client_email: None,
        shared_drive_id: None,
        custom_client: false,
        identity: Some(email.to_string()),
        root: default_root(),
        drive_id: None,
        app_client: false,
        validated_at: None,
    };
    cfg.accounts.push(p.clone());
    Ok(p)
}

pub fn find<'a>(cfg: &'a Config, id: &str) -> Option<&'a Profile> {
    cfg.account(id)
}

pub fn find_mut<'a>(cfg: &'a mut Config, id: &str) -> Option<&'a mut Profile> {
    cfg.account_mut(id)
}

/// Names of the vaults that use an account.
pub fn vaults_using(cfg: &Config, id: &str) -> Vec<String> {
    cfg.vaults
        .iter()
        .filter(|v| v.account_id == id)
        .map(|v| v.name.clone())
        .collect()
}

/// Disconnect an account that no vault uses, removing its stored credentials. The rclone.conf
/// section is dropped by the next conf write (made under the engine lock).
pub fn delete_profile(cfg: &mut Config, paths: &AppPaths, id: &str) -> Result<(), String> {
    let used = vaults_using(cfg, id);
    if !used.is_empty() {
        return Err(format!(
            "This account is used by: {}. Remove those vaults from the library first.",
            used.join(", ")
        ));
    }
    let before = cfg.accounts.len();
    cfg.accounts.retain(|p| p.id != id);
    if cfg.accounts.len() == before {
        return Err("Account not found".into());
    }
    for p in [sa_key_path(paths, id), client_path(paths, id)] {
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not delete {}: {e}", p.display())),
        }
    }
    Ok(())
}

/// Change an account's vault root. Vaults outside the new root are refused; validation is
/// cleared.
pub fn set_root(cfg: &mut Config, id: &str, root: RemoteTarget) -> Result<(), String> {
    let outside: Vec<String> = cfg
        .vaults
        .iter()
        .filter(|v| v.account_id == id && !is_under(&root.path, &v.remote_path))
        .map(|v| v.name.clone())
        .collect();
    if !outside.is_empty() {
        return Err(format!(
            "These vaults would be outside the new folder: {}. Remove them first.",
            outside.join(", ")
        ));
    }
    let p = find_mut(cfg, id).ok_or("Account not found")?;
    if p.root != root {
        p.root = root;
        p.validated_at = None;
    }
    Ok(())
}

/// Is `path` equal to `root` or below it (`/`-separated, relative)?
pub fn is_under(root: &str, path: &str) -> bool {
    let r = root.trim_matches('/');
    let p = path.trim_matches('/');
    r.is_empty() || p == r || p.starts_with(&format!("{r}/"))
}

pub fn mark_validated(cfg: &mut Config, id: &str, at: &str) -> Result<(), String> {
    find_mut(cfg, id).ok_or("Account not found")?.validated_at = Some(at.to_string());
    Ok(())
}

pub fn rename(cfg: &mut Config, id: &str, label: &str) -> Result<(), String> {
    let label = check_label(label)?;
    find_mut(cfg, id).ok_or("Account not found")?.label = label;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SA: &str = r#"{"type":"service_account","project_id":"p","private_key_id":"k","private_key":"-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----\n","client_email":"sync@p.iam.gserviceaccount.com"}"#;
    const CLIENT_SECRET: &str =
        r#"{"installed":{"client_id":"x.apps.googleusercontent.com","client_secret":"GOCSPX-x"}}"#;

    fn paths(d: &Path) -> AppPaths {
        let p = AppPaths {
            config_dir: d.join("cfg"),
            data_dir: d.join("data"),
            log_dir: d.join("log"),
        };
        p.ensure().unwrap();
        p
    }

    #[test]
    fn sa_key_checks() {
        assert_eq!(
            check_sa_key(SA.as_bytes()).unwrap().client_email,
            "sync@p.iam.gserviceaccount.com"
        );
        let e = check_sa_key(CLIENT_SECRET.as_bytes()).unwrap_err();
        assert!(e.contains("not a Service Account key"), "{e}");
        assert!(e.contains("OAuth client-secret"));
        assert!(check_sa_key(b"{ nope")
            .unwrap_err()
            .contains("not valid JSON"));
        assert!(
            check_sa_key(br#"{"type":"service_account","private_key":"x"}"#)
                .unwrap_err()
                .contains("client_email")
        );
        assert!(
            check_sa_key(br#"{"type":"service_account","client_email":"a@b"}"#)
                .unwrap_err()
                .contains("private_key")
        );
    }

    #[test]
    fn add_sa_copies_key_with_user_only_permissions() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        let downloads = d.path().join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let src = downloads.join("key.json");
        std::fs::write(&src, SA).unwrap();
        let mut cfg = Config::default();
        let prof = add_sa_profile(
            &mut cfg,
            &p,
            "Work",
            &src,
            "https://drive.google.com/drive/folders/1AbCdEf?usp=sharing",
            Some(" "),
        )
        .unwrap();
        assert_eq!(
            prof.client_email.as_deref(),
            Some("sync@p.iam.gserviceaccount.com")
        );
        assert_eq!(prof.root.folder_id.as_deref(), Some("1AbCdEf"));
        assert_eq!(prof.shared_drive_id, None);
        let stored = sa_key_path(&p, &prof.id);
        // Deleting the original does not break anything.
        std::fs::remove_file(&src).unwrap();
        assert_eq!(std::fs::read_to_string(&stored).unwrap(), SA);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&stored).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        #[cfg(windows)]
        {
            let out = std::process::Command::new("icacls")
                .arg(&stored)
                .output()
                .unwrap();
            let acl = String::from_utf8_lossy(&out.stdout).to_string();
            let user = std::env::var("USERNAME").unwrap();
            assert!(acl.contains(&user), "{acl}");
            for broad in ["Everyone", "BUILTIN\\Users", "Authenticated Users", "(I)"] {
                assert!(!acl.contains(broad), "ACL still grants {broad}: {acl}");
            }
        }
        // Wrong JSON type: profile not created.
        let bad = downloads.join("client.json");
        std::fs::write(&bad, CLIENT_SECRET).unwrap();
        assert!(add_sa_profile(&mut cfg, &p, "X", &bad, "1AbCdEf", None).is_err());
        let bad = downloads.join("broken.json");
        std::fs::write(&bad, "{").unwrap();
        assert!(add_sa_profile(&mut cfg, &p, "X", &bad, "1AbCdEf", None).is_err());
        assert_eq!(cfg.accounts.len(), 1);
    }

    #[test]
    fn folder_refs() {
        assert_eq!(
            parse_drive_folder_ref("https://drive.google.com/drive/folders/1AbCdEf?usp=sharing")
                .unwrap(),
            "1AbCdEf"
        );
        assert_eq!(
            parse_drive_folder_ref("https://drive.google.com/drive/u/2/folders/1Zz_-9x").unwrap(),
            "1Zz_-9x"
        );
        assert_eq!(
            parse_drive_folder_ref("https://drive.google.com/open?id=1AbCdEf").unwrap(),
            "1AbCdEf"
        );
        assert_eq!(parse_drive_folder_ref(" 1AbCdEf ").unwrap(), "1AbCdEf");
        for bad in [
            "hello world",
            "https://example.com/folders/1AbCdEf",
            "abc",
            "https://drive.google.com/file/d/1AbCdEf/view",
            "",
        ] {
            let e = parse_drive_folder_ref(bad).unwrap_err();
            assert!(e.contains("folder ID") && e.contains("URL"), "{bad}: {e}");
        }
    }

    #[test]
    fn path_targets() {
        assert_eq!(
            parse_remote_path("/Obsidian/MyVault/").unwrap(),
            "Obsidian/MyVault"
        );
        assert_eq!(
            parse_remote_path("Obsidian\\Vault").unwrap(),
            "Obsidian/Vault"
        );
        assert_eq!(parse_remote_path("/").unwrap(), "");
        assert!(parse_remote_path("/a/../b").is_err());
        let t = parse_target(ProfileKind::DropboxOauth, "/Obsidian/MyVault", false).unwrap();
        assert_eq!(
            t,
            RemoteTarget {
                folder_id: None,
                path: "Obsidian/MyVault".into()
            }
        );
        assert!(parse_target(
            ProfileKind::DriveOauth,
            "https://drive.google.com/drive/folders/1AbCdEf",
            true,
        )
        .is_err());
        let t = parse_target(ProfileKind::DriveOauth, "/Obsidian/MyVault", false).unwrap();
        assert_eq!(t.path, "Obsidian/MyVault");
    }

    fn two_profiles(p: &AppPaths) -> (Config, String, String) {
        let mut cfg = Config::default();
        let a = add_oauth_profile(&mut cfg, p, ProfileKind::DropboxOauth, "A", None, None).unwrap();
        let b = add_oauth_profile(
            &mut cfg,
            p,
            ProfileKind::DriveOauth,
            "B",
            Some(OauthClient {
                client_id: "id".into(),
                client_secret: "s".into(),
            }),
            None,
        )
        .unwrap();
        (cfg, a.id, b.id)
    }

    fn vault(id: &str, account: &str, remote: &str) -> crate::config::Vault {
        crate::config::Vault {
            id: id.into(),
            name: id.into(),
            account_id: account.into(),
            remote_path: remote.into(),
            local_path: format!("/local/{id}"),
            interval_min: 5,
            closed_interval_min: crate::config::DEFAULT_CLOSED_INTERVAL_MIN,
            extra_excludes: vec![],
            added_at: None,
            group_id: None,
            defaults_version: 1,
        }
    }

    #[test]
    fn account_in_use_cannot_be_disconnected() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        let (mut cfg, a, b) = two_profiles(&p);
        assert_eq!(cfg.account(&a).unwrap().root.path, "Obsidian");
        cfg.vaults.push(vault("Lavoro", &a, "Obsidian/Lavoro"));
        cfg.vaults
            .push(vault("Personale", &a, "Obsidian/Personale"));
        let e = delete_profile(&mut cfg, &p, &a).unwrap_err();
        assert!(e.contains("Lavoro") && e.contains("Personale"), "{e}");
        // An unused account is removed with its credentials.
        assert!(client_path(&p, &b).exists());
        delete_profile(&mut cfg, &p, &b).unwrap();
        assert!(!client_path(&p, &b).exists());
        assert!(find(&cfg, &b).is_none());
    }

    #[test]
    fn root_changes() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        let (mut cfg, a, _) = two_profiles(&p);
        mark_validated(&mut cfg, &a, "t").unwrap();
        let docs = RemoteTarget {
            folder_id: None,
            path: "Documenti/Note".into(),
        };
        set_root(&mut cfg, &a, docs.clone()).unwrap();
        assert!(cfg.account(&a).unwrap().validated_at.is_none());
        cfg.vaults
            .push(vault("Ricette", &a, "Documenti/Note/Ricette"));
        let e = set_root(
            &mut cfg,
            &a,
            RemoteTarget {
                folder_id: None,
                path: "Obsidian".into(),
            },
        )
        .unwrap_err();
        assert!(e.contains("Ricette"));
        assert!(is_under("Obsidian", "Obsidian"));
        assert!(is_under("Obsidian", "Obsidian/A/B"));
        assert!(!is_under("Obsidian", "ObsidianX/A"));
        assert!(is_under("", "anything"));
    }

    #[test]
    fn mega_account() {
        let mut cfg = Config::default();
        assert!(add_mega_profile(&mut cfg, "M", "not-an-email").is_err());
        let m = add_mega_profile(&mut cfg, "M", " me@example.com ").unwrap();
        assert_eq!(
            (m.kind, m.identity.as_deref()),
            (ProfileKind::Mega, Some("me@example.com"))
        );
    }

    #[test]
    fn labels_and_ids() {
        let d = tempfile::tempdir().unwrap();
        let p = paths(d.path());
        let (mut cfg, a, b) = two_profiles(&p);
        assert_ne!(a, b);
        rename(&mut cfg, &a, "  Personal ").unwrap();
        assert_eq!(find(&cfg, &a).unwrap().label, "Personal");
        assert!(rename(&mut cfg, &a, " ").is_err());
        assert!(add_oauth_profile(
            &mut cfg,
            &p,
            ProfileKind::DriveServiceAccount,
            "x",
            None,
            None
        )
        .is_err());
    }
}
