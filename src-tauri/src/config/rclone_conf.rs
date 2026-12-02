//! Launcher-owned `rclone.conf` rendering as an INI merge (design D3).
//!
//! The launcher sets the managed keys of each profile section, keeps the `token` value that
//! rclone itself may have refreshed, drops sections of deleted profiles and writes atomically.
//! Callers must hold the engine lock while calling [`write`] so the write never races an
//! rclone token refresh.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use super::model::{Profile, ProfileKind};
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
    /// Absolute path of the copied Service Account key (Drive SA only).
    pub service_account_file: Option<String>,
    /// Optional own OAuth client.
    pub client: Option<(String, String)>,
    /// A freshly obtained secret that replaces the stored one: the OAuth `token` after a
    /// login, or the obscured MEGA `pass`.
    pub new_secret: Option<String>,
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
            if let Some(id) = p.root.folder_id.as_deref() {
                push(&mut keys, "root_folder_id", id);
            }
            if let Some(td) = p.shared_drive_id.as_deref().filter(|s| !s.is_empty()) {
                push(&mut keys, "team_drive", td);
            }
            push(&mut keys, "skip_gdocs", "true");
        }
        ProfileKind::DropboxOauth => {}
        ProfileKind::OnedrivePersonal => {
            if let Some(id) = p.drive_id.as_deref() {
                push(&mut keys, "drive_id", id);
            }
            push(&mut keys, "drive_type", "personal");
        }
        ProfileKind::Mega => {
            if let Some(user) = p.identity.as_deref() {
                push(&mut keys, "user", user);
            }
        }
    }
    if p.kind.is_oauth() {
        if let Some((id, secret)) = &input.client {
            push(&mut keys, "client_id", id);
            if !secret.is_empty() {
                push(&mut keys, "client_secret", secret);
            }
        }
    }
    keys
}

/// The section key holding the account's secret, kept across regenerations.
pub fn secret_key(kind: ProfileKind) -> Option<&'static str> {
    match kind {
        ProfileKind::Mega => Some("pass"),
        k if k.is_oauth() => Some("token"),
        _ => None,
    }
}

pub fn render(existing: &str, inputs: &[SectionInput<'_>]) -> String {
    let old = parse(existing);
    let mut out = String::from("# Managed by Obsidian Manager.\n");
    for input in inputs {
        let name = input.profile.section();
        let mut keys = managed_keys(input);
        if let Some(key) = secret_key(input.profile.kind) {
            let secret = input.new_secret.clone().or_else(|| {
                old.get(&name)
                    .and_then(|s| s.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
            });
            if let Some(t) = secret {
                keys.push((key.into(), t));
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

/// Read one key of a section.
pub fn get_key(path: &Path, section: &str, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    parse(&text)
        .get(section)?
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

/// Replace (or add) one key of an existing section, keeping everything else. Must be called
/// with the engine lock held.
pub fn set_key(path: &Path, section: &str, key: &str, value: &str) -> io::Result<()> {
    let text = std::fs::read_to_string(path)?;
    let mut out = String::new();
    let mut in_section = false;
    let mut done = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            if in_section && !done {
                out.push_str(&format!("{key} = {value}\n"));
                done = true;
            }
            in_section = l[1..l.len() - 1].trim() == section;
        } else if in_section && !done {
            if let Some((k, _)) = l.split_once('=') {
                if k.trim() == key {
                    out.push_str(&format!("{key} = {value}\n"));
                    done = true;
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    if in_section && !done {
        out.push_str(&format!("{key} = {value}\n"));
        done = true;
    }
    if !done {
        return Err(io::Error::new(io::ErrorKind::NotFound, "section not found"));
    }
    write_atomic(path, out.as_bytes())?;
    crate::accounts::profiles::restrict_permissions(path)?;
    Ok(())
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
    use crate::config::RemoteTarget;

    fn profile(id: &str, kind: ProfileKind) -> Profile {
        Profile {
            id: id.into(),
            label: id.into(),
            kind,
            client_email: None,
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            root: Default::default(),
            drive_id: None,
            app_client: false,
            validated_at: None,
        }
    }

    /// Deleted vault folders must stay recoverable (vault-deletion spec): no generated section
    /// may turn the provider's trash off.
    #[test]
    fn never_disables_the_trash() {
        for kind in [
            ProfileKind::DriveServiceAccount,
            ProfileKind::DriveOauth,
            ProfileKind::DropboxOauth,
            ProfileKind::OnedrivePersonal,
            ProfileKind::Mega,
        ] {
            let p = profile("x", kind);
            let out = render(
                "",
                &[SectionInput {
                    profile: &p,
                    service_account_file: None,
                    client: Some(("id".into(), "secret".into())),
                    new_secret: Some("s".into()),
                }],
            )
            .to_lowercase();
            assert!(!out.contains("hard_delete"), "{kind:?}: {out}");
            assert!(!out.contains("use_trash"), "{kind:?}: {out}");
        }
    }

    #[test]
    fn refreshed_token_survives_regeneration() {
        let a = profile("a", ProfileKind::DropboxOauth);
        let first = render(
            "",
            &[SectionInput {
                profile: &a,
                service_account_file: None,
                client: None,
                new_secret: Some(r#"{"access_token":"OLD"}"#.into()),
            }],
        );
        // rclone refreshes the token in place.
        let refreshed = first.replace("OLD", "NEW");
        let second = render(
            &refreshed,
            &[SectionInput {
                profile: &a,
                service_account_file: None,
                client: None,
                new_secret: None,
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
            root: RemoteTarget {
                folder_id: Some("1AbCdEf".into()),
                path: String::new(),
            },
            ..profile("sa", ProfileKind::DriveServiceAccount)
        };
        let out = render(
            existing,
            &[SectionInput {
                profile: &sa,
                service_account_file: Some("/cfg/credentials/sa.json".into()),
                client: None,
                new_secret: None,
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
                service_account_file: None,
                client: Some(("cid".into(), "csecret".into())),
                new_secret: Some("{}".into()),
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
            root: RemoteTarget {
                folder_id: Some("1AbCdEf".into()),
                path: String::new(),
            },
            ..profile("sa", ProfileKind::DriveServiceAccount)
        };
        let dbx = profile("dbx", ProfileKind::DropboxOauth);
        let od = Profile {
            drive_id: Some("b!abc".into()),
            ..profile("od", ProfileKind::OnedrivePersonal)
        };
        let mega = Profile {
            identity: Some("me@example.com".into()),
            ..profile("mg", ProfileKind::Mega)
        };
        let gd = profile("gd", ProfileKind::DriveOauth);
        let path = d.path().join("rclone.conf");
        write(
            &path,
            &[
                SectionInput {
                    profile: &sa,
                    service_account_file: Some("/cfg/credentials/sa.json".into()),
                    client: None,
                    new_secret: None,
                },
                SectionInput {
                    profile: &dbx,
                    service_account_file: None,
                    client: None,
                    new_secret: Some(r#"{"access_token":"x","token_type":"bearer","expiry":"2030-01-01T00:00:00Z"}"#.into()),
                },
                SectionInput {
                    profile: &od,
                    service_account_file: None,
                    client: Some(("public-client-id".into(), String::new())),
                    new_secret: Some(r#"{"access_token":"y","token_type":"bearer","expiry":"2030-01-01T00:00:00Z"}"#.into()),
                },
                SectionInput {
                    profile: &mega,
                    service_account_file: None,
                    client: None,
                    new_secret: Some("OBSCURED".into()),
                },
                SectionInput {
                    profile: &gd,
                    service_account_file: None,
                    client: Some(("gid".into(), "gsecret".into())),
                    new_secret: None,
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
        assert_eq!(v["p_od"]["type"], "onedrive");
        assert_eq!(v["p_od"]["drive_id"], "b!abc");
        assert_eq!(v["p_od"]["drive_type"], "personal");
        assert_eq!(v["p_od"]["client_id"], "public-client-id");
        assert!(v["p_od"].get("client_secret").is_none());
        assert_eq!(v["p_mg"]["type"], "mega");
        assert_eq!(v["p_mg"]["user"], "me@example.com");
        assert_eq!(v["p_mg"]["pass"], "OBSCURED");
        assert_eq!(v["p_gd"]["type"], "drive");
        assert_eq!(v["p_gd"]["scope"], "drive.file");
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

    #[test]
    fn set_key_replaces_or_adds_in_one_section() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("rclone.conf");
        std::fs::write(
            &p,
            "# hdr\n[p_a]\ntype = dropbox\ntoken = OLD\n\n[p_b]\ntype = onedrive\ntoken = KEEP\n",
        )
        .unwrap();
        set_key(&p, "p_a", "token", "NEW").unwrap();
        set_key(&p, "p_b", "drive_id", "D1").unwrap();
        assert_eq!(get_key(&p, "p_a", "token").as_deref(), Some("NEW"));
        assert_eq!(get_key(&p, "p_b", "token").as_deref(), Some("KEEP"));
        assert_eq!(get_key(&p, "p_b", "drive_id").as_deref(), Some("D1"));
        assert_eq!(get_key(&p, "p_a", "drive_id"), None);
        assert!(set_key(&p, "p_zz", "token", "x").is_err());
        assert!(std::fs::read_to_string(&p).unwrap().starts_with("# hdr\n"));
    }

    #[test]
    fn onedrive_and_mega_sections() {
        let od = Profile {
            drive_id: Some("abc123".into()),
            ..profile("od", ProfileKind::OnedrivePersonal)
        };
        let mega = Profile {
            identity: Some("me@example.com".into()),
            ..profile("mg", ProfileKind::Mega)
        };
        let first = render(
            "",
            &[
                SectionInput {
                    profile: &od,
                    service_account_file: None,
                    client: Some(("public-id".into(), String::new())),
                    new_secret: Some("{\"access_token\":\"t\"}".into()),
                },
                SectionInput {
                    profile: &mega,
                    service_account_file: None,
                    client: None,
                    new_secret: Some("OBSCURED".into()),
                },
            ],
        );
        let again = render(
            &first,
            &[
                SectionInput {
                    profile: &od,
                    service_account_file: None,
                    client: Some(("public-id".into(), String::new())),
                    new_secret: None,
                },
                SectionInput {
                    profile: &mega,
                    service_account_file: None,
                    client: None,
                    new_secret: None,
                },
            ],
        );
        let parsed = parse(&again);
        let get = |sec: &str, k: &str| {
            parsed[sec]
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("p_od", "type").as_deref(), Some("onedrive"));
        assert_eq!(get("p_od", "drive_id").as_deref(), Some("abc123"));
        assert_eq!(get("p_od", "drive_type").as_deref(), Some("personal"));
        assert_eq!(get("p_od", "client_id").as_deref(), Some("public-id"));
        assert_eq!(
            get("p_od", "client_secret"),
            None,
            "public client: no secret"
        );
        assert!(get("p_od", "token").unwrap().contains("access_token"));
        assert_eq!(get("p_mg", "type").as_deref(), Some("mega"));
        assert_eq!(get("p_mg", "user").as_deref(), Some("me@example.com"));
        assert_eq!(get("p_mg", "pass").as_deref(), Some("OBSCURED"));
        assert_eq!(get("p_mg", "token"), None);
    }
}
