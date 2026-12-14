//! Secret redaction applied to every rclone output line and command line before it is logged,
//! parsed or shown (remote-accounts spec: credential storage and redaction).

use std::sync::LazyLock;

use regex::Regex;

pub const REDACTED: &str = "[REDACTED]";

static JSON_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    // Matches "key":"value" with optional escaping of the quotes (JSON embedded in a JSON log
    // message). The value may contain escape sequences such as \n inside a private key.
    Regex::new(
        r#"(\\*"(?:access_token|refresh_token|id_token|private_key|private_key_id|client_secret|password)\\*"\s*:\s*\\*")((?:[^"\\]|\\[^"\\]|\\\\[^"])*)"#,
    )
    .unwrap()
});
static KV_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    // INI / flag / query forms: token = {...}, client_secret=..., --drive-client-secret x.
    // The value stops at `"` and `\` (and the JSON object at its first `}`), so a JSON log line
    // that merely contains such a form (e.g. a note named `token=abc.md`) stays valid JSON.
    Regex::new(
        r#"(?i)(\b(?:token|client_secret|access_token|refresh_token|password|pass)\s*=\s*)(\{[^}]*\}|[^\s"\\]+)"#,
    )
    .unwrap()
});
static FLAG_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(--[a-z-]*(?:client-secret|token|password)\s+)([^\s"\\]+)"#).unwrap()
});
static PEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"-----BEGIN [A-Z ]*PRIVATE KEY-----(?s:.*?)(?:-----END [A-Z ]*PRIVATE KEY-----|$)"#,
    )
    .unwrap()
});
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(\bBearer\s+)[A-Za-z0-9._~+/=-]+"#).unwrap());
static GOOGLE_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bya29\.[A-Za-z0-9._-]+|\b1//[A-Za-z0-9._-]{20,}"#).unwrap());

/// Redact one line (or a multi-line blob).
pub fn line(input: &str) -> String {
    let s = PEM.replace_all(input, REDACTED);
    let s = JSON_SECRET.replace_all(&s, format!("${{1}}{REDACTED}"));
    let s = KV_SECRET.replace_all(&s, format!("${{1}}{REDACTED}"));
    let s = FLAG_SECRET.replace_all(&s, format!("${{1}}{REDACTED}"));
    let s = BEARER.replace_all(&s, format!("${{1}}{REDACTED}"));
    let s = GOOGLE_TOKEN.replace_all(&s, REDACTED);
    s.into_owned()
}

/// Redact a command line for diagnostics.
pub fn args(argv: &[String]) -> String {
    // `rclone authorize <backend> <base64 blob>`: the blob contains the OAuth client secret.
    let pos = argv.iter().position(|a| a == "authorize");
    let masked: Vec<String> = argv
        .iter()
        .enumerate()
        .map(|(i, a)| match pos {
            Some(p) if i > p + 1 && !a.starts_with("--") => REDACTED.to_string(),
            _ => a.clone(),
        })
        .collect();
    line(&masked.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRETS: &[&str] = &[
        "ya29.a0AfB_byC-secretAccess",
        "1//0gSecretRefreshTokenValue-abcdefghij",
        "GOCSPX-supersecret",
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC",
        "sl.Bsecretdropboxaccess",
        "dropboxrefreshsecret",
        "0123456789abcdef0123456789abcdef01234567",
    ];

    fn assert_clean(s: &str) {
        for secret in SECRETS {
            assert!(!s.contains(secret), "secret {secret} survived in: {s}");
        }
    }

    #[test]
    fn token_json() {
        let l = r#"token = {"access_token":"ya29.a0AfB_byC-secretAccess","token_type":"Bearer","refresh_token":"1//0gSecretRefreshTokenValue-abcdefghij","expiry":"2026-11-29T18:00:00Z"}"#;
        let r = line(l);
        assert_clean(&r);
        assert!(r.contains(REDACTED));
    }

    #[test]
    fn token_json_inside_json_log_message() {
        let l = r#"{"level":"info","msg":"Got token: {\"access_token\":\"sl.Bsecretdropboxaccess\",\"refresh_token\":\"dropboxrefreshsecret\"}","source":"x"}"#;
        let r = line(l);
        assert_clean(&r);
        assert!(r.starts_with(r#"{"level":"info""#));
    }

    #[test]
    fn service_account_key_and_pem() {
        let l = r#"{"type":"service_account","private_key_id":"0123456789abcdef0123456789abcdef01234567","private_key":"-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC\n-----END PRIVATE KEY-----\n","client_email":"sa@p.iam.gserviceaccount.com"}"#;
        let r = line(l);
        assert_clean(&r);
        assert!(
            r.contains("sa@p.iam.gserviceaccount.com"),
            "client_email is not secret"
        );
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC\n-----END RSA PRIVATE KEY-----";
        assert_clean(&line(pem));
    }

    #[test]
    fn json_log_lines_stay_parseable() {
        // A note named like a key=value secret, inside a JSON log line.
        let l = r#"{"time":"t","level":"info","msg":"Copied (new)","object":"token=abc.md","source":"x"}"#;
        let r = line(l);
        let v: serde_json::Value = serde_json::from_str(&r).expect("still JSON");
        assert_eq!(v["msg"], "Copied (new)");
        // Real secrets inside a JSON message are still hidden, and the line still parses.
        for l in [
            r#"{"level":"info","msg":"using pass=supersecretvalue for x","source":"y"}"#,
            r#"{"level":"info","msg":"args --dropbox-token supersecretvalue","source":"y"}"#,
        ] {
            let r = line(l);
            assert!(!r.contains("supersecretvalue"), "{r}");
            serde_json::from_str::<serde_json::Value>(&r).expect("still JSON");
        }
    }

    #[test]
    fn client_secret_forms() {
        assert_clean(&line("client_secret = GOCSPX-supersecret"));
        assert_clean(&line(r#""client_secret":"GOCSPX-supersecret""#));
        assert_clean(&line("--drive-client-secret GOCSPX-supersecret"));
        assert_clean(&line("Authorization: Bearer ya29.a0AfB_byC-secretAccess"));
        assert_clean(&args(&[
            "rclone".into(),
            "authorize".into(),
            "drive".into(),
            "client_secret=GOCSPX-supersecret".into(),
        ]));
    }

    #[test]
    fn authorize_blob_is_hidden() {
        let a = args(&[
            "rclone".into(),
            "authorize".into(),
            "drive".into(),
            "eyJjbGllbnRfc2VjcmV0IjoiR09DU1BYLXN1cGVyc2VjcmV0In0=".into(),
            "--auth-no-open-browser".into(),
        ]);
        assert_eq!(
            a,
            "rclone authorize drive [REDACTED] --auth-no-open-browser"
        );
    }

    #[test]
    fn harmless_lines_untouched() {
        let l = r#"{"level":"info","msg":"Bisync successful","source":"bisync/bisync.go:123"}"#;
        assert_eq!(line(l), l);
        assert_eq!(
            line("Copied (new) to: notes/a.md"),
            "Copied (new) to: notes/a.md"
        );
    }
}
