//! In-app updates (updater-ci spec; design of the `app-auto-update` change, modelled on
//! photo-cat). The app asks GitHub for the latest release; when it is newer, it downloads the
//! installer for this computer into `<data_dir>/updates`, verifies its SHA-256 against the one
//! published with the release, and installs it only when the user clicks "Restart to update".
//!
//! No user data leaves the computer: the only requests go to the GitHub releases API and to
//! this repository's release downloads. URLs come from GitHub's answer, never from the UI.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const REPO: &str = "federicocunico/obsidian-sync";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/federicocunico/obsidian-sync/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/federicocunico/obsidian-sync/releases/latest";
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// While resident, check again once a day.
pub const RECHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Folder of downloaded installers, under the app's data folder.
pub const DIR: &str = "updates";
/// Release assets are named `Obsidian.Manager_<version>_<platform>` (GitHub turns the space
/// of "Obsidian Manager" into a dot).
const ASSET_PREFIX: &str = "Obsidian.Manager_";
/// Progress events at most this often.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Waits between download attempts after a network error (3 retries).
pub const BACKOFF: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];

// ---- Types shared with the UI ------------------------------------------------------------

/// How this copy of the app was installed, which decides the installer to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    /// Windows, per-user NSIS setup (`uninstall.exe` next to the app).
    Nsis,
    /// Windows, per-machine MSI.
    Msi,
    /// macOS Apple Silicon disk image.
    Dmg,
}

impl InstallKind {
    /// Pure for tests: `exe_dir` is the folder of the running executable.
    pub fn detect_for(os: &str, arch: &str, exe_dir: Option<&Path>) -> Option<Self> {
        match (os, arch) {
            ("windows", "x86_64") => Some(
                if exe_dir.is_some_and(|d| d.join("uninstall.exe").is_file()) {
                    InstallKind::Nsis
                } else {
                    InstallKind::Msi
                },
            ),
            // No Intel Mac builds (AGENTS.md): an Intel Mac only gets the release page.
            ("macos", "aarch64") => Some(InstallKind::Dmg),
            _ => None,
        }
    }

    pub fn detect() -> Option<Self> {
        let exe = std::env::current_exe().ok();
        Self::detect_for(
            std::env::consts::OS,
            std::env::consts::ARCH,
            exe.as_deref().and_then(Path::parent),
        )
    }

    /// Suffix of this kind's asset, as tauri-action names them.
    fn asset_suffix(self) -> &'static str {
        match self {
            InstallKind::Nsis => "_x64-setup.exe",
            InstallKind::Msi => "_x64_en-US.msi",
            InstallKind::Dmg => "_aarch64.dmg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallerAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256 published with the release.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    /// Version of the release, without "v".
    pub version: String,
    /// Installed version.
    pub current: String,
    /// Release page (release notes).
    pub page_url: String,
    /// Installer for this computer, with its checksum. `None`: only the release page.
    pub installer: Option<InstallerAsset>,
    pub install_kind: Option<InstallKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum UpdatePhase {
    Available,
    Downloading {
        done: u64,
        total: u64,
    },
    /// Downloaded and verified: "Restart to update".
    Ready,
    Failed {
        message: String,
        cancelled: bool,
    },
    /// Quitting to run the installer.
    Installing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateStatus {
    pub info: UpdateInfo,
    pub phase: UpdatePhase,
    pub auto_download: bool,
    /// Debug builds check but never download or install.
    pub release_build: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum UpdateCheckResult {
    UpToDate { current: String },
    Available { status: UpdateStatus },
    Failed { message: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgress {
    pub version: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateVersion {
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateFailed {
    pub version: String,
    pub message: String,
    /// Stopped by the user: the partial file stays for the next attempt.
    pub cancelled: bool,
}

pub const RELEASE_BUILD: bool = !cfg!(debug_assertions);

// ---- Shared state --------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Tracked {
    info: UpdateInfo,
    phase: UpdatePhase,
}

/// The last check's result and the download in progress (kept in `AppCore`).
#[derive(Default)]
pub struct Updates {
    tracked: Mutex<Option<Tracked>>,
    downloading: AtomicBool,
    cancel: Arc<AtomicBool>,
    /// Version already announced by a system notification (one per version).
    notified: Mutex<Option<String>>,
}

impl Updates {
    pub fn status(&self, auto_download: bool) -> Option<UpdateStatus> {
        self.tracked.lock().unwrap().as_ref().map(|t| UpdateStatus {
            info: t.info.clone(),
            phase: t.phase.clone(),
            auto_download,
            release_build: RELEASE_BUILD,
        })
    }

    /// Record a check's result. The same version keeps its download state; a new one starts
    /// as available; `None` (up to date) forgets it.
    pub fn found(&self, info: Option<UpdateInfo>) {
        let mut t = self.tracked.lock().unwrap();
        *t = match (t.take(), info) {
            (_, None) => None,
            (Some(old), Some(info))
                if old.info.version == info.version
                    && !matches!(old.phase, UpdatePhase::Failed { .. }) =>
            {
                Some(Tracked {
                    info,
                    phase: old.phase,
                })
            }
            (_, Some(info)) => Some(Tracked {
                info,
                phase: UpdatePhase::Available,
            }),
        };
    }

    pub fn info(&self, version: &str) -> Option<UpdateInfo> {
        self.tracked
            .lock()
            .unwrap()
            .as_ref()
            .filter(|t| t.info.version == version)
            .map(|t| t.info.clone())
    }

    pub fn phase(&self) -> Option<UpdatePhase> {
        self.tracked
            .lock()
            .unwrap()
            .as_ref()
            .map(|t| t.phase.clone())
    }

    /// Change the phase of `version` (ignored when another version is tracked meanwhile).
    pub fn set_phase(&self, version: &str, phase: UpdatePhase) {
        if let Some(t) = self.tracked.lock().unwrap().as_mut() {
            if t.info.version == version {
                t.phase = phase;
            }
        }
    }

    /// Claim the single download slot; `false` when a download is already running.
    pub fn begin_download(&self) -> bool {
        if self.downloading.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.cancel.store(false, Ordering::SeqCst);
        true
    }

    pub fn end_download(&self) {
        self.downloading.store(false, Ordering::SeqCst);
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// `true` the first time it is called for `version`.
    pub fn should_notify(&self, version: &str) -> bool {
        let mut n = self.notified.lock().unwrap();
        if n.as_deref() == Some(version) {
            return false;
        }
        *n = Some(version.to_string());
        true
    }
}

/// What the check loop does with a newer release (pure for tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextStep {
    /// The verified installer is already in `updates/`.
    MarkReady,
    /// Start the download now.
    Download,
    /// Only show the banner (and the "available" notification).
    Announce,
}

pub fn next_step(
    auto_download: bool,
    has_installer: bool,
    already_downloaded: bool,
    release_build: bool,
) -> NextStep {
    match (has_installer, release_build) {
        (true, true) if already_downloaded => NextStep::MarkReady,
        (true, true) if auto_download => NextStep::Download,
        _ => NextStep::Announce,
    }
}

// ---- GitHub answer ----------------------------------------------------------------------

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
    #[serde(default)]
    size: u64,
    /// `sha256:<hex>` in recent API answers.
    #[serde(default)]
    digest: Option<String>,
}

// ---- Pure helpers (tested) ----------------------------------------------------------------

/// `v1.2.3` / `1.2.3-1` → (1, 2, 3, is_prerelease). None when not a version.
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

/// First word of a `.sha256` file (`<hex>  <name>`) or an API digest (`sha256:<hex>`), when it
/// is a hex SHA-256; lowercase.
pub fn parse_sha256(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    let word = word.strip_prefix("sha256:").unwrap_or(word);
    (word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit())).then(|| word.to_lowercase())
}

fn safe(url: &str) -> bool {
    !url.contains("..") && !url.contains('@')
}

/// Only this repository's release pages may be opened from the banner.
pub fn is_allowed_url(url: &str) -> bool {
    url.starts_with(&format!("https://github.com/{REPO}/releases/")) && safe(url)
}

/// Only this repository's release files may be downloaded.
pub fn allowed_download_url(url: &str) -> bool {
    url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) && safe(url)
}

/// Hosts a release download may be redirected to.
pub fn allowed_redirect_host(host: &str) -> bool {
    matches!(
        host,
        "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

/// Parse a GitHub "latest release" answer and decide, without network. Returns the update
/// (its installer's `sha256` from the API digest, possibly empty) and the URL of the
/// installer's `.sha256` file when the release has one.
pub fn evaluate(
    json: &str,
    current: &str,
    kind: Option<InstallKind>,
) -> Result<Option<(UpdateInfo, Option<String>)>, String> {
    let r: Release =
        serde_json::from_str(json).map_err(|e| format!("unexpected release JSON: {e}"))?;
    if r.draft || r.prerelease || !is_newer(&r.tag_name, current) {
        return Ok(None);
    }
    if !is_allowed_url(&r.html_url) {
        return Err("unexpected release page".into());
    }
    let mut sha_url = None;
    let installer = kind.and_then(|k| {
        let a = r
            .assets
            .iter()
            .find(|a| a.name.starts_with(ASSET_PREFIX) && a.name.ends_with(k.asset_suffix()))
            .filter(|a| allowed_download_url(&a.browser_download_url) && a.size > 0)?;
        sha_url = r
            .assets
            .iter()
            .find(|s| s.name == format!("{}.sha256", a.name))
            .map(|s| s.browser_download_url.clone())
            .filter(|u| allowed_download_url(u));
        Some(InstallerAsset {
            name: a.name.clone(),
            url: a.browser_download_url.clone(),
            size: a.size,
            sha256: a
                .digest
                .as_deref()
                .and_then(parse_sha256)
                .unwrap_or_default(),
        })
    });
    Ok(Some((
        UpdateInfo {
            version: r.tag_name.trim_start_matches('v').to_string(),
            current: current.to_string(),
            page_url: r.html_url,
            installer,
            install_kind: kind,
        },
        sha_url,
    )))
}

/// Version of a file in the updates folder (installer or partial download).
pub fn version_of_file(name: &str) -> Option<String> {
    let name = name.strip_suffix(".part").unwrap_or(name);
    let v = name.strip_prefix(ASSET_PREFIX)?.split('_').next()?;
    parse_version(v).map(|_| v.to_string())
}

/// Delete installers and partial downloads of the installed or older versions. Unknown files
/// are left alone. Returns how many were deleted.
pub fn cleanup(dir: &Path, current: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(v) = version_of_file(&name) {
            if !is_newer(&v, current) && std::fs::remove_file(e.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Is the installer already downloaded and intact?
pub fn is_downloaded(dir: &Path, inst: &InstallerAsset) -> bool {
    let file = dir.join(&inst.name);
    file.is_file() && sha256_file(&file).is_ok_and(|h| h == inst.sha256)
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

// ---- Network: check ------------------------------------------------------------------------

/// Client for GitHub: HTTPS only, redirects only to GitHub's download hosts.
pub fn client(timeout: Option<Duration>) -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        let ok = attempt.url().scheme() == "https"
            && attempt.url().host_str().is_some_and(allowed_redirect_host);
        if attempt.previous().len() > 5 {
            attempt.error("too many redirects")
        } else if ok {
            attempt.follow()
        } else {
            attempt.error("redirect outside GitHub refused")
        }
    });
    let mut b = reqwest::Client::builder()
        .connect_timeout(CHECK_TIMEOUT)
        .read_timeout(Duration::from_secs(30))
        .user_agent(concat!("obsidian-manager/", env!("CARGO_PKG_VERSION")))
        .redirect(policy);
    if let Some(t) = timeout {
        b = b.timeout(t);
    }
    b.build().map_err(|e| e.to_string())
}

/// Ask GitHub for the latest release. `Ok(None)`: up to date (or nothing published). Errors
/// are user-facing sentences.
pub async fn check(current: &str, kind: Option<InstallKind>) -> Result<Option<UpdateInfo>, String> {
    let client = client(Some(CHECK_TIMEOUT))?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub could not be reached ({e})"))?;
    let body = match resp.status().as_u16() {
        200 => resp
            .text()
            .await
            .map_err(|e| format!("GitHub could not be reached ({e})"))?,
        403 | 429 => return Err("Too many checks in a short time, try again later".into()),
        404 => return Ok(None), // no release published yet
        s => return Err(format!("GitHub answered {s}")),
    };
    let Some((mut info, sha_url)) = evaluate(&body, current, kind)? else {
        return Ok(None);
    };
    // The `.sha256` file first, the API digest as fallback; without either, no download.
    if let (Some(inst), Some(url)) = (info.installer.as_mut(), sha_url) {
        let from_file = async {
            let r = client
                .get(&url)
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?;
            parse_sha256(&r.text().await.ok()?)
        };
        if let Some(sha) = from_file.await {
            inst.sha256 = sha;
        }
    }
    if info.installer.as_ref().is_some_and(|i| i.sha256.is_empty()) {
        log::warn!("release {} has no checksum: no download", info.version);
        info.installer = None;
    }
    Ok(Some(info))
}

// ---- Network: download ---------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// Stopped by the user; the `.part` file stays.
    Cancelled,
    /// The file does not match the published checksum; it was deleted.
    Mismatch,
    Failed(String),
}

impl DownloadError {
    pub fn message(&self) -> String {
        match self {
            DownloadError::Cancelled => "Download paused".into(),
            DownloadError::Mismatch => {
                "The downloaded file does not match the published checksum and was deleted".into()
            }
            DownloadError::Failed(e) => format!("Download failed: {e}"),
        }
    }
}

enum Attempt {
    Done,
    /// Temporary (network): try again, resuming from where it stopped.
    Retry(String),
}

async fn try_once(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    size: u64,
    cancel: &AtomicBool,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<Attempt, DownloadError> {
    let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have > size {
        let _ = std::fs::remove_file(part);
        return Ok(Attempt::Retry(
            "partial file larger than the installer".into(),
        ));
    }
    if have == size {
        return Ok(Attempt::Done);
    }
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut resp = match req.send().await {
        Ok(r) => r,
        Err(e) if e.is_redirect() => return Err(DownloadError::Failed(e.to_string())),
        Err(e) => return Ok(Attempt::Retry(e.to_string())),
    };
    let append = match resp.status().as_u16() {
        206 => have > 0,
        200 => false, // the server ignored the range: start again
        s if s == 429 || (500..600).contains(&s) => return Ok(Attempt::Retry(format!("HTTP {s}"))),
        s => return Err(DownloadError::Failed(format!("HTTP {s}"))),
    };
    let mut file = if append {
        std::fs::OpenOptions::new().append(true).open(part)
    } else {
        std::fs::File::create(part)
    }
    .map_err(|e| DownloadError::Failed(e.to_string()))?;
    let mut written = if append { have } else { 0 };
    progress(written);
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = file.flush();
            return Err(DownloadError::Cancelled);
        }
        let chunk = match resp.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                let _ = file.flush();
                return Ok(Attempt::Retry(format!("connection dropped: {e}")));
            }
        };
        if written + chunk.len() as u64 > size {
            drop(file);
            let _ = std::fs::remove_file(part);
            return Ok(Attempt::Retry("answer larger than the installer".into()));
        }
        file.write_all(&chunk)
            .map_err(|e| DownloadError::Failed(e.to_string()))?;
        written += chunk.len() as u64;
        progress(written);
    }
    file.flush()
        .map_err(|e| DownloadError::Failed(e.to_string()))?;
    if written < size {
        return Ok(Attempt::Retry(format!(
            "incomplete: {written} of {size} bytes"
        )));
    }
    Ok(Attempt::Done)
}

/// Download `url` to `dest` through `dest.part`, resuming after dropped connections (one try
/// plus one per `backoff` wait). The final file appears only once its SHA-256 matches; a
/// mismatch deletes it. `progress` receives the bytes downloaded so far.
#[allow(clippy::too_many_arguments)] // one call site; a struct would only rename them
pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    backoff: &[Duration],
    cancel: &AtomicBool,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<(), DownloadError> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| DownloadError::Failed(e.to_string()))?;
    }
    let part = part_path(dest);
    let mut last = String::new();
    for attempt in 0..=backoff.len() {
        if attempt > 0 {
            tokio::time::sleep(backoff[attempt - 1]).await;
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(DownloadError::Cancelled);
        }
        match try_once(client, url, &part, size, cancel, progress).await? {
            Attempt::Done => {
                let hash = sha256_file(&part).map_err(|e| DownloadError::Failed(e.to_string()))?;
                if hash != sha256 {
                    let _ = std::fs::remove_file(&part);
                    return Err(DownloadError::Mismatch);
                }
                let _ = std::fs::remove_file(dest);
                std::fs::rename(&part, dest).map_err(|e| DownloadError::Failed(e.to_string()))?;
                return Ok(());
            }
            Attempt::Retry(e) => {
                log::warn!("update download attempt {} failed: {e}", attempt + 1);
                last = e;
            }
        }
    }
    Err(DownloadError::Failed(last))
}

// ---- Install -------------------------------------------------------------------------------

/// How the installer is started (pure for tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchCommand {
    /// Run `program` with `args`.
    Direct { program: String, args: Vec<String> },
    /// Windows: `cmd /C <line>`, passed verbatim (cmd does not follow the usual quoting).
    Shell { line: String },
}

/// The command that installs `file` for `kind`; `exe` is the running app, restarted after an
/// MSI upgrade.
///
/// NSIS flags checked in tauri-bundler 2.10's `installer.nsi`: `/P` passive mode (progress
/// only, the running app is closed through Restart Manager), `/R` restarts the app after a
/// passive install, `/UPDATE` skips the reinstall page.
pub fn launch_command(kind: InstallKind, file: &Path, exe: &Path) -> LaunchCommand {
    let file_s = file.to_string_lossy().into_owned();
    match kind {
        InstallKind::Nsis => LaunchCommand::Direct {
            program: file_s,
            args: vec!["/P".into(), "/R".into(), "/UPDATE".into()],
        },
        // Per-machine MSI: Windows asks for permission. Restart best effort after success.
        InstallKind::Msi => LaunchCommand::Shell {
            line: format!(
                "msiexec /i \"{file_s}\" /passive && start \"\" \"{}\"",
                exe.to_string_lossy()
            ),
        },
        // Finder mounts it and shows the drag-to-Applications window.
        InstallKind::Dmg => LaunchCommand::Direct {
            program: "open".into(),
            args: vec![file_s],
        },
    }
}

/// Start the installer, detached from this process.
pub fn launch(cmd: &LaunchCommand) -> Result<(), String> {
    let mut c = match cmd {
        LaunchCommand::Direct { program, args } => {
            let mut c = std::process::Command::new(program);
            c.args(args);
            c
        }
        LaunchCommand::Shell { line } => {
            let mut c = std::process::Command::new("cmd");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.raw_arg(format!("/C {line}"));
            }
            #[cfg(not(windows))]
            c.arg("-c").arg(line);
            c
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    c.spawn()
        .map(|_| ())
        .map_err(|e| format!("The installer could not be started: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, size: u64, digest: Option<&str>) -> String {
        format!(
            r#"{{"name": "{name}", "size": {size}, {}"browser_download_url": "https://github.com/{REPO}/releases/download/v0.3.0/{name}"}}"#,
            digest
                .map(|d| format!(r#""digest": "{d}", "#))
                .unwrap_or_default()
        )
    }

    fn release(assets: &[String]) -> String {
        format!(
            r#"{{"tag_name": "v0.3.0", "html_url": "https://github.com/{REPO}/releases/tag/v0.3.0",
                "draft": false, "prerelease": false, "assets": [{}]}}"#,
            assets.join(",")
        )
    }

    fn full_release() -> String {
        release(&[
            asset("Obsidian.Manager_0.3.0_aarch64.dmg", 30, None),
            asset("Obsidian.Manager_0.3.0_aarch64.dmg.sha256", 99, None),
            asset("Obsidian.Manager_0.3.0_x64-setup.exe", 20, None),
            asset("Obsidian.Manager_0.3.0_x64-setup.exe.sha256", 99, None),
            asset("Obsidian.Manager_0.3.0_x64_en-US.msi", 25, None),
            asset("Obsidian.Manager_0.3.0_x64_en-US.msi.sha256", 99, None),
        ])
    }

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.0", "0.1.0-1"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("0.2.0-1", "0.2.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3, false)));
        assert_eq!(parse_version("1.2"), None);
    }

    #[test]
    fn install_kind_from_platform_and_uninstaller() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            InstallKind::detect_for("windows", "x86_64", Some(d.path())),
            Some(InstallKind::Msi)
        );
        std::fs::write(d.path().join("uninstall.exe"), "x").unwrap();
        assert_eq!(
            InstallKind::detect_for("windows", "x86_64", Some(d.path())),
            Some(InstallKind::Nsis)
        );
        assert_eq!(
            InstallKind::detect_for("macos", "aarch64", None),
            Some(InstallKind::Dmg)
        );
        // No Intel Mac and no Linux builds.
        assert_eq!(InstallKind::detect_for("macos", "x86_64", None), None);
        assert_eq!(InstallKind::detect_for("linux", "x86_64", None), None);
    }

    #[test]
    fn picks_installer_per_install_kind() {
        let r = full_release();
        let pick = |k| {
            let (info, sha) = evaluate(&r, "0.2.0", Some(k)).unwrap().unwrap();
            let inst = info.installer.unwrap();
            assert!(sha.unwrap().ends_with(&format!("{}.sha256", inst.name)));
            inst.name
        };
        assert_eq!(
            pick(InstallKind::Nsis),
            "Obsidian.Manager_0.3.0_x64-setup.exe"
        );
        assert_eq!(
            pick(InstallKind::Msi),
            "Obsidian.Manager_0.3.0_x64_en-US.msi"
        );
        assert_eq!(pick(InstallKind::Dmg), "Obsidian.Manager_0.3.0_aarch64.dmg");
        // An NSIS install never gets the MSI, even when the setup is missing.
        let no_setup = release(&[asset("Obsidian.Manager_0.3.0_x64_en-US.msi", 25, None)]);
        let (info, _) = evaluate(&no_setup, "0.2.0", Some(InstallKind::Nsis))
            .unwrap()
            .unwrap();
        assert_eq!(info.installer, None);
        // Intel Mac / Linux: only the release page.
        let (info, sha) = evaluate(&r, "0.2.0", None).unwrap().unwrap();
        assert_eq!((info.installer, sha), (None, None));
        assert!(is_allowed_url(&info.page_url));
        assert_eq!(info.current, "0.2.0");
        assert_eq!(info.version, "0.3.0");
    }

    #[test]
    fn checksum_from_digest_when_no_sha256_file() {
        let hex = "AB".repeat(32);
        let r = release(&[asset(
            "Obsidian.Manager_0.3.0_x64-setup.exe",
            20,
            Some(&format!("sha256:{hex}")),
        )]);
        let (info, sha_url) = evaluate(&r, "0.2.0", Some(InstallKind::Nsis))
            .unwrap()
            .unwrap();
        assert_eq!(sha_url, None);
        assert_eq!(info.installer.unwrap().sha256, hex.to_lowercase());
        // Neither: the checksum stays empty, and `check` then drops the installer.
        let r = release(&[asset("Obsidian.Manager_0.3.0_x64-setup.exe", 20, None)]);
        let (info, sha_url) = evaluate(&r, "0.2.0", Some(InstallKind::Nsis))
            .unwrap()
            .unwrap();
        assert_eq!(
            (info.installer.unwrap().sha256, sha_url),
            (String::new(), None)
        );
    }

    #[test]
    fn same_or_older_or_prerelease_is_no_update() {
        let r = full_release();
        assert_eq!(evaluate(&r, "0.3.0", Some(InstallKind::Dmg)).unwrap(), None);
        assert_eq!(evaluate(&r, "0.4.0", Some(InstallKind::Dmg)).unwrap(), None);
        let pre = r.replace(r#""prerelease": false"#, r#""prerelease": true"#);
        assert_eq!(
            evaluate(&pre, "0.1.0", Some(InstallKind::Dmg)).unwrap(),
            None
        );
        assert!(evaluate("{", "0.1.0", None).is_err());
    }

    #[test]
    fn sha256_from_release_file_or_digest() {
        let hex = "a".repeat(64);
        assert_eq!(
            parse_sha256(&format!("{hex}  Obsidian.Manager_0.3.0_x64-setup.exe\n")),
            Some(hex.clone())
        );
        assert_eq!(
            parse_sha256(&format!("sha256:{}", "B".repeat(64))),
            Some("b".repeat(64))
        );
        assert_eq!(parse_sha256("not a hash"), None);
        assert_eq!(parse_sha256(&"z".repeat(64)), None);
        assert_eq!(parse_sha256(""), None);
    }

    #[test]
    fn urls_outside_the_project_releases_are_refused() {
        assert!(is_allowed_url(&format!(
            "https://github.com/{REPO}/releases/tag/v0.3.0"
        )));
        assert!(allowed_download_url(&format!(
            "https://github.com/{REPO}/releases/download/v0.3.0/x.exe"
        )));
        for bad in [
            format!("https://github.com/{REPO}/releases/tag/v0.3.0"),
            "https://github.com/other/obsidian-sync/releases/download/v1/x.exe".into(),
            format!("http://github.com/{REPO}/releases/download/v1/x.exe"),
            format!("https://github.com/{REPO}/releases/download/../../evil"),
            format!("https://github.com/{REPO}/releases/download@evil.com/x"),
            "https://evil.example/releases/download/x.exe".into(),
            "file:///C:/Windows/System32/calc.exe".into(),
        ] {
            assert!(!allowed_download_url(&bad), "{bad}");
        }
        assert!(!is_allowed_url("https://evil.example/releases/x.dmg"));
        assert!(allowed_redirect_host(
            "release-assets.githubusercontent.com"
        ));
        assert!(allowed_redirect_host("objects.githubusercontent.com"));
        assert!(!allowed_redirect_host("evil.example"));
        assert!(!allowed_redirect_host("githubusercontent.com.evil.example"));
        // An asset outside the project's releases never becomes an installer.
        let r = release(&[asset("Obsidian.Manager_0.3.0_x64-setup.exe", 20, None)])
            .replace("https://github.com/", "https://evil.example/");
        assert!(evaluate(&r, "0.2.0", Some(InstallKind::Nsis)).is_err());
        let r = release(&[asset("Obsidian.Manager_0.3.0_x64-setup.exe", 20, None)]).replace(
            "releases/download/v0.3.0/",
            "releases/download/v0.3.0/../../",
        );
        let (info, _) = evaluate(&r, "0.2.0", Some(InstallKind::Nsis))
            .unwrap()
            .unwrap();
        assert_eq!(info.installer, None);
    }

    #[test]
    fn cleanup_keeps_only_newer_installers() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "Obsidian.Manager_0.2.2_x64-setup.exe",
            "Obsidian.Manager_0.2.3_x64-setup.exe",
            "Obsidian.Manager_0.2.3_x64-setup.exe.part",
            "Obsidian.Manager_0.2.3-1_x64_en-US.msi",
            "Obsidian.Manager_0.2.4_x64-setup.exe",
            "Obsidian.Manager_0.2.4_aarch64.dmg.part",
            "other.txt",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        assert_eq!(cleanup(dir.path(), "0.2.3"), 4);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "Obsidian.Manager_0.2.4_aarch64.dmg.part",
                "Obsidian.Manager_0.2.4_x64-setup.exe",
                "other.txt",
            ]
        );
        assert_eq!(cleanup(&dir.path().join("missing"), "0.2.3"), 0);
        assert_eq!(
            version_of_file("Obsidian.Manager_0.2.3-1_x64_en-US.msi").as_deref(),
            Some("0.2.3-1")
        );
        assert_eq!(version_of_file("Obsidian.Manager_x_x64-setup.exe"), None);
    }

    #[test]
    fn next_step_decisions() {
        use NextStep::*;
        assert_eq!(next_step(true, true, false, true), Download);
        assert_eq!(next_step(false, true, false, true), Announce);
        assert_eq!(next_step(true, true, true, true), MarkReady);
        assert_eq!(next_step(false, true, true, true), MarkReady);
        assert_eq!(next_step(true, false, false, true), Announce);
        // Debug builds never download or install.
        assert_eq!(next_step(true, true, false, false), Announce);
        assert_eq!(next_step(true, true, true, false), Announce);
    }

    fn info(v: &str) -> UpdateInfo {
        UpdateInfo {
            version: v.into(),
            current: "0.2.0".into(),
            page_url: String::new(),
            installer: None,
            install_kind: None,
        }
    }

    #[test]
    fn state_keeps_progress_for_the_same_version() {
        let u = Updates::default();
        assert_eq!(u.status(true), None);
        u.found(Some(info("0.3.0")));
        assert_eq!(u.phase(), Some(UpdatePhase::Available));
        u.set_phase("0.3.0", UpdatePhase::Ready);
        u.found(Some(info("0.3.0")));
        assert_eq!(u.phase(), Some(UpdatePhase::Ready));
        // A failure is retried by the next check.
        u.set_phase(
            "0.3.0",
            UpdatePhase::Failed {
                message: "x".into(),
                cancelled: false,
            },
        );
        u.found(Some(info("0.3.0")));
        assert_eq!(u.phase(), Some(UpdatePhase::Available));
        // A newer release starts over; another version's phase change is ignored.
        u.set_phase("0.3.0", UpdatePhase::Ready);
        u.found(Some(info("0.4.0")));
        assert_eq!(u.phase(), Some(UpdatePhase::Available));
        u.set_phase("0.3.0", UpdatePhase::Ready);
        assert_eq!(u.phase(), Some(UpdatePhase::Available));
        assert!(u.info("0.4.0").is_some() && u.info("0.3.0").is_none());
        u.found(None);
        assert_eq!(u.status(true), None);
        // One download at a time; one notification per version.
        assert!(u.begin_download());
        assert!(!u.begin_download());
        u.end_download();
        assert!(u.begin_download());
        assert!(u.should_notify("0.4.0"));
        assert!(!u.should_notify("0.4.0"));
        assert!(u.should_notify("0.5.0"));
    }

    #[test]
    fn status_serializes_for_the_ui() {
        let u = Updates::default();
        u.found(Some(info("0.3.0")));
        u.set_phase("0.3.0", UpdatePhase::Downloading { done: 5, total: 9 });
        let v = serde_json::to_value(u.status(false).unwrap()).unwrap();
        assert_eq!(v["phase"]["phase"], "downloading");
        assert_eq!(v["phase"]["done"], 5);
        assert_eq!(v["auto_download"], false);
        assert_eq!(v["info"]["version"], "0.3.0");
        let r = serde_json::to_value(UpdateCheckResult::UpToDate {
            current: "0.2.0".into(),
        })
        .unwrap();
        assert_eq!(r["result"], "up_to_date");
        assert_eq!(
            serde_json::to_value(InstallKind::Nsis).unwrap(),
            serde_json::json!("nsis")
        );
    }

    #[test]
    fn installer_command_per_install_kind() {
        let file = Path::new(r"C:\Data\updates\Obsidian.Manager_0.3.0_x64-setup.exe");
        let exe = Path::new(r"C:\Users\u\AppData\Local\Obsidian Manager\obsidian-manager.exe");
        assert_eq!(
            launch_command(InstallKind::Nsis, file, exe),
            LaunchCommand::Direct {
                program: file.to_string_lossy().into_owned(),
                args: vec!["/P".into(), "/R".into(), "/UPDATE".into()],
            }
        );
        let msi = Path::new(r"C:\Data\updates\Obsidian.Manager_0.3.0_x64_en-US.msi");
        assert_eq!(
            launch_command(InstallKind::Msi, msi, exe),
            LaunchCommand::Shell {
                line: format!(
                    "msiexec /i \"{}\" /passive && start \"\" \"{}\"",
                    msi.display(),
                    exe.display()
                ),
            }
        );
        let dmg = Path::new("/Users/u/Library/updates/Obsidian.Manager_0.3.0_aarch64.dmg");
        assert_eq!(
            launch_command(InstallKind::Dmg, dmg, Path::new("/Applications/x")),
            LaunchCommand::Direct {
                program: "open".into(),
                args: vec![dmg.to_string_lossy().into_owned()],
            }
        );
    }

    // ---- Download against a local HTTP server -----------------------------------------

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        /// Serve the body, honouring `Range`.
        Normal,
        /// First request: send half the body, then close.
        DropOnce,
        /// Redirect to a host outside the allowed list.
        RedirectAway,
    }

    /// A one-file HTTP/1.1 server; returns its URL and the request count.
    async fn serve(body: Vec<u8>, mode: Mode) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c2 = count.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                let n = c2.fetch_add(1, Ordering::SeqCst);
                let body = body.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let len = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..len]).to_string();
                    let start = req
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("range: bytes=")
                                .map(String::from)
                        })
                        .and_then(|r| r.trim_end_matches('-').trim().parse::<usize>().ok());
                    if mode == Mode::RedirectAway {
                        let _ = s
                            .write_all(
                                b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/x\r\nContent-Length: 0\r\n\r\n",
                            )
                            .await;
                        return;
                    }
                    let (status, from) = match start {
                        Some(f) => ("206 Partial Content", f),
                        None => ("200 OK", 0),
                    };
                    let part = &body[from..];
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\nConnection: close\r\n\r\n",
                        part.len(),
                        body.len() - 1,
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    if mode == Mode::DropOnce && n == 0 {
                        let _ = s.write_all(&part[..part.len() / 2]).await;
                        let _ = s.shutdown().await;
                        return;
                    }
                    let _ = s.write_all(part).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/file"), count)
    }

    fn test_client() -> reqwest::Client {
        let policy = reqwest::redirect::Policy::custom(|a| {
            if a.url().host_str().is_some_and(allowed_redirect_host) {
                a.follow()
            } else {
                a.error("redirect outside GitHub refused")
            }
        });
        reqwest::Client::builder().redirect(policy).build().unwrap()
    }

    fn body() -> (Vec<u8>, String) {
        let b: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sha = hex::encode(Sha256::digest(&b));
        (b, sha)
    }

    #[tokio::test]
    async fn download_full_and_verified() {
        let (b, sha) = body();
        let (url, _) = serve(b.clone(), Mode::Normal).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d
            .path()
            .join("updates/Obsidian.Manager_0.3.0_x64-setup.exe");
        let mut seen = vec![];
        let cancel = AtomicBool::new(false);
        download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &sha,
            &[],
            &cancel,
            &mut |n| seen.push(n),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b);
        assert!(!part_path(&dest).exists());
        assert_eq!(seen.last(), Some(&(b.len() as u64)));
        assert!(is_downloaded(
            dest.parent().unwrap(),
            &InstallerAsset {
                name: "Obsidian.Manager_0.3.0_x64-setup.exe".into(),
                url,
                size: b.len() as u64,
                sha256: sha,
            }
        ));
    }

    #[tokio::test]
    async fn download_resumes_after_a_dropped_connection() {
        let (b, sha) = body();
        let (url, count) = serve(b.clone(), Mode::DropOnce).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("x.exe");
        let cancel = AtomicBool::new(false);
        download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &sha,
            &[Duration::ZERO, Duration::ZERO],
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b);
        assert_eq!(count.load(Ordering::SeqCst), 2, "one dropped, one resumed");
    }

    #[tokio::test]
    async fn checksum_mismatch_deletes_the_file() {
        let (b, _) = body();
        let (url, _) = serve(b.clone(), Mode::Normal).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("x.exe");
        let cancel = AtomicBool::new(false);
        let e = download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &"0".repeat(64),
            &[Duration::ZERO],
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(e, DownloadError::Mismatch);
        assert!(!dest.exists() && !part_path(&dest).exists());
    }

    #[tokio::test]
    async fn cancel_keeps_the_partial_file() {
        let (b, sha) = body();
        let (url, _) = serve(b.clone(), Mode::Normal).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("x.exe");
        let cancel = AtomicBool::new(false);
        let e = download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &sha,
            &[],
            &cancel,
            &mut |n| {
                if n > 0 {
                    cancel.store(true, Ordering::SeqCst);
                }
            },
        )
        .await
        .unwrap_err();
        assert_eq!(e, DownloadError::Cancelled);
        assert!(!dest.exists());
        let kept = std::fs::metadata(part_path(&dest)).unwrap().len();
        assert!(kept > 0 && kept < b.len() as u64, "{kept}");
        // A later attempt resumes from the partial file.
        cancel.store(false, Ordering::SeqCst);
        download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &sha,
            &[],
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b);
    }

    #[tokio::test]
    async fn redirect_to_another_host_is_refused() {
        let (b, sha) = body();
        let (url, count) = serve(b.clone(), Mode::RedirectAway).await;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("x.exe");
        let cancel = AtomicBool::new(false);
        let e = download(
            &test_client(),
            &url,
            &dest,
            b.len() as u64,
            &sha,
            &[Duration::ZERO, Duration::ZERO],
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap_err();
        assert!(matches!(e, DownloadError::Failed(_)), "{e:?}");
        assert_eq!(count.load(Ordering::SeqCst), 1, "not retried");
        assert!(!dest.exists());
    }

    /// Against the real latest release: `cargo test live_ -- --ignored`.
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_latest_release_has_verifiable_installers() {
        for kind in [InstallKind::Nsis, InstallKind::Msi, InstallKind::Dmg] {
            let info = check("0.0.1", Some(kind))
                .await
                .unwrap()
                .expect("a release newer than 0.0.1");
            assert!(is_allowed_url(&info.page_url));
            match info.installer {
                Some(i) => println!("{kind:?}: {} {} {}", info.version, i.name, i.sha256),
                None => println!("{kind:?}: no verifiable installer in {}", info.version),
            }
        }
    }
}
