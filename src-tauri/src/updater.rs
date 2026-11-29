//! Startup update check (updater-ci spec; design D14). Runs before the coordinator accepts any
//! sync request, so no rclone process can exist when the updater restarts the app.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Runtime};
use tauri_plugin_updater::UpdaterExt;

pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
pub const UNVERIFIED: &str = "Update could not be verified";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Installed: the caller must restart.
    Installed {
        version: String,
    },
    NoUpdate,
    /// Check or download failed: logged, launch continues.
    Failed {
        reason: String,
        user_visible: bool,
    },
}

#[derive(Clone, serde::Serialize)]
struct UpdateProgress {
    version: String,
    downloaded: u64,
    total: Option<u64>,
}

/// Map an updater error: signature problems are shown to the user, the rest only logged.
pub fn classify_error(e: &tauri_plugin_updater::Error) -> UpdateOutcome {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Minisign(_) | E::SignatureUtf8(_) | E::Base64(_) => UpdateOutcome::Failed {
            reason: format!("{UNVERIFIED}: {e}"),
            user_visible: true,
        },
        other => UpdateOutcome::Failed {
            reason: other.to_string(),
            user_visible: false,
        },
    }
}

pub async fn check_and_install<R: Runtime>(app: &AppHandle<R>) -> UpdateOutcome {
    let updater = match app.updater_builder().timeout(CHECK_TIMEOUT).build() {
        Ok(u) => u,
        Err(e) => return classify_error(&e),
    };
    let update = match tokio::time::timeout(CHECK_TIMEOUT, updater.check()).await {
        Err(_) => {
            return UpdateOutcome::Failed {
                reason: "update check timed out after 10 s".into(),
                user_visible: false,
            }
        }
        Ok(Err(e)) => return classify_error(&e),
        Ok(Ok(None)) => return UpdateOutcome::NoUpdate,
        Ok(Ok(Some(u))) => u,
    };
    let version = update.version.clone();
    log::info!("update {version} available; downloading");
    let mut downloaded = 0u64;
    let app2 = app.clone();
    let v2 = version.clone();
    let res = update
        .download_and_install(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = app2.emit(
                    "update://progress",
                    UpdateProgress {
                        version: v2.clone(),
                        downloaded,
                        total,
                    },
                );
            },
            || log::info!("update downloaded; installing"),
        )
        .await;
    match res {
        Ok(()) => UpdateOutcome::Installed { version },
        Err(e) => classify_error(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_errors_are_user_visible() {
        let e = tauri_plugin_updater::Error::SignatureUtf8("bad".into());
        match classify_error(&e) {
            UpdateOutcome::Failed {
                reason,
                user_visible: true,
            } => assert!(reason.starts_with(UNVERIFIED)),
            o => panic!("{o:?}"),
        }
        let e = tauri_plugin_updater::Error::ReleaseNotFound;
        assert!(matches!(
            classify_error(&e),
            UpdateOutcome::Failed {
                user_visible: false,
                ..
            }
        ));
    }
}
