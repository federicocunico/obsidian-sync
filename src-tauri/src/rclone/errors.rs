//! The single table mapping rclone/provider error text to an outcome, a human-readable cause
//! and suggested fixes (design D7). Sync classification and account validation both use it, so
//! the same error reads the same everywhere (remote-accounts spec: failure cause mapping).

use std::sync::LazyLock;

use regex::Regex;

use crate::sync::classify::Outcome;

pub struct ErrorRule {
    pub id: &'static str,
    pub pattern: Regex,
    pub outcome: Outcome,
    pub cause: &'static str,
    pub fixes: &'static [&'static str],
}

/// The baseline is gone and a normal sync cannot bring it back: only a resync helps.
pub const BASELINE_MISSING: &str = "baseline_missing";
const BASELINE_CAUSE: &str = "The sync baseline is missing or out of date, so a resync is required";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MatchedCause {
    pub rule_id: String,
    pub outcome: Outcome,
    pub cause: String,
    pub fixes: Vec<String>,
    /// The (redacted) line that matched.
    pub excerpt: String,
}

fn rule(
    id: &'static str,
    pattern: &str,
    outcome: Outcome,
    cause: &'static str,
    fixes: &'static [&'static str],
) -> ErrorRule {
    ErrorRule {
        id,
        pattern: Regex::new(pattern).expect("valid rule regex"),
        outcome,
        cause,
        fixes,
    }
}

/// Ordered by classification priority (design D7 rules 3–8). First match wins.
pub static RULES: LazyLock<Vec<ErrorRule>> = LazyLock::new(|| {
    use Outcome::*;
    vec![
        rule(
            "safety_too_many_deletes",
            r"too many deletes \(>",
            SafetyStop,
            "Safety stop: too many deletions",
            &[
                "Check that the vault folder and the remote folder are the ones you expect",
                "Restore from remote (resync) if the files were removed by mistake",
                "Confirm deletions from the recovery screen if you really deleted them",
            ],
        ),
        rule(
            "safety_empty_listing",
            r"(?i)empty current Path[12] listing",
            SafetyStop,
            "Safety stop: too many deletions (one side is empty)",
            &[
                "Check that the vault folder is not on an unmounted or emptied drive",
                "Restore from remote (resync) if the files were removed by mistake",
            ],
        ),
        rule(
            "all_files_changed",
            r"(?i)Safety abort: all files were changed|Failed to bisync: all files were changed",
            SafetyStop,
            "Safety stop: every file changed on one side",
            &[
                "A plugin or tool may have rewritten every note, or file times may have shifted",
                "Restore from remote (resync) if the changes are unwanted",
                "Choose \"Sync anyway\" from the recovery screen if the changes are intended",
            ],
        ),
        // Only messages that mean a normal sync cannot recover. "Must run --resync to recover"
        // closes every run that fails while applying changes and says nothing about the reason:
        // see `sync::classify`.
        rule(
            BASELINE_MISSING,
            r"(?i)cannot find prior Path1 or Path2 listings|\(must run --resync\)|--resync is required|resync required",
            NeedsResync,
            BASELINE_CAUSE,
            &["Preview and run a resync from the recovery screen"],
        ),
        rule(
            "sa_no_quota",
            r"Service Accounts do not have storage quota",
            QuotaExceeded,
            "This Service Account has no storage quota and cannot save files in My Drive",
            &["Use a Shared Drive", "Use Google Drive user login instead"],
        ),
        rule(
            "quota",
            r"storageQuotaExceeded|insufficient_space|quotaExceeded|(?i)storage quota (has been )?exceeded",
            QuotaExceeded,
            "Storage quota exceeded",
            &[
                "Free up space in the cloud account or buy more storage",
                "Exclude large attachments in Settings",
            ],
        ),
        rule(
            "auth_port_in_use",
            r"53682.*address already in use|address already in use.*53682",
            ConfigError,
            "Another login is using port 53682",
            &["Close other rclone logins or apps using port 53682 and retry"],
        ),
        rule(
            "auth_sa_key",
            r"(?i)error processing credentials|error reading credentials file|failed to parse.*(credentials|private key)|private key should be a PEM",
            AuthError,
            "The Service Account key could not be read",
            &["Add the account again with a fresh JSON key from Google Cloud Console"],
        ),
        rule(
            "mega_2fa",
            r"(?i)multi-factor authentication required|EMFAREQUIRED",
            AuthError,
            "Two-step verification on this MEGA account blocks unattended sync",
            &[
                "Turn off two-step verification for this MEGA account, then log in again",
                "Or use Dropbox or OneDrive for this vault",
            ],
        ),
        rule(
            "mega_login",
            r"couldn't login: Object \(typically, node or user\) not found",
            AuthError,
            "MEGA refused the email or password",
            &["Log in again with the correct email and password"],
        ),
        rule(
            "auth",
            r"(?i)invalid_grant|unauthorized_client|invalid_client|Error 401|expired_access_token|invalid_access_token|token (has been )?(expired|revoked)|couldn't fetch token|empty token found",
            AuthError,
            "The account is no longer authorized",
            &[
                "Log in again",
                "Check the account still exists and has access to the folder",
            ],
        ),
        rule(
            "config_missing_section",
            r#"didn't find section in config file"#,
            ConfigError,
            "The account configuration is missing",
            &["Open Settings and add or re-select the account"],
        ),
        rule(
            "config_not_found",
            r"(?i)directory not found|Error 404|File not found|notFound|path/not_found|object not found",
            ConfigError,
            "Folder not found",
            &[
                "Check the remote folder ID, URL or path",
                "Make sure the folder is shared with the account",
            ],
        ),
        rule(
            "config_local_missing",
            r"(?i)local vault folder (is )?missing|vault folder does not exist",
            ConfigError,
            "The local vault folder is missing",
            &["Reconnect the drive or pick the vault folder again in Settings"],
        ),
        rule(
            "stale_lock",
            r"prior lock file found",
            TransientError,
            "A previous sync was interrupted and its lock has not expired yet",
            &["Wait about 2 minutes; the next sync recovers automatically"],
        ),
        rule(
            "rate_limit",
            r"(?i)rateLimitExceeded|userRateLimitExceeded|too_many_requests|too many requests|Error 429",
            TransientError,
            "The provider rate limit was reached",
            &[
                "Wait a few minutes; the sync retries automatically",
                "Use your own OAuth client ID (advanced setting)",
            ],
        ),
        rule(
            "network",
            r"(?i)no such host|dial tcp|i/o timeout|connection reset|connection refused|network is unreachable|TLS handshake timeout|context deadline exceeded|temporary failure in name resolution|EOF$",
            TransientError,
            "Network unreachable",
            &["Check your internet connection and retry"],
        ),
        rule(
            "server_error",
            r"Error 5\d\d|\b50[0-4] (Internal|Bad Gateway|Service Unavailable|Gateway Timeout)|backendError|internalError",
            TransientError,
            "The provider is temporarily unavailable",
            &["Retry later; the sync retries automatically"],
        ),
    ]
});

/// Non-fatal guidance attached to a run as a warning.
pub static WARNING_RULES: LazyLock<Vec<ErrorRule>> = LazyLock::new(|| {
    vec![rule(
        "drive_duplicates",
        r"(?i)Duplicate object found|duplicate (file|directory|object)",
        Outcome::Success,
        "Google Drive contains files with duplicate names",
        &["Clean up with `rclone dedupe` (see README); the launcher never deduplicates on its own"],
    )]
});

/// One file (or folder) stopped the run and no account-level rule explains why.
pub fn file_failed(path: &str, excerpt: &str) -> MatchedCause {
    MatchedCause {
        rule_id: "file_failed".into(),
        outcome: Outcome::NeedsResync,
        cause: format!("Could not sync \"{path}\""),
        fixes: vec![
            "Close other programs that may be using the file, and check that it opens".into(),
            "If its name has unusual characters, rename it".into(),
        ],
        excerpt: excerpt.chars().take(600).collect(),
    }
}

/// The provider refuses the file's name, so it can never be uploaded under it.
pub fn name_refused(path: &str, excerpt: &str) -> MatchedCause {
    let fixes = [
        "Rename the file, then try again",
        "Or add it to \"Don’t sync these files\" in the vault's settings",
    ];
    MatchedCause {
        rule_id: "name_refused".into(),
        outcome: Outcome::NeedsResync,
        cause: format!("The cloud provider does not accept the file name \"{path}\""),
        fixes: fixes.iter().map(|s| s.to_string()).collect(),
        excerpt: excerpt.chars().take(600).collect(),
    }
}

/// The run lost its baseline and gave no reason that a rule explains.
pub fn baseline_lost(excerpt: &str) -> MatchedCause {
    MatchedCause {
        rule_id: "needs_resync".into(),
        outcome: Outcome::NeedsResync,
        cause: BASELINE_CAUSE.into(),
        fixes: vec!["If it keeps happening, open the log to see what stopped the sync".into()],
        excerpt: excerpt.chars().take(600).collect(),
    }
}

pub const UNRECOGNISED: &str = "Unrecognised error";

fn to_cause(r: &ErrorRule, excerpt: &str) -> MatchedCause {
    MatchedCause {
        rule_id: r.id.into(),
        outcome: r.outcome,
        cause: r.cause.into(),
        fixes: r.fixes.iter().map(|s| s.to_string()).collect(),
        excerpt: excerpt.chars().take(600).collect(),
    }
}

/// Find the highest-priority rule matching any of the lines.
pub fn match_lines<'a>(lines: impl IntoIterator<Item = &'a str> + Clone) -> Option<MatchedCause> {
    for r in RULES.iter() {
        if let Some(l) = lines.clone().into_iter().find(|l| r.pattern.is_match(l)) {
            return Some(to_cause(r, l));
        }
    }
    None
}

pub fn match_warnings<'a>(lines: impl IntoIterator<Item = &'a str> + Clone) -> Vec<MatchedCause> {
    WARNING_RULES
        .iter()
        .filter_map(|r| {
            lines
                .clone()
                .into_iter()
                .find(|l| r.pattern.is_match(l))
                .map(|l| to_cause(r, l))
        })
        .collect()
}

pub fn unrecognised(excerpt: &str) -> MatchedCause {
    MatchedCause {
        rule_id: "unrecognised".into(),
        outcome: Outcome::EngineError,
        cause: UNRECOGNISED.into(),
        fixes: vec!["Open the log for the full output and retry".into()],
        excerpt: excerpt.chars().take(600).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::events::fixture;

    fn m(name: &str) -> MatchedCause {
        let text = fixture(name);
        match_lines(text.lines()).unwrap_or_else(|| panic!("no rule matched {name}"))
    }

    #[test]
    fn captured_fixtures_map_to_rules() {
        assert_eq!(m("toomany.log").rule_id, "safety_too_many_deletes");
        assert_eq!(m("safety.log").rule_id, "safety_empty_listing");
        assert_eq!(m("needsresync.log").rule_id, BASELINE_MISSING);
        assert_eq!(m("filt.log").rule_id, BASELINE_MISSING);
        // The closing line alone is not a cause (sync::classify).
        assert!(match_lines(["Bisync aborted. Must run --resync to recover."]).is_none());
        assert_eq!(m("cfgerr.log").rule_id, "config_missing_section");
        assert_eq!(m("notfound.log").rule_id, "config_not_found");
        let off = m("off.log");
        assert_eq!(off.rule_id, "network");
        assert_eq!(off.cause, "Network unreachable");
        assert_eq!(off.fixes, vec!["Check your internet connection and retry"]);
        let auth = m("drvauth.log");
        assert_eq!(auth.outcome, Outcome::AuthError);
        assert!(auth.excerpt.contains("invalid_grant"));
    }

    #[test]
    fn synthetic_provider_errors() {
        let sa = m("synthetic-sa-quota.log");
        assert_eq!(sa.rule_id, "sa_no_quota");
        assert_eq!(
            sa.cause,
            "This Service Account has no storage quota and cannot save files in My Drive"
        );
        assert_eq!(
            sa.fixes,
            vec!["Use a Shared Drive", "Use Google Drive user login instead"]
        );
        let q = m("synthetic-user-quota.log");
        assert_eq!(
            (q.rule_id.as_str(), q.cause.as_str()),
            ("quota", "Storage quota exceeded")
        );
        assert_eq!(
            m("synthetic-dropbox-space.log").outcome,
            Outcome::QuotaExceeded
        );
        assert_eq!(m("synthetic-drive-401.log").outcome, Outcome::AuthError);
        assert_eq!(m("synthetic-sa-badkey.log").rule_id, "auth_sa_key");
        assert_eq!(m("synthetic-rate-limit.log").rule_id, "rate_limit");
        assert_eq!(m("synthetic-port.log").rule_id, "auth_port_in_use");
        let mfa = m("synthetic-mega-2fa.log");
        assert_eq!(
            (mfa.rule_id.as_str(), mfa.outcome),
            ("mega_2fa", Outcome::AuthError)
        );
        assert!(mfa.cause.contains("blocks unattended sync"));
        assert_eq!(m("synthetic-mega-login.log").rule_id, "mega_login");
        let dup = fixture("synthetic-duplicate.log");
        assert_eq!(match_warnings(dup.lines())[0].rule_id, "drive_duplicates");
    }

    #[test]
    fn every_rule_has_a_fix_and_unknown_is_unrecognised() {
        for r in RULES.iter().chain(WARNING_RULES.iter()) {
            assert!(!r.fixes.is_empty(), "{} has no fix", r.id);
        }
        assert!(!file_failed("a.md", "").fixes.is_empty() && !baseline_lost("").fixes.is_empty());
        assert!(match_lines(["something odd happened"]).is_none());
        assert_eq!(unrecognised("x").cause, "Unrecognised error");
    }
}
