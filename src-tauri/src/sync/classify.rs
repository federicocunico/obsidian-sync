//! Outcome classification: a pure function of exit status, parsed output and the post-run scan
//! (design D7).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::accumulator::{Accumulator, Conflict, DirectionCounts, FailedFile};
use crate::rclone::errors::{self, MatchedCause};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Success,
    SuccessWithConflicts,
    NeedsResync,
    SafetyStop,
    AuthError,
    QuotaExceeded,
    TransientError,
    ConfigError,
    Cancelled,
    EngineError,
}

impl Outcome {
    pub fn is_success(self) -> bool {
        matches!(self, Outcome::Success | Outcome::SuccessWithConflicts)
    }
    /// Outcomes that pause automatic syncing (design D7 table).
    pub fn pauses(self) -> Option<crate::config::PauseReason> {
        use crate::config::PauseReason as P;
        match self {
            Outcome::NeedsResync => Some(P::NeedsResync),
            Outcome::SafetyStop => Some(P::SafetyStop),
            Outcome::AuthError => Some(P::AuthError),
            Outcome::ConfigError => Some(P::ConfigError),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Success => "Success",
            Outcome::SuccessWithConflicts => "Success with conflicts",
            Outcome::NeedsResync => "Resync required",
            Outcome::SafetyStop => "Safety stop: too many deletions",
            Outcome::AuthError => "Authentication failed",
            Outcome::QuotaExceeded => "Storage quota exceeded",
            Outcome::TransientError => "Temporary failure",
            Outcome::ConfigError => "Configuration problem",
            Outcome::Cancelled => "Cancelled",
            Outcome::EngineError => "Sync engine error",
        }
    }
}

/// How the process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Termination {
    Exited(i32),
    /// Killed by our cancel or quit.
    Cancelled,
    /// Killed by the stall watchdog.
    Stalled,
    /// Could not be started (binary missing, spawn error).
    SpawnFailed,
    /// Terminated by a signal we did not send.
    Signalled,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostScan {
    /// `*.conflictN.*` files with mtime ≥ run start.
    pub new_conflict_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedDeletions {
    /// "local" (Path1) or "remote" (Path2).
    pub side: String,
    pub count: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub outcome: Outcome,
    pub cause: Option<MatchedCause>,
    pub warnings: Vec<MatchedCause>,
    pub blocked: Option<BlockedDeletions>,
}

static TOO_MANY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"too many deletes \(>\d+%, (\d+) of (\d+)\) on (Path[12])").unwrap()
});
static EMPTY_SIDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)empty current (Path[12]) listing").unwrap());

fn side_name(p: &str) -> String {
    if p == "Path1" { "local" } else { "remote" }.into()
}

fn blocked(acc: &Accumulator) -> Option<BlockedDeletions> {
    for e in &acc.errors {
        if let Some(c) = TOO_MANY.captures(e) {
            return Some(BlockedDeletions {
                side: side_name(&c[3]),
                count: c[1].parse().unwrap_or(0),
                total: c[2].parse().unwrap_or(0),
            });
        }
        if let Some(c) = EMPTY_SIDE.captures(e) {
            return Some(BlockedDeletions {
                side: side_name(&c[1]),
                count: acc.stats.total_checks.max(acc.stats.checks),
                total: acc.stats.total_checks.max(acc.stats.checks),
            });
        }
    }
    None
}

fn excerpt(acc: &Accumulator) -> String {
    let lines = acc.diagnostic_lines();
    let n = lines.len();
    lines[n.saturating_sub(5)..].join("\n")
}

/// Why a run that lost its baseline stopped (sync-engine spec: underlying cause). Only the
/// critical error is matched: other error lines may be about files that a retry fixed.
fn lost_baseline_cause(acc: &Accumulator) -> MatchedCause {
    let Some(critical) = &acc.critical else {
        return errors::baseline_lost(&excerpt(acc));
    };
    let text = critical.text.as_str();
    let Some(file) = &critical.file else {
        return errors::match_lines([text]).unwrap_or_else(|| errors::baseline_lost(text));
    };
    let reason = without_path(file, text);
    match account_problem(&reason) {
        Some(m) => MatchedCause {
            excerpt: text.chars().take(600).collect(),
            ..m
        },
        _ if reason.contains("disallowed_name") => errors::name_refused(file, text),
        _ => errors::file_failed(file, text),
    }
}

/// An error message without the path of the file it is about, which must not match a rule. A
/// very short name cannot, and removing it could break up the words around it.
fn without_path(file: &str, text: &str) -> String {
    if file.len() < 5 {
        text.to_string()
    } else {
        text.replace(file, "").replace(&file.replace('/', "\\"), "")
    }
}

/// Network, quota or login: not the file's fault. The other rules do not count for an error
/// about a file: "not found" is the file, not the vault's folder.
fn account_problem(reason: &str) -> Option<MatchedCause> {
    errors::match_lines([reason]).filter(|m| {
        matches!(
            m.outcome,
            Outcome::QuotaExceeded | Outcome::AuthError | Outcome::TransientError
        )
    })
}

/// Whether the file itself cannot be synced, so that later runs should leave it out.
pub fn file_is_the_problem(f: &FailedFile) -> bool {
    account_problem(&without_path(&f.path, &f.error)).is_none()
}

pub fn classify(term: Termination, acc: &Accumulator, scan: &PostScan) -> Classification {
    let lines = acc.rule_lines();
    let warnings = errors::match_warnings(acc.warning_rule_lines());
    let mk = |outcome, cause| Classification {
        outcome,
        cause,
        warnings: warnings.clone(),
        blocked: None,
    };
    // 1. Our own cancel or quit.
    if term == Termination::Cancelled {
        return mk(Outcome::Cancelled, None);
    }
    // 2. Watchdog stall kill.
    if term == Termination::Stalled {
        return mk(
            Outcome::TransientError,
            Some(MatchedCause {
                rule_id: "stalled".into(),
                outcome: Outcome::TransientError,
                cause: "The sync made no progress for 30 minutes and was stopped".into(),
                fixes: vec!["Check your connection; the next run recovers automatically".into()],
                excerpt: excerpt(acc),
            }),
        );
    }
    if term == Termination::SpawnFailed {
        return mk(
            Outcome::EngineError,
            Some(MatchedCause {
                rule_id: "engine_missing".into(),
                outcome: Outcome::EngineError,
                cause: crate::rclone::runner::ENGINE_MISSING.into(),
                fixes: vec!["Reinstall the application".into()],
                excerpt: excerpt(acc),
            }),
        );
    }
    let exit_ok = term == Termination::Exited(0);
    // 3–8. Rule table (only consulted when the run failed: rclone logs error-level lines such as
    // "md5 differ" during successful conflict handling).
    if !exit_ok {
        let cause = if acc.baseline_lost {
            Some(lost_baseline_cause(acc))
        } else {
            errors::match_lines(lines.iter().copied())
        };
        if let Some(m) = cause {
            let mut c = mk(m.outcome, Some(m));
            if c.outcome == Outcome::SafetyStop {
                c.blocked = blocked(acc);
            }
            return c;
        }
        // 9. Non-zero exit with no rule match.
        return mk(
            Outcome::EngineError,
            Some(errors::unrecognised(&excerpt(acc))),
        );
    }
    // 10. Conflicts.
    if !acc.real_conflicts().is_empty() || !scan.new_conflict_files.is_empty() {
        return mk(Outcome::SuccessWithConflicts, None);
    }
    // 11.
    mk(Outcome::Success, None)
}

/// What is recorded per run (`runs/index.json`, `state.json`, UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSummary {
    pub id: String,
    pub kind: String,
    /// RFC 3339.
    pub started_at: String,
    pub duration_ms: u64,
    pub outcome: Outcome,
    #[serde(default)]
    pub cause: Option<MatchedCause>,
    #[serde(default)]
    pub warnings: Vec<MatchedCause>,
    #[serde(default)]
    pub blocked: Option<BlockedDeletions>,
    #[serde(default)]
    pub uploads: u64,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub conflicts: Vec<Conflict>,
    #[serde(default)]
    pub hazards: Vec<crate::sync::preflight::Hazard>,
    #[serde(default)]
    pub preview: Option<Preview>,
    /// File name inside `runs/`.
    pub log_file: String,
    /// Files this sync gave up on for the first time (their reason is in `hazards`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub newly_skipped: Vec<String>,
    /// The vault the run belongs to (run history retention); none for account validation
    /// and for runs recorded before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
}

/// Dry-run preview counts (onboarding spec: initial resync preview).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub uploads: DirectionCounts,
    pub downloads: DirectionCounts,
    pub unchanged: u64,
    pub local_files: u64,
    pub both_sides_non_empty: bool,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_network_error_is_not_the_files_fault() {
        let blame = |path: &str, error: &str| {
            super::file_is_the_problem(&super::FailedFile {
                path: path.into(),
                error: error.into(),
            })
        };
        assert!(!blame(
            "a.md",
            "dial tcp: lookup api.dropboxapi.com: no such host"
        ));
        assert!(blame("a.md", "open /v/a.md: permission denied"));
        assert!(blame(
            "Error 401 notes.md",
            "open /v/Error 401 notes.md: permission denied"
        ));
        assert!(blame("gone.md", "object not found"));
    }

    use super::*;
    use crate::rclone::events::{fixture, parse};

    fn acc(name: &str) -> Accumulator {
        let mut a = Accumulator::default();
        for l in fixture(name).lines() {
            a.push(&parse(l));
        }
        a
    }

    fn c(name: &str, term: Termination) -> Classification {
        classify(term, &acc(name), &PostScan::default())
    }

    #[test]
    fn success_and_conflicts() {
        assert_eq!(
            c("clean.log", Termination::Exited(0)).outcome,
            Outcome::Success
        );
        assert_eq!(
            c("resync.log", Termination::Exited(0)).outcome,
            Outcome::Success
        );
        assert_eq!(
            c("conflict.log", Termination::Exited(0)).outcome,
            Outcome::SuccessWithConflicts
        );
        // Post-run scan alone also flags conflicts.
        let scan = PostScan {
            new_conflict_files: vec!["a.conflict1.md".into()],
        };
        assert_eq!(
            classify(Termination::Exited(0), &acc("clean.log"), &scan).outcome,
            Outcome::SuccessWithConflicts
        );
    }

    /// One JSON log line as rclone writes it.
    fn line(level: &str, object: Option<&str>, msg: &str) -> String {
        let mut v = serde_json::json!({"time": "t", "level": level, "msg": msg, "source": "s"});
        if let Some(o) = object {
            v["object"] = o.into();
        }
        v.to_string()
    }

    #[test]
    fn failure_rules_ignore_file_names() {
        // A conflict check logs "md5 differ" at error level on a note whose name looks like an
        // auth or config error; the run then fails on the network.
        let mut a = Accumulator::default();
        for l in [
            line("error", Some("Error 401 notes.md"), "md5 differ"),
            line("error", Some("Directory not found.md"), "md5 differ"),
            line(
                "error",
                None,
                "Failed to bisync: dial tcp: lookup api.dropboxapi.com: no such host",
            ),
        ] {
            a.push(&parse(&l));
        }
        let r = classify(Termination::Exited(1), &a, &PostScan::default());
        assert_eq!(r.outcome, Outcome::TransientError, "{:?}", r.cause);
    }

    /// A failed run that ends as bisync does when applying changes fails.
    fn lost(file: Option<&str>, reason: &str) -> Classification {
        let mut a = Accumulator::default();
        if let Some(f) = file {
            // An earlier file whose error an internal retry fixed must not matter.
            let other = "Failed to copy: dial tcp: no such host";
            a.push(&parse(&line("error", Some("other.md"), other)));
            let msg = format!("Failed to copy: {reason}");
            a.push(&parse(&line("error", Some(f), &msg)));
        }
        for m in [
            format!("Bisync critical error: {reason}"),
            "Bisync aborted. Must run --resync to recover.".into(),
        ] {
            a.push(&parse(&line("error", None, &m)));
        }
        classify(Termination::Exited(7), &a, &PostScan::default())
    }

    fn id(c: &Classification) -> (Outcome, &str) {
        (c.outcome, c.cause.as_ref().unwrap().rule_id.as_str())
    }

    #[test]
    fn a_file_that_fails_is_named() {
        // Captured: a note without read permission.
        let r = c("filefail.log", Termination::Exited(7));
        assert_eq!(id(&r), (Outcome::NeedsResync, "file_failed"));
        let cause = r.cause.unwrap();
        assert_eq!(cause.cause, "Could not sync \"Daily/locked.md\"");
        assert!(cause.excerpt.ends_with("permission denied"), "{cause:?}");

        for (file, reason) in [
            ("Error 401 notes.md", "open /v/Error 401 notes.md: permission denied"),
            (
                "Error 401/a.md",
                "open C:\\v\\Error 401\\a.md: The process cannot access the file because it is being used by another process.",
            ),
            // The file is gone, not the vault's folder.
            ("a.md", "path/not_found/.."),
            ("a.md", "object not found"),
        ] {
            let r = lost(Some(file), reason);
            assert_eq!(id(&r), (Outcome::NeedsResync, "file_failed"), "{reason}");
            assert_eq!(r.cause.unwrap().excerpt, reason);
        }
    }

    #[test]
    fn a_name_the_provider_refuses_is_explained() {
        // From a user's run: Word was open, and Dropbox refuses the name of its lock file.
        let r = c("dropbox-name.log", Termination::Exited(7));
        assert_eq!(id(&r), (Outcome::NeedsResync, "name_refused"));
        let cause = r.cause.unwrap();
        assert!(cause.cause.contains("\"Daily/~$report.docx\""), "{cause:?}");
        assert!(cause.excerpt.ends_with("path/disallowed_name"));
        assert!(cause.fixes[0].starts_with("Rename"));
        // The name alone does not make it a refused name.
        let r = lost(
            Some("disallowed_name.md"),
            "open /v/disallowed_name.md: denied",
        );
        assert_eq!(id(&r), (Outcome::NeedsResync, "file_failed"));
    }

    #[test]
    fn account_problems_during_transfers_keep_their_outcome() {
        for (reason, outcome, rule) in [
            (
                "Put \"https://content.dropboxapi.com/a.md\": dial tcp: no such host",
                Outcome::TransientError,
                "network",
            ),
            (
                "upload failed: path/insufficient_space/..",
                Outcome::QuotaExceeded,
                "quota",
            ),
            (
                "too_many_requests/..",
                Outcome::TransientError,
                "rate_limit",
            ),
            ("invalid_access_token/..", Outcome::AuthError, "auth"),
        ] {
            for file in ["a.md", "Daily/today.md", "n"] {
                assert_eq!(id(&lost(Some(file), reason)), (outcome, rule), "{file}");
            }
        }
    }

    #[test]
    fn failed_resync_and_unknown_reasons() {
        // A resync ends with the same closing line whatever stopped it, listing included.
        let r = lost(None, "couldn't fetch token: invalid_grant");
        assert_eq!(id(&r), (Outcome::AuthError, "auth"));
        let r = lost(None, "directory not found");
        assert_eq!(id(&r), (Outcome::ConfigError, "config_not_found"));
        // An empty side during a resync is still a safety stop.
        let r = lost(None, "empty current Path1 listing: x.lst");
        assert_eq!(id(&r), (Outcome::SafetyStop, "safety_empty_listing"));
        let r = lost(
            None,
            "path1 and path2 are out of sync, run --resync to recover",
        );
        assert_eq!(id(&r), (Outcome::NeedsResync, "needs_resync"));
        assert!(r.cause.unwrap().excerpt.contains("out of sync"));
    }

    #[test]
    fn a_remote_that_cannot_be_listed_is_not_a_file() {
        let mut a = Accumulator::default();
        let reason = "couldn't list files: dial tcp 127.0.0.1:1: connect: connection refused";
        let mut v: serde_json::Value = serde_json::from_str(&line(
            "error",
            Some("Dropbox root 'Obsidian/Vault'"),
            &format!("error reading source root directory: {reason}"),
        ))
        .unwrap();
        v["objectType"] = "*dropbox.Fs".into();
        a.push(&parse(&v.to_string()));
        a.push(&parse(&line(
            "error",
            None,
            &format!("Bisync critical error: {reason}"),
        )));
        assert_eq!(a.critical.unwrap().file, None);
    }

    #[test]
    fn notices_feed_warning_rules_only() {
        let r = c("synthetic-duplicate.log", Termination::Exited(0));
        assert_eq!(r.outcome, Outcome::Success);
        let dup = r.warnings.iter().find(|w| w.rule_id == "drive_duplicates");
        assert!(
            dup.is_some_and(|w| w.excerpt.contains("Daily/2026-11-29.md")),
            "{:?}",
            r.warnings
        );
        for f in ["clean.log", "conflict.log", "conflict-remote.log"] {
            assert_eq!(c(f, Termination::Exited(0)).warnings, vec![], "{f}");
        }
    }

    #[test]
    fn all_files_changed_is_a_safety_stop() {
        // Captured: every file of a two-note vault edited on Path1 (exit 1).
        let r = c("allchanged.log", Termination::Exited(1));
        assert_eq!(r.outcome, Outcome::SafetyStop);
        assert_eq!(r.cause.unwrap().rule_id, "all_files_changed");
        assert_eq!(r.blocked, None);
    }

    #[test]
    fn failures() {
        let s = c("toomany.log", Termination::Exited(1));
        assert_eq!(s.outcome, Outcome::SafetyStop);
        assert_eq!(
            s.blocked,
            Some(BlockedDeletions {
                side: "local".into(),
                count: 15,
                total: 22
            })
        );
        let e = c("safety.log", Termination::Exited(7));
        assert_eq!(e.outcome, Outcome::SafetyStop);
        assert_eq!(e.blocked.unwrap().side, "local");
        assert_eq!(
            c("needsresync.log", Termination::Exited(7)).outcome,
            Outcome::NeedsResync
        );
        assert_eq!(
            c("filt.log", Termination::Exited(7)).outcome,
            Outcome::NeedsResync
        );
        assert_eq!(
            c("drvauth.log", Termination::Exited(1)).outcome,
            Outcome::AuthError
        );
        assert_eq!(
            c("synthetic-user-quota.log", Termination::Exited(1)).outcome,
            Outcome::QuotaExceeded
        );
        assert_eq!(
            c("off.log", Termination::Exited(1)).outcome,
            Outcome::TransientError
        );
        assert_eq!(
            c("cfgerr.log", Termination::Exited(1)).outcome,
            Outcome::ConfigError
        );
        assert_eq!(
            c("clean.log", Termination::Cancelled).outcome,
            Outcome::Cancelled
        );
        assert_eq!(
            c("clean.log", Termination::Stalled).outcome,
            Outcome::TransientError
        );
        let eng = c("clean.log", Termination::Exited(2));
        assert_eq!(eng.outcome, Outcome::EngineError);
        assert_eq!(eng.cause.unwrap().cause, "Unrecognised error");
        let missing = c("clean.log", Termination::SpawnFailed);
        assert_eq!(missing.outcome, Outcome::EngineError);
        assert_eq!(
            missing.cause.unwrap().cause,
            "Sync engine missing — reinstall the application"
        );
    }

    #[test]
    fn pause_table() {
        use crate::config::PauseReason as P;
        assert_eq!(Outcome::NeedsResync.pauses(), Some(P::NeedsResync));
        assert_eq!(Outcome::SafetyStop.pauses(), Some(P::SafetyStop));
        assert_eq!(Outcome::AuthError.pauses(), Some(P::AuthError));
        assert_eq!(Outcome::ConfigError.pauses(), Some(P::ConfigError));
        for o in [
            Outcome::Success,
            Outcome::SuccessWithConflicts,
            Outcome::QuotaExceeded,
            Outcome::TransientError,
            Outcome::Cancelled,
            Outcome::EngineError,
        ] {
            assert_eq!(o.pauses(), None, "{o:?}");
        }
    }
}
