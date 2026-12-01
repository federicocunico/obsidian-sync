//! "New version available" check (updater-ci spec). The launcher never installs anything by
//! itself: it asks GitHub for the latest release and, when it is newer, shows a banner with a
//! link to the installer for this OS and CPU. The user downloads and runs it.

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/federicocunico/obsidian-sync/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/federicocunico/obsidian-sync/releases/latest";
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// While resident, check again once a day.
pub const RECHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    /// Release page (notes and all files).
    pub page_url: String,
    /// Direct link to the installer for this platform, when the release has one.
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// `v1.2.3` / `1.2.3-rc.1` → (1, 2, 3, is_prerelease). None when not a version.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64, bool)> {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, _)) => (c, true),
        None => (v, false),
    };
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    let (a, b, c) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c, pre))
}

/// Is `latest` newer than `current`? A release beats a pre-release of the same version.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some((a, b, c, lp)), Some((x, y, z, cp))) => {
            (a, b, c) > (x, y, z) || ((a, b, c) == (x, y, z) && cp && !lp)
        }
        _ => false,
    }
}

/// Installer asset for an OS/arch pair, using the names tauri-action produces.
pub fn pick_asset<'a>(
    names: impl IntoIterator<Item = &'a str>,
    os: &str,
    arch: &str,
) -> Option<&'a str> {
    let names: Vec<&str> = names.into_iter().collect();
    let find = |pred: &dyn Fn(&str) -> bool| names.iter().copied().find(|n| pred(n));
    match (os, arch) {
        ("windows", _) => {
            find(&|n| n.ends_with("-setup.exe")).or_else(|| find(&|n| n.ends_with(".msi")))
        }
        ("macos", "aarch64") => find(&|n| n.ends_with("_aarch64.dmg")),
        ("macos", _) => find(&|n| n.ends_with("_x64.dmg")),
        _ => None,
    }
}

/// Parse a GitHub "latest release" response and decide. Pure for tests.
pub fn evaluate(
    json: &str,
    current: &str,
    os: &str,
    arch: &str,
) -> Result<Option<UpdateInfo>, String> {
    let r: Release =
        serde_json::from_str(json).map_err(|e| format!("unexpected release JSON: {e}"))?;
    if r.draft || r.prerelease || !is_newer(&r.tag_name, current) {
        return Ok(None);
    }
    let asset = pick_asset(r.assets.iter().map(|a| a.name.as_str()), os, arch)
        .and_then(|n| r.assets.iter().find(|a| a.name == n));
    Ok(Some(UpdateInfo {
        version: r.tag_name.trim_start_matches('v').to_string(),
        page_url: r.html_url,
        download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_name: asset.map(|a| a.name.clone()),
    }))
}

/// Ask GitHub for the latest release. Errors are returned as text for the log only.
pub async fn check(current: &str) -> Result<Option<UpdateInfo>, String> {
    let client = reqwest::Client::builder()
        .timeout(CHECK_TIMEOUT)
        .user_agent("obsidian-manager")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None); // no release published yet
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub answered {}", resp.status()));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    evaluate(&body, current, os, std::env::consts::ARCH)
}

/// Only GitHub release links for this repository may be opened from the banner.
pub fn is_allowed_url(url: &str) -> bool {
    url.starts_with("https://github.com/federicocunico/obsidian-sync/releases/")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
      "tag_name": "v0.2.0", "html_url": "https://github.com/federicocunico/obsidian-sync/releases/tag/v0.2.0",
      "draft": false, "prerelease": false,
      "assets": [
        {"name": "Obsidian.Manager_0.2.0_aarch64.dmg", "browser_download_url": "https://github.com/federicocunico/obsidian-sync/releases/download/v0.2.0/Obsidian.Manager_0.2.0_aarch64.dmg"},
        {"name": "Obsidian.Manager_0.2.0_x64.dmg", "browser_download_url": "https://github.com/federicocunico/obsidian-sync/releases/download/v0.2.0/Obsidian.Manager_0.2.0_x64.dmg"},
        {"name": "Obsidian.Manager_0.2.0_x64-setup.exe", "browser_download_url": "https://github.com/federicocunico/obsidian-sync/releases/download/v0.2.0/Obsidian.Manager_0.2.0_x64-setup.exe"},
        {"name": "Obsidian.Manager_0.2.0_x64_en-US.msi", "browser_download_url": "https://github.com/federicocunico/obsidian-sync/releases/download/v0.2.0/Obsidian.Manager_0.2.0_x64_en-US.msi"}
      ]}"#;

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.0", "0.1.0-rc.1"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("0.2.0-rc.1", "0.2.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3, false)));
        assert_eq!(parse_version("1.2"), None);
    }

    #[test]
    fn picks_installer_per_platform() {
        let r = |os, arch| {
            evaluate(RELEASE, "0.1.0", os, arch)
                .unwrap()
                .unwrap()
                .asset_name
                .unwrap()
        };
        assert_eq!(
            r("windows", "x86_64"),
            "Obsidian.Manager_0.2.0_x64-setup.exe"
        );
        assert_eq!(r("macos", "aarch64"), "Obsidian.Manager_0.2.0_aarch64.dmg");
        assert_eq!(r("macos", "x86_64"), "Obsidian.Manager_0.2.0_x64.dmg");
        // Releases have no Intel Mac installer: the banner then links to the release page.
        let no_intel = RELEASE.replace(
            r#"{"name": "Obsidian.Manager_0.2.0_x64.dmg", "browser_download_url": "https://github.com/federicocunico/obsidian-sync/releases/download/v0.2.0/Obsidian.Manager_0.2.0_x64.dmg"},"#,
            "",
        );
        assert!(!no_intel.contains("x64.dmg"));
        let intel = evaluate(&no_intel, "0.1.0", "macos", "x86_64")
            .unwrap()
            .unwrap();
        assert_eq!(intel.download_url, None);
        assert!(is_allowed_url(&intel.page_url));
        let linux = evaluate(RELEASE, "0.1.0", "linux", "x86_64")
            .unwrap()
            .unwrap();
        assert_eq!(linux.download_url, None);
        assert!(is_allowed_url(&linux.page_url));
    }

    #[test]
    fn same_or_older_or_prerelease_is_no_update() {
        assert_eq!(
            evaluate(RELEASE, "0.2.0", "macos", "aarch64").unwrap(),
            None
        );
        assert_eq!(
            evaluate(RELEASE, "0.3.0", "macos", "aarch64").unwrap(),
            None
        );
        let pre = RELEASE.replace(r#""prerelease": false"#, r#""prerelease": true"#);
        assert_eq!(evaluate(&pre, "0.1.0", "macos", "aarch64").unwrap(), None);
        assert!(evaluate("{", "0.1.0", "macos", "aarch64").is_err());
    }

    #[test]
    fn only_project_release_links_are_opened() {
        assert!(is_allowed_url(
            "https://github.com/federicocunico/obsidian-sync/releases/download/v1/x.dmg"
        ));
        assert!(!is_allowed_url("https://evil.example/releases/x.dmg"));
        assert!(!is_allowed_url("https://github.com/other/repo/releases/x"));
    }
}
