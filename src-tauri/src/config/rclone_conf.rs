//! Launcher-owned `rclone.conf` rendering as an INI merge (design D3).
//!
//! The launcher sets the managed keys of each profile section, keeps the `token` value that
//! rclone itself may have refreshed, drops sections of deleted profiles and writes atomically.
//! Callers must hold the engine lock while calling [`write`] so the write never races an
//! rclone token refresh.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use super::model::{Profile, ProfileKind, RemoteTarget};
use super::store::write_atomic;

/// One parsed section: ordered key/value pairs.
pub type Section = Vec<(String, String)>;

pub fn parse(text: &str) -> BTreeMap<String, Section> {
    let mut out: BTreeMap<String, Section> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') {
            let name = l[1..l.len() - 1].trim().to_string();
            out.entry(name.clone()).or_default();
            current = Some(name);
            continue;
        }
        if let (Some(sec), Some((k, v))) = (&current, l.split_once('=')) {
            out.get_mut(sec)
                .expect("section exists")
                .push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

/// Inputs for one profile section.
pub struct SectionInput<'a> {
    pub profile: &'a Profile,
    /// Remote folder (`root_folder_id` for Drive).
    pub target: Option<&'a RemoteTarget>,
    /// Absolute path of the copied Service Account key (Drive SA only).
    pub service_account_file: Option<String>,
    /// Optional own OAuth client.
    pub client: Option<(String, String)>,
    /// A freshly obtained token that replaces the stored one (after login).
    pub new_token: Option<String>,
}

pub fn managed_keys(input: &SectionInput<'_>) -> Section {
    let p = input.profile;
    let mut keys: Section = vec![("type".into(), p.kind.rclone_backend().into())];
    let push = |keys: &mut Section, k: &str, v: &str| keys.push((k.into(), v.into()));
    match p.kind {
        ProfileKind::DriveServiceAccount | ProfileKind::DriveOauth => {
            push(&mut keys, "scope", p.kind.drive_scope().unwrap_or("drive"));
            if let Some(f) = &input.service_account_file {
                push(&mut keys, "service_account_file", f);
            }
            if let Some(id) = input.target.and_then(|t| t.folder_id.as_deref()) {
                push(&mut keys, "root_folder_id", id);
            }
            if let Some(td) = p.shared_drive_id.as_deref().filter(|s| !s.is_empty()) {
                push(&mut keys, "team_drive", td);
            }
            push(&mut keys, "skip_gdocs", "true");
        }
        ProfileKind::DropboxOauth => {}
    }
    if p.kind.is_oauth() {
        if let Some((id, secret)) = &input.client {
            push(&mut keys, "client_id", id);
            push(&mut keys, "client_secret", secret);
        }
    }
    keys
}

pub fn render(existing: &str, inputs: &[SectionInput<'_>]) -> String {
    let old = parse(existing);
    let mut out = String::from("# Managed by Obsidian GDrive Launcher.\n");
    for input in inputs {
        let name = input.profile.section();
        let mut keys = managed_keys(input);
        let token = input.new_token.clone().or_else(|| {
            old.get(&name)
                .and_then(|s| s.iter().find(|(k, _)| k == "token").map(|(_, v)| v.clone()))
        });
        if input.profile.kind.is_oauth() {
            if let Some(t) = token {
                keys.push(("token".into(), t));
            }
        }
        out.push('\n');
        out.push_str(&format!("[{name}]\n"));
        for (k, v) in keys {
            out.push_str(&format!("{k} = {v}\n"));
        }
    }
    out
}

/// Merge-render and atomically write `rclone.conf`. Must be called with the engine lock held.
pub fn write(path: &Path, inputs: &[SectionInput<'_>]) -> io::Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let text = render(&existing, inputs);
    write_atomic(path, text.as_bytes())?;
    crate::accounts::profiles::restrict_permissions(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, kind: ProfileKind) -> Profile {
        Profile {
            id: id.into(),
            label: id.into(),
            kind,
            client_email: None,
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            target: None,
            validated_at: None,
        }
    }

    #[test]
    fn refreshed_token_survives_regeneration() {
        let a = profile("a", ProfileKind::DropboxOauth);
        let first = render(
            "",
            &[SectionInput {
                profile: &a,
                target: None,
                service_account_file: None,
                client: None,
                new_token: Some(r#"{"access_token":"OLD"}"#.into()),
            }],
        );
        // rclone refreshes the token in place.
        let refreshed = first.replace("OLD", "NEW");
        let second = render(
            &refreshed,
            &[SectionInput {
                profile: &a,
                target: None,
                service_account_file: None,
                client: None,
                new_token: None,
            }],
        );
        assert!(
            second.contains(r#"token = {"access_token":"NEW"}"#),
            "{second}"
        );
        assert!(!second.contains("OLD"));
    }

    #[test]
    fn deleted_profiles_are_dropped_and_keys_managed() {
        let existing = "[p_gone]\ntype = drive\n\n[p_sa]\ntype = drive\nstale = 1\n";
        let sa = Profile {
            shared_drive_id: Some("0ASD".into()),
            ..profile("sa", ProfileKind::DriveServiceAccount)
        };
        let t = RemoteTarget {
            folder_id: Some("1AbCdEf".into()),
            path: String::new(),
        };
        let out = render(
            existing,
            &[SectionInput {
                profile: &sa,
                target: Some(&t),
                service_account_file: Some("/cfg/credentials/sa.json".into()),
                client: None,
                new_token: None,
            }],
        );
        let parsed = parse(&out);
        assert!(!parsed.contains_key("p_gone"));
        let s = &parsed["p_sa"];
        let get = |k: &str| s.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str());
        assert_eq!(get("type"), Some("drive"));
        assert_eq!(get("scope"), Some("drive"));
        assert_eq!(
            get("service_account_file"),
            Some("/cfg/credentials/sa.json")
        );
        assert_eq!(get("root_folder_id"), Some("1AbCdEf"));
        assert_eq!(get("team_drive"), Some("0ASD"));
        assert_eq!(get("skip_gdocs"), Some("true"));
        assert_eq!(get("stale"), None);
        assert_eq!(get("token"), None);
    }

    #[test]
    fn oauth_custom_client() {
        let d = profile("d", ProfileKind::DriveOauth);
        let out = render(
            "",
            &[SectionInput {
                profile: &d,
                target: None,
                service_account_file: None,
                client: Some(("cid".into(), "csecret".into())),
                new_token: Some("{}".into()),
            }],
        );
        assert!(
            out.contains("scope = drive.file\n"),
            "user login uses drive.file: {out}"
        );
        assert!(out.contains("client_id = cid\n"));
        assert!(out.contains("client_secret = csecret\n"));
        assert!(out.contains("token = {}\n"));
    }

    #[test]
    fn rclone_parses_rendered_conf() {
        let Some(bin) = crate::rclone::runner::test_binary() else {
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let sa = Profile {
            shared_drive_id: Some("0ASD".into()),
            ..profile("sa", ProfileKind::DriveServiceAccount)
        };
        let dbx = profile("dbx", ProfileKind::DropboxOauth);
        let t = RemoteTarget {
            folder_id: Some("1AbCdEf".into()),
            path: String::new(),
        };
        let path = d.path().join("rclone.conf");
        write(
            &path,
            &[
                SectionInput {
                    profile: &sa,
                    target: Some(&t),
                    service_account_file: Some("/cfg/credentials/sa.json".into()),
                    client: None,
                    new_token: None,
                },
                SectionInput {
                    profile: &dbx,
                    target: None,
                    service_account_file: None,
                    client: None,
                    new_token: Some(r#"{"access_token":"x","token_type":"bearer","expiry":"2030-01-01T00:00:00Z"}"#.into()),
                },
            ],
        )
        .unwrap();
        let out = std::process::Command::new(bin)
            .arg("--config")
            .arg(&path)
            .args(["config", "dump"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["p_sa"]["type"], "drive");
        assert_eq!(v["p_sa"]["root_folder_id"], "1AbCdEf");
        assert_eq!(v["p_sa"]["team_drive"], "0ASD");
        assert_eq!(v["p_dbx"]["type"], "dropbox");
        assert!(v["p_dbx"]["token"]
            .as_str()
            .unwrap()
            .contains("access_token"));
        let show = std::process::Command::new(crate::rclone::runner::test_binary().unwrap())
            .arg("--config")
            .arg(&path)
            .args(["config", "show"])
            .output()
            .unwrap();
        assert!(show.status.success());
        assert!(String::from_utf8_lossy(&show.stdout).contains("[p_sa]"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
