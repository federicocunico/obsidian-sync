//! User login via `rclone authorize` (design D4).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::rclone::args;
use crate::rclone::events::RcloneEvent;
use crate::rclone::runner::{CancelHandle, Engine, RunSpec};

pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const START: &str = "Paste the following into your remote machine --->";
const END: &str = "<---End paste";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OauthState {
    Starting,
    /// The consent page URL was opened in the browser.
    WaitingForBrowser {
        url: String,
    },
    Connected,
    Failed {
        reason: String,
    },
    Cancelled,
    TimedOut,
}

/// Extract the local consent URL from an rclone log line.
pub fn find_auth_url(line: &str) -> Option<String> {
    let i = line.find("http://127.0.0.1:53682/auth")?;
    let url: String = line[i..]
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '"')
        .collect();
    Some(url)
}

/// Extract the token JSON printed between rclone's markers.
pub fn extract_token(output: &str) -> Option<String> {
    let start = output.find(START)? + START.len();
    let rest = &output[start..];
    let end = rest.find(END)?;
    let token = rest[..end].trim();
    let v: serde_json::Value = serde_json::from_str(token).ok()?;
    v.get("access_token")?;
    Some(token.to_string())
}

pub struct Login {
    pub token: String,
}

/// Run the login. `on_state` receives progress; `open_url` opens the consent page.
#[allow(clippy::too_many_arguments)]
pub async fn login<E: Engine>(
    engine: &E,
    backend: &str,
    scope: Option<&str>,
    client: Option<(String, String)>,
    cancel: CancelHandle,
    cancel_rx: tokio::sync::watch::Receiver<Option<Duration>>,
    timeout: Duration,
    log_path: Option<std::path::PathBuf>,
    on_state: Arc<dyn Fn(OauthState) + Send + Sync>,
    open_url: Arc<dyn Fn(&str) + Send + Sync>,
) -> Result<Login, OauthState> {
    let _ = cancel;
    on_state(OauthState::Starting);
    let opened = Arc::new(Mutex::new(false));
    let opened2 = opened.clone();
    let st = on_state.clone();
    let sink = Arc::new(
        move |ev: &RcloneEvent, _: &crate::sync::accumulator::Accumulator| {
            let line = match ev {
                RcloneEvent::Raw(l) => l.as_str(),
                RcloneEvent::Log { msg, .. } => msg.as_str(),
                RcloneEvent::Stats(_) => return,
            };
            if let Some(url) = find_auth_url(line) {
                let mut o = opened2.lock().unwrap();
                if !*o {
                    *o = true;
                    open_url(&url);
                    st(OauthState::WaitingForBrowser { url });
                }
            }
        },
    );
    let argv = args::authorize(
        backend,
        scope,
        client.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
    );
    let out = engine
        .run(RunSpec {
            log_path,
            on_event: Some(sink),
            capture_stdout: true,
            cancel: Some(cancel_rx),
            deadline: Some(timeout),
            ..RunSpec::new(argv)
        })
        .await;
    if out.deadline_hit {
        on_state(OauthState::TimedOut);
        return Err(OauthState::TimedOut);
    }
    if out.term() == crate::sync::classify::Termination::Cancelled {
        on_state(OauthState::Cancelled);
        return Err(OauthState::Cancelled);
    }
    match extract_token(&out.stdout) {
        Some(token) if out.exit_code() == Some(0) => {
            on_state(OauthState::Connected);
            Ok(Login { token })
        }
        _ => {
            let lines = out.acc.diagnostic_lines();
            let reason = crate::rclone::errors::match_lines(lines.iter().copied())
                .map(|m| format!("{} — {}", m.cause, m.fixes.join("; ")))
                .unwrap_or_else(|| {
                    lines
                        .last()
                        .map(|l| l.to_string())
                        .unwrap_or_else(|| "Login failed".into())
                });
            let s = OauthState::Failed { reason };
            on_state(s.clone());
            Err(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::runner::{test_binary, RcloneRunner};

    fn fx(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/authorize")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn parses_captured_output() {
        let url = fx("waiting.stderr")
            .lines()
            .find_map(find_auth_url)
            .unwrap();
        assert_eq!(
            url,
            "http://127.0.0.1:53682/auth?state=uEt1R3OPm8USSNeG1VgzjA"
        );
        let tok = extract_token(&fx("success.stdout")).unwrap();
        assert!(tok.starts_with("{\"access_token\""));
        assert!(extract_token("no markers").is_none());
        assert!(extract_token(&format!("{START}\nnot json\n{END}")).is_none());
        // The token never survives redaction (what goes to logs).
        let red = crate::rclone::redact::line(&fx("success.stdout"));
        assert!(
            !red.contains("sl.FAKEaccess") && !red.contains("FAKErefresh"),
            "{red}"
        );
    }

    /// Both tests use rclone's fixed port 53682: run them one at a time.
    static PORT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    async fn start(
        timeout: Duration,
        cancel_after: Option<Duration>,
    ) -> Option<(Result<Login, OauthState>, Vec<OauthState>, Vec<String>)> {
        let _port = PORT.lock().await;
        let d = tempfile::tempdir().unwrap();
        let bin = test_binary()?;
        let cfg = d.path().join("rclone.conf");
        std::fs::write(&cfg, "").unwrap();
        let eng = RcloneRunner::new(bin, cfg);
        let (h, rx) = CancelHandle::new();
        let states = Arc::new(Mutex::new(vec![]));
        let urls = Arc::new(Mutex::new(vec![]));
        let (s2, u2) = (states.clone(), urls.clone());
        if let Some(after) = cancel_after {
            let (h, u3) = (h.clone(), urls.clone());
            tokio::spawn(async move {
                // Cancel once rclone listens (it printed the URL): on a loaded machine starting
                // it can take longer than `after`, and a fixed delay then cancels too early.
                let t0 = std::time::Instant::now();
                loop {
                    let listening = !u3.lock().unwrap().is_empty();
                    if listening || t0.elapsed() > Duration::from_secs(30) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                tokio::time::sleep(after).await;
                h.cancel(Duration::from_secs(2));
            });
        }
        let log = d.path().join("oauth.log");
        let res = login(
            &eng,
            "dropbox",
            None,
            None,
            h,
            rx,
            timeout,
            Some(log.clone()),
            Arc::new(move |s| s2.lock().unwrap().push(s)),
            Arc::new(move |u| u2.lock().unwrap().push(u.to_string())),
        )
        .await;
        // The listener is gone: the port can be bound again.
        let bound = std::net::TcpListener::bind("127.0.0.1:53682").is_ok();
        assert!(bound, "port 53682 still in use after login ended");
        let st = states.lock().unwrap().clone();
        let us = urls.lock().unwrap().clone();
        Some((res, st, us))
    }

    #[tokio::test]
    async fn cancel_kills_child_and_frees_port() {
        let Some((res, states, urls)) =
            start(Duration::from_secs(60), Some(Duration::from_secs(2))).await
        else {
            return;
        };
        assert!(matches!(res, Err(OauthState::Cancelled)));
        assert_eq!(urls.len(), 1);
        assert!(urls[0].starts_with("http://127.0.0.1:53682/auth?state="));
        assert!(matches!(states[1], OauthState::WaitingForBrowser { .. }));
        assert_eq!(states.last(), Some(&OauthState::Cancelled));
    }

    #[tokio::test]
    async fn timeout_stops_listener() {
        let Some((res, states, _)) = start(Duration::from_secs(2), None).await else {
            return;
        };
        assert!(matches!(res, Err(OauthState::TimedOut)));
        assert_eq!(states.last(), Some(&OauthState::TimedOut));
    }

    #[tokio::test]
    async fn google_consent_url_uses_drive_file_and_our_client() {
        let _port = PORT.lock().await;
        let Some(bin) = test_binary() else { return };
        let d = tempfile::tempdir().unwrap();
        let cfg = d.path().join("rclone.conf");
        std::fs::write(&cfg, "").unwrap();
        let eng = Arc::new(RcloneRunner::new(bin, cfg));
        let (h, rx) = CancelHandle::new();
        let (url_tx, url_rx) = tokio::sync::oneshot::channel::<String>();
        let url_tx = Arc::new(Mutex::new(Some(url_tx)));
        let e2 = eng.clone();
        let h2 = h.clone();
        let job = tokio::spawn(async move {
            login(
                &*e2,
                "drive",
                Some("drive.file"),
                Some((
                    "123-test.apps.googleusercontent.com".into(),
                    "GOCSPX-test".into(),
                )),
                h2,
                rx,
                Duration::from_secs(30),
                None,
                Arc::new(|_| {}),
                Arc::new(move |u| {
                    if let Some(tx) = url_tx.lock().unwrap().take() {
                        let _ = tx.send(u.to_string());
                    }
                }),
            )
            .await
        });
        let local = tokio::time::timeout(Duration::from_secs(15), url_rx)
            .await
            .unwrap()
            .unwrap();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .unwrap();
        let resp = client.get(&local).send().await.unwrap();
        let loc = resp
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        h.cancel(Duration::from_secs(2));
        let _ = job.await;
        assert!(loc.starts_with("https://accounts.google.com/"), "{loc}");
        assert!(
            loc.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.file"),
            "{loc}"
        );
        assert!(
            !loc.contains("auth%2Fdrive&") && !loc.ends_with("auth%2Fdrive"),
            "{loc}"
        );
        assert!(
            loc.contains("client_id=123-test.apps.googleusercontent.com"),
            "{loc}"
        );
        assert!(
            loc.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2F"),
            "{loc}"
        );
        assert!(loc.contains("access_type=offline"), "{loc}");
    }
}
