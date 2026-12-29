//! Notification policy (tray-ui spec: system notifications). Pure, so it is unit-tested; the
//! app layer delivers the result through tauri-plugin-notification.

use crate::sync::classify::{Outcome, RunSummary};
use crate::sync::coordinator::{Job, SyncKind, TRANSIENT_NOTIFY_AT};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// UI route opened when the user acts on it (e.g. `#/recovery`).
    pub route: &'static str,
}

/// "Sync conflicts" notification listing the run's conflicts, if it has any.
fn conflicts(s: &RunSummary, vault: &str) -> Option<Notification> {
    if s.conflicts.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = s.conflicts.iter().map(|c| c.path.as_str()).collect();
    let more = names.len().saturating_sub(5);
    names.truncate(5);
    let mut body = format!("Both versions were kept: {}", names.join(", "));
    if more > 0 {
        body.push_str(&format!(" and {more} more"));
    }
    Some(Notification {
        title: format!("{vault}: Sync conflicts"),
        body,
        route: "#/vault",
    })
}

/// Every notification for a finished run: its outcome's, plus a conflict notification when a
/// run that failed or was cancelled had already created conflict copies (conflict-tracking
/// spec: conflicts from a failed run are kept and notified, even when the failure is not).
pub fn all_for_run(
    job: &Job,
    s: &RunSummary,
    consecutive_transient: u32,
    vault: &str,
    account: &str,
) -> Vec<Notification> {
    let mut v = Vec::new();
    let real_run = !matches!(job, Job::Preview { .. } | Job::Validate(_) | Job::List(_));
    if real_run && !s.outcome.is_success() {
        v.extend(conflicts(s, vault));
    }
    v.extend(for_run(job, s, consecutive_transient, vault, account));
    if real_run && s.outcome.is_success() {
        v.extend(skipped(s, vault));
    }
    v
}

/// Files a sync gave up on: told once, because everything else goes on syncing.
fn skipped(s: &RunSummary, vault: &str) -> Option<Notification> {
    let first = s.newly_skipped.first()?;
    let n = s.newly_skipped.len();
    let what = match n {
        1 => format!("\"{first}\" was left out"),
        _ => format!("\"{first}\" and {} more were left out", n - 1),
    };
    Some(Notification {
        title: format!(
            "{vault}: {n} {} not synced",
            if n == 1 { "file" } else { "files" }
        ),
        body: format!("{what}. Everything else is synced."),
        route: "#/vault",
    })
}

/// Notification for a finished run of vault `vault` (its name), if any. Titles name the vault
/// so several vaults stay distinguishable (vault-library spec).
pub fn for_run(
    job: &Job,
    s: &RunSummary,
    consecutive_transient: u32,
    vault: &str,
    account: &str,
) -> Option<Notification> {
    if matches!(job, Job::Preview { .. } | Job::Validate(_) | Job::List(_)) {
        return None;
    }
    let cause = s
        .cause
        .as_ref()
        .map(|c| c.cause.clone())
        .unwrap_or_else(|| s.outcome.label().to_string());
    let n = |title: &str, body: String, route| {
        Some(Notification {
            title: format!("{vault}: {title}"),
            body,
            route,
        })
    };
    let is_final = matches!(job, Job::Sync(_, SyncKind::Final));
    match s.outcome {
        Outcome::Success | Outcome::Cancelled => None,
        Outcome::SuccessWithConflicts => conflicts(s, vault),
        Outcome::NeedsResync => n("Sync paused — action required", cause, "#/recovery"),
        Outcome::SafetyStop
            if s.cause
                .as_ref()
                .is_some_and(|c| c.rule_id == "all_files_changed") =>
        {
            n(
                "Safety stop: every file changed",
                "Nothing was synced. Review before continuing.".into(),
                "#/recovery",
            )
        }
        Outcome::SafetyStop => n(
            "Safety stop: too many deletions",
            "No files were deleted. Review before continuing.".into(),
            "#/recovery",
        ),
        Outcome::AuthError => n(
            "Account needs a new login",
            format!("{account}: {cause}"),
            "#/recovery",
        ),
        Outcome::QuotaExceeded => n("Storage full", format!("{account}: {cause}"), "#/recovery"),
        Outcome::ConfigError => n("Sync configuration problem", cause, "#/recovery"),
        Outcome::TransientError if is_final => n(
            "Local changes not yet uploaded",
            format!("{cause}. The sync is retried every interval."),
            "#/status",
        ),
        Outcome::TransientError if consecutive_transient == TRANSIENT_NOTIFY_AT => n(
            "Sync keeps failing",
            format!("{cause} ({consecutive_transient} attempts in a row)"),
            "#/logs",
        ),
        Outcome::TransientError => None,
        Outcome::EngineError if is_final => n("Local changes not yet uploaded", cause, "#/logs"),
        Outcome::EngineError => n("Sync failed", cause, "#/logs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::accumulator::Conflict;

    fn s(o: Outcome) -> RunSummary {
        RunSummary {
            id: "i".into(),
            kind: "periodic".into(),
            started_at: "t".into(),
            duration_ms: 0,
            outcome: o,
            cause: None,
            warnings: vec![],
            blocked: None,
            uploads: 0,
            downloads: 0,
            bytes: 0,
            conflicts: vec![],
            hazards: vec![],
            preview: None,
            log_file: "l".into(),
            newly_skipped: vec![],
            vault: None,
        }
    }
    fn p() -> Job {
        Job::Sync("v".into(), SyncKind::Periodic)
    }

    #[test]
    fn no_noise_on_success() {
        for _ in 0..10 {
            assert_eq!(for_run(&p(), &s(Outcome::Success), 0, "Lavoro", "a"), None);
        }
    }

    #[test]
    fn conflicts_of_a_failed_run_are_notified() {
        let mut r = s(Outcome::TransientError);
        r.conflicts = vec![crate::sync::accumulator::Conflict {
            path: "Note.md".into(),
            copies: vec!["Note.conflict1.md".into()],
        }];
        // A first transient failure alone is silent; its conflicts are not.
        let v = all_for_run(&p(), &r, 1, "Lavoro", "a");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "Lavoro: Sync conflicts");
        assert_eq!(v[0].route, "#/vault");
        // A success with conflicts gives exactly one conflict notification.
        r.outcome = Outcome::SuccessWithConflicts;
        assert_eq!(all_for_run(&p(), &r, 0, "Lavoro", "a").len(), 1);
        // Previews never notify.
        let pv = Job::Preview {
            vault: "v".into(),
            resync: true,
        };
        r.outcome = Outcome::TransientError;
        assert!(all_for_run(&pv, &r, 0, "Lavoro", "a").is_empty());
    }

    #[test]
    fn skipped_files_are_told_once() {
        let mut r = s(Outcome::Success);
        r.newly_skipped = vec!["Daily/a.md".into()];
        let v = all_for_run(&p(), &r, 0, "Lavoro", "a");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "Lavoro: 1 file not synced");
        assert!(v[0].body.contains("\"Daily/a.md\""));
        assert_eq!(v[0].route, "#/vault");
        r.newly_skipped.push("b.md".into());
        let v = all_for_run(&p(), &r, 0, "Lavoro", "a");
        assert!(v[0].body.contains("and 1 more"), "{}", v[0].body);
        // Later syncs still leave it out, silently.
        r.newly_skipped.clear();
        assert!(all_for_run(&p(), &r, 0, "Lavoro", "a").is_empty());
    }

    #[test]
    fn all_files_changed_has_its_own_text() {
        let mut r = s(Outcome::SafetyStop);
        r.cause = Some(crate::rclone::errors::MatchedCause {
            rule_id: "all_files_changed".into(),
            outcome: Outcome::SafetyStop,
            cause: "c".into(),
            fixes: vec![],
            excerpt: String::new(),
        });
        let n = for_run(&p(), &r, 0, "Lavoro", "a").unwrap();
        assert_eq!(n.title, "Lavoro: Safety stop: every file changed");
        assert_eq!(n.route, "#/recovery");
    }

    #[test]
    fn listed_outcomes_notify_and_route() {
        for (o, route) in [
            (Outcome::NeedsResync, "#/recovery"),
            (Outcome::SafetyStop, "#/recovery"),
            (Outcome::AuthError, "#/recovery"),
            (Outcome::QuotaExceeded, "#/recovery"),
            (Outcome::ConfigError, "#/recovery"),
        ] {
            assert_eq!(
                for_run(&p(), &s(o), 0, "Lavoro", "Work").unwrap().route,
                route,
                "{o:?}"
            );
        }
        assert!(
            for_run(&p(), &s(Outcome::QuotaExceeded), 0, "Lavoro", "Work Drive")
                .unwrap()
                .body
                .contains("Work Drive")
        );
    }

    #[test]
    fn conflicts_list_files() {
        let mut r = s(Outcome::SuccessWithConflicts);
        r.conflicts = vec![Conflict {
            path: "Daily/2026-11-29.md".into(),
            copies: vec![],
        }];
        assert!(for_run(&p(), &r, 0, "Lavoro", "a")
            .unwrap()
            .body
            .contains("Daily/2026-11-29.md"));
    }

    #[test]
    fn transient_only_at_third_and_failed_final() {
        assert_eq!(
            for_run(&p(), &s(Outcome::TransientError), 1, "Lavoro", "a"),
            None
        );
        assert_eq!(
            for_run(&p(), &s(Outcome::TransientError), 2, "Lavoro", "a"),
            None
        );
        assert!(for_run(&p(), &s(Outcome::TransientError), 3, "Lavoro", "a").is_some());
        assert_eq!(
            for_run(&p(), &s(Outcome::TransientError), 4, "Lavoro", "a"),
            None
        );
        let f = for_run(
            &Job::Sync("v".into(), SyncKind::Final),
            &s(Outcome::TransientError),
            1,
            "Lavoro",
            "a",
        )
        .unwrap();
        assert_eq!(f.title, "Lavoro: Local changes not yet uploaded");
    }

    #[test]
    fn previews_never_notify() {
        assert_eq!(
            for_run(
                &Job::Preview {
                    vault: "v".into(),
                    resync: true
                },
                &s(Outcome::NeedsResync),
                0,
                "Lavoro",
                "a"
            ),
            None
        );
    }
}
