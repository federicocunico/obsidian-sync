//! In-app OAuth 2.0 authorization-code login with PKCE (RFC 7636) for the project's public
//! Dropbox and Microsoft apps (obsidian-manager-multicloud design D3).
//!
//! rclone v1.76 does not send a PKCE challenge for these backends, and a public client has no
//! secret, so the app runs the flow itself: loopback listener on `127.0.0.1:53682`, the system
//! browser, a 5-minute timeout and cancellation. The token is stored in rclone's token JSON
//! format, and refreshed by the app before runs (see [`needs_refresh`] and [`refresh`]).

use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use super::oauth::OauthState;
use crate::config::ProfileKind;

pub const LOOPBACK_ADDR: &str = "127.0.0.1:53682";
pub const REDIRECT_URI: &str = "http://localhost:53682/";
/// Refresh when the token expires within this margin (runs can be long).
pub const REFRESH_MARGIN: Duration = Duration::from_secs(30 * 60);

pub const DROPBOX_SCOPES: &str =
    "account_info.read files.metadata.read files.metadata.write files.content.read files.content.write";
pub const ONEDRIVE_SCOPES: &str = "Files.ReadWrite offline_access User.Read";

pub const WORK_ACCOUNT_REFUSED: &str = "Only personal Microsoft accounts (Outlook, Hotmail, Live, Microsoft 365 Personal or Family) are supported. Work or school accounts are not supported yet.";

/// A provider with a public PKCE app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Dropbox,
    OneDrive,
}

impl Provider {
    pub fn for_kind(kind: ProfileKind) -> Option<Provider> {
        match kind {
            ProfileKind::DropboxOauth => Some(Provider::Dropbox),
            ProfileKind::OnedrivePersonal => Some(Provider::OneDrive),
            _ => None,
        }
    }
    pub fn authorize_endpoint(self) -> &'static str {
        match self {
            Provider::Dropbox => "https://www.dropbox.com/oauth2/authorize",
            Provider::OneDrive => {
                "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
            }
        }
    }
    pub fn token_endpoint(self) -> &'static str {
        match self {
            Provider::Dropbox => "https://api.dropboxapi.com/oauth2/token",
            Provider::OneDrive => "https://login.microsoftonline.com/consumers/oauth2/v2.0/token",
        }
    }
    pub fn scopes(self) -> &'static str {
        match self {
            Provider::Dropbox => DROPBOX_SCOPES,
            Provider::OneDrive => ONEDRIVE_SCOPES,
        }
    }
}

/// PKCE verifier (high-entropy, unreserved characters) and its S256 challenge.
pub fn pkce_pair() -> (String, String) {
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    (verifier.clone(), challenge(&verifier))
}

pub fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The consent page URL. No client secret is ever involved.
pub fn authorize_url(p: Provider, client_id: &str, challenge: &str, state: &str) -> String {
    let mut q: Vec<(&str, &str)> = vec![
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT_URI),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("scope", p.scopes()),
    ];
    match p {
        Provider::Dropbox => q.push(("token_access_type", "offline")),
        Provider::OneDrive => q.push(("prompt", "select_account")),
    }
    format!("{}?{}", p.authorize_endpoint(), query(&q))
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the browser brought back to the loopback listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callback {
    Code {
        code: String,
        state: String,
    },
    Error {
        error: String,
        description: String,
    },
    /// Any other request (favicon, probes): ignored.
    Other,
}

/// Parse the request line `GET /?code=…&state=… HTTP/1.1`.
pub fn parse_callback(request: &str) -> Callback {
    let line = request.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Callback::Other;
    }
    let target = parts.next().unwrap_or("");
    let Some((path, q)) = target.split_once('?') else {
        return Callback::Other;
    };
    if path != "/" {
        return Callback::Other;
    }
    let get = |k: &str| {
        q.split('&').find_map(|kv| {
            let (a, b) = kv.split_once('=').unwrap_or((kv, ""));
            (a == k).then(|| decode(b))
        })
    };
    if let Some(error) = get("error") {
        return Callback::Error {
            error,
            description: get("error_description").unwrap_or_default(),
        };
    }
    match (get("code"), get("state")) {
        (Some(code), Some(state)) => Callback::Code { code, state },
        _ => Callback::Other,
    }
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Obsidian Manager</title><body style=\"font-family:system-ui;margin:3em\"><h2>Login received</h2><p>You can close this tab and return to Obsidian Manager.</p>";
const PAGE_ERR: &str = "<!doctype html><meta charset=utf-8><title>Obsidian Manager</title><body style=\"font-family:system-ui;margin:3em\"><h2>Login not completed</h2><p>Return to Obsidian Manager for details.</p>";

async fn respond(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Map a provider error from the callback or the token endpoint to a user message.
pub fn map_error(p: Provider, error: &str, description: &str) -> String {
    let d = description.to_lowercase();
    if p == Provider::OneDrive
        && (d.contains("aadsts50020")
            || d.contains("aadsts50194")
            || d.contains("aadsts9002331")
            || d.contains("aadsts50177")
            || d.contains("work or school")
            || d.contains("organizational account"))
    {
        return WORK_ACCOUNT_REFUSED.into();
    }
    match error {
        "access_denied" => "Access was not granted in the browser".into(),
        _ if !description.is_empty() => format!("Login failed: {description}"),
        _ => format!("Login failed ({error})"),
    }
}

/// Wait for the browser to come back with an authorization code for `expected_state`.
pub async fn wait_for_code(
    listener: TcpListener,
    p: Provider,
    expected_state: &str,
    timeout: Duration,
    mut cancel: watch::Receiver<Option<Duration>>,
) -> Result<String, OauthState> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let accept = tokio::select! {
            r = listener.accept() => r,
            _ = tokio::time::sleep_until(deadline) => return Err(OauthState::TimedOut),
            _ = cancel.changed() => return Err(OauthState::Cancelled),
        };
        let Ok((mut stream, _)) = accept else {
            continue;
        };
        let mut buf = vec![0u8; 8192];
        let n = match tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf)).await {
            Ok(Ok(n)) => n,
            _ => continue,
        };
        match parse_callback(&String::from_utf8_lossy(&buf[..n])) {
            Callback::Other => respond(&mut stream, "404 Not Found", "").await,
            Callback::Error { error, description } => {
                respond(&mut stream, "200 OK", PAGE_ERR).await;
                return Err(OauthState::Failed {
                    reason: map_error(p, &error, &description),
                });
            }
            Callback::Code { code, state } => {
                if state != expected_state {
                    // Not our login (stale tab): keep waiting.
                    respond(&mut stream, "400 Bad Request", PAGE_ERR).await;
                    continue;
                }
                respond(&mut stream, "200 OK", PAGE_OK).await;
                return Ok(code);
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TokenError {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

/// rclone's token JSON: `{"access_token","token_type","refresh_token","expiry"}`.
pub fn rclone_token(
    resp_json: &str,
    previous_refresh: Option<&str>,
    now: SystemTime,
) -> Result<String, String> {
    let r: TokenResponse =
        serde_json::from_str(resp_json).map_err(|e| format!("Unexpected token response: {e}"))?;
    let refresh = r
        .refresh_token
        .or_else(|| previous_refresh.map(String::from))
        .ok_or("The provider did not return a refresh token")?;
    let expiry = now + Duration::from_secs(r.expires_in.unwrap_or(3600));
    let token_type = match r.token_type.as_deref() {
        Some(t) if t.eq_ignore_ascii_case("bearer") => "Bearer".to_string(),
        Some(t) => t.to_string(),
        None => "Bearer".to_string(),
    };
    Ok(serde_json::json!({
        "access_token": r.access_token,
        "token_type": token_type,
        "refresh_token": refresh,
        "expiry": chrono::DateTime::<chrono::Utc>::from(expiry).to_rfc3339(),
    })
    .to_string())
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("obsidian-manager")
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client")
}

async fn token_request(
    p: Provider,
    form: &[(&str, &str)],
    previous_refresh: Option<&str>,
) -> Result<String, String> {
    let resp = http()
        .post(p.token_endpoint())
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(query(form))
        .send()
        .await
        .map_err(|e| format!("Could not reach the provider: {e}"))?;
    let ok = resp.status().is_success();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !ok {
        let e: TokenError = serde_json::from_str(&body).unwrap_or(TokenError {
            error: "http_error".into(),
            error_description: String::new(),
        });
        return Err(map_error(p, &e.error, &e.error_description));
    }
    rclone_token(&body, previous_refresh, SystemTime::now())
}

/// Exchange the authorization code (with the PKCE verifier; no secret).
pub async fn exchange_code(
    p: Provider,
    client_id: &str,
    code: &str,
    verifier: &str,
) -> Result<String, String> {
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("redirect_uri", REDIRECT_URI),
        ("code_verifier", verifier),
    ];
    if p == Provider::OneDrive {
        form.push(("scope", ONEDRIVE_SCOPES));
    }
    token_request(p, &form, None).await
}

/// Refresh a stored rclone token JSON. Returns the new token JSON.
pub async fn refresh(p: Provider, client_id: &str, token_json: &str) -> Result<String, String> {
    let rt = refresh_token_of(token_json).ok_or("No refresh token stored")?;
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", rt.as_str()),
        ("client_id", client_id),
    ];
    if p == Provider::OneDrive {
        form.push(("scope", ONEDRIVE_SCOPES));
    }
    token_request(p, &form, Some(&rt)).await
}

pub fn refresh_token_of(token_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(token_json).ok()?;
    v.get("refresh_token")?.as_str().map(String::from)
}

pub fn access_token_of(token_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(token_json).ok()?;
    v.get("access_token")?.as_str().map(String::from)
}

/// Whether a stored token expires within [`REFRESH_MARGIN`] (or has no readable expiry).
pub fn needs_refresh(token_json: &str, now: SystemTime) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(token_json) else {
        return false;
    };
    let Some(exp) = v.get("expiry").and_then(|e| e.as_str()) else {
        return true;
    };
    match chrono::DateTime::parse_from_rfc3339(exp) {
        Ok(t) => SystemTime::from(t) < now + REFRESH_MARGIN,
        Err(_) => true,
    }
}

/// OneDrive: the user's personal drive (`drive_id`) and identity, after login.
pub async fn onedrive_drive(access_token: &str) -> Result<(String, Option<String>), String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Drive {
        id: String,
        #[serde(default)]
        drive_type: Option<String>,
        #[serde(default)]
        owner: Option<serde_json::Value>,
    }
    let resp = http()
        .get("https://graph.microsoft.com/v1.0/me/drive")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Could not reach OneDrive: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "OneDrive did not return the drive ({})",
            resp.status()
        ));
    }
    let d: Drive = resp.json().await.map_err(|e| e.to_string())?;
    if d.drive_type.as_deref().is_some_and(|t| t != "personal") {
        return Err(WORK_ACCOUNT_REFUSED.into());
    }
    let name = d
        .owner
        .as_ref()
        .and_then(|o| o.pointer("/user/displayName"))
        .and_then(|v| v.as_str())
        .map(String::from);
    Ok((d.id, name))
}

/// Dropbox: the account e-mail, after login.
pub async fn dropbox_identity(access_token: &str) -> Option<String> {
    let resp = http()
        .post("https://api.dropboxapi.com/2/users/get_current_account")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    let v: serde_json::Value = resp.json().await.ok()?;
    v.get("email")?.as_str().map(String::from)
}

/// Bind the loopback listener (fails clearly when another login holds the port).
pub async fn bind() -> Result<TcpListener, String> {
    TcpListener::bind(LOOPBACK_ADDR).await.map_err(|e| {
        format!(
            "Could not start the login listener on {LOOPBACK_ADDR} (is another login open?): {e}"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s256_challenge_is_base64url_sha256() {
        assert_eq!(
            challenge("abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJK"),
            "p3ic1oxbIaP-82HZhYmV69KnKxq1S1TXUUwK-TjzMk8" // cross-checked with Python hashlib
        );
        let (v, c) = pkce_pair();
        assert!(v.len() >= 43 && v.len() <= 128);
        assert!(v.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_eq!(c, challenge(&v));
        assert_ne!(pkce_pair().0, v);
    }

    #[test]
    fn dropbox_url_has_pkce_scopes_offline_and_no_secret() {
        let u = authorize_url(Provider::Dropbox, "appkey123", "CHAL", "st8");
        assert!(u.starts_with("https://www.dropbox.com/oauth2/authorize?"));
        assert!(u.contains("client_id=appkey123"));
        assert!(u.contains("code_challenge=CHAL&code_challenge_method=S256"));
        assert!(u.contains("redirect_uri=http%3A%2F%2Flocalhost%3A53682%2F"));
        assert!(u.contains("token_access_type=offline"));
        assert!(u.contains("state=st8"));
        assert!(u.contains(
            "scope=account_info.read%20files.metadata.read%20files.metadata.write%20files.content.read%20files.content.write"
        ));
        assert!(!u.contains("secret"));
        assert!(!u.contains("sharing"));
    }

    #[test]
    fn onedrive_url_uses_consumers_and_minimal_scopes() {
        let u = authorize_url(Provider::OneDrive, "cid", "CHAL", "s");
        assert!(u.starts_with("https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?"));
        assert!(u.contains("scope=Files.ReadWrite%20offline_access%20User.Read"));
        assert!(u.contains("code_challenge_method=S256"));
        assert!(!u.contains("Files.ReadWrite.All") && !u.contains("Sites"));
        assert!(!u.contains("secret"));
    }

    #[test]
    fn callback_parsing() {
        assert_eq!(
            parse_callback("GET /?code=ab%2Fc&state=xyz HTTP/1.1\r\nHost: x\r\n\r\n"),
            Callback::Code {
                code: "ab/c".into(),
                state: "xyz".into()
            }
        );
        assert_eq!(
            parse_callback(
                "GET /?error=access_denied&error_description=The+user+denied HTTP/1.1\r\n"
            ),
            Callback::Error {
                error: "access_denied".into(),
                description: "The user denied".into()
            }
        );
        assert_eq!(
            parse_callback("GET /favicon.ico HTTP/1.1\r\n"),
            Callback::Other
        );
        assert_eq!(
            parse_callback("POST /?code=a&state=b HTTP/1.1\r\n"),
            Callback::Other
        );
        assert_eq!(
            parse_callback("GET /?state=b HTTP/1.1\r\n"),
            Callback::Other
        );
        assert_eq!(
            parse_callback("GET /?code=%zz&state=b%2 HTTP/1.1"),
            Callback::Code {
                code: "%zz".into(),
                state: "b%2".into()
            }
        );
    }

    #[test]
    fn work_account_refusal_is_explained() {
        let m = map_error(
            Provider::OneDrive,
            "invalid_request",
            "AADSTS50020: User account from identity provider does not exist in tenant",
        );
        assert_eq!(m, WORK_ACCOUNT_REFUSED);
        assert_eq!(
            map_error(Provider::Dropbox, "access_denied", ""),
            "Access was not granted in the browser"
        );
        assert!(
            map_error(Provider::Dropbox, "invalid_grant", "code expired").contains("code expired")
        );
    }

    #[test]
    fn token_json_in_rclone_format() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let t = rclone_token(
            r#"{"access_token":"AT","token_type":"bearer","expires_in":14400,"refresh_token":"RT"}"#,
            None,
            now,
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["access_token"], "AT");
        assert_eq!(v["token_type"], "Bearer");
        assert_eq!(v["refresh_token"], "RT");
        assert_eq!(v["expiry"], "2027-01-15T12:00:00+00:00");
        assert!(!needs_refresh(&t, now));
        assert!(needs_refresh(&t, now + Duration::from_secs(14400 - 60)));
        // A refresh response without a new refresh token keeps the old one (Dropbox).
        let r = rclone_token(r#"{"access_token":"AT2","expires_in":10}"#, Some("RT"), now).unwrap();
        assert_eq!(refresh_token_of(&r).as_deref(), Some("RT"));
        assert_eq!(access_token_of(&r).as_deref(), Some("AT2"));
        assert!(rclone_token(r#"{"access_token":"x"}"#, None, now).is_err());
        assert!(rclone_token("nope", None, now).is_err());
    }

    #[tokio::test]
    async fn loopback_receives_code_and_ignores_strays() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (_tx, rx) = watch::channel(None);
        let waiter = tokio::spawn(wait_for_code(
            listener,
            Provider::Dropbox,
            "good",
            Duration::from_secs(10),
            rx,
        ));
        for req in [
            "GET /favicon.ico HTTP/1.1\r\n\r\n",
            "GET /?code=old&state=stale HTTP/1.1\r\n\r\n",
            "GET /?code=C0DE&state=good HTTP/1.1\r\n\r\n",
        ] {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out).await;
            if req.contains("good") {
                assert!(
                    out.contains("200 OK") && out.contains("Login received"),
                    "{out}"
                );
            }
        }
        assert_eq!(waiter.await.unwrap(), Ok("C0DE".into()));
    }

    #[tokio::test]
    async fn loopback_timeout_and_cancel() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (_tx, rx) = watch::channel(None);
        assert_eq!(
            wait_for_code(l, Provider::Dropbox, "s", Duration::from_millis(50), rx).await,
            Err(OauthState::TimedOut)
        );
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (tx, rx) = watch::channel(None);
        let w = tokio::spawn(wait_for_code(
            l,
            Provider::Dropbox,
            "s",
            Duration::from_secs(10),
            rx,
        ));
        tx.send(Some(Duration::ZERO)).unwrap();
        assert_eq!(w.await.unwrap(), Err(OauthState::Cancelled));
    }

    #[tokio::test]
    async fn provider_error_on_callback() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let (_tx, rx) = watch::channel(None);
        let w = tokio::spawn(wait_for_code(
            l,
            Provider::OneDrive,
            "s",
            Duration::from_secs(10),
            rx,
        ));
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        s.write_all(
            b"GET /?error=access_denied&error_description=AADSTS50020%3A+tenant HTTP/1.1\r\n\r\n",
        )
        .await
        .unwrap();
        assert_eq!(
            w.await.unwrap(),
            Err(OauthState::Failed {
                reason: WORK_ACCOUNT_REFUSED.into()
            })
        );
    }
}
