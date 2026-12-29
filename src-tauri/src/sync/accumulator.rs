//! Per-run accumulation of parsed rclone events (design D7). All collections are bounded.

use serde::{Deserialize, Serialize};

use crate::rclone::events::{Level, RcloneEvent, Stats};

pub const MAX_MESSAGES: usize = 500;
pub const MAX_NAMES: usize = 1000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Starting,
    Listing,
    Transferring,
    Finalizing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// Path1 (local vault) → Path2 (remote).
    Upload,
    /// Path2 (remote) → Path1 (local vault).
    Download,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectionCounts {
    pub copies: u64,
    pub deletes: u64,
    /// Object names (relative), capped at [`MAX_NAMES`].
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub path: String,
    pub copies: Vec<String>,
}

/// The error bisync gives as the reason it stopped ("Bisync critical error: …").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriticalError {
    pub text: String,
    /// Vault-relative path of the file the error is about, when it is about one.
    pub file: Option<String>,
}

/// A file that could not be copied, and rclone's message about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedFile {
    /// Vault-relative.
    pub path: String,
    pub error: String,
}

impl FailedFile {
    /// Dropbox: the name is not allowed, whatever the content.
    pub fn name_refused(&self) -> bool {
        self.error.contains("disallowed_name")
    }
}

const COPY_FAILED: &str = "Failed to copy: ";

#[derive(Debug, Clone, Default)]
pub struct Accumulator {
    pub stats: Stats,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub errors_dropped: u64,
    /// `errors` / `warnings` without the object (file name) in front: rules match these, so a
    /// note named like an error message cannot change the outcome.
    pub error_msgs: Vec<String>,
    pub warning_msgs: Vec<String>,
    /// Notice-level lines (`"{object}: {msg}"`) other than bisync's per-file item lines (e.g.
    /// Drive's "Duplicate object found"). Only warning rules see them: a notice never turns a run
    /// into a failure.
    pub notices: Vec<String>,
    pub conflicts: Vec<Conflict>,
    pub phase: Phase,
    pub uploads: DirectionCounts,
    pub downloads: DirectionCounts,
    /// Lines that are not JSON (e.g. emitted before the logger initialises).
    pub raw: Vec<String>,
    pub success_marker: bool,
    /// Why bisync stopped. Kept apart from `errors`, which drops the newest lines when full.
    pub critical: Option<CriticalError>,
    /// The run discarded its baseline ("Must run --resync to recover"). The next normal sync can
    /// still recover it from bisync's backup listings (`--recover`).
    pub baseline_lost: bool,
    /// Latest error of each object, bounded: finds the file of the critical error.
    object_errors: Vec<(String, String)>,
    direction: Option<Direction>,
}

const CRITICAL_PREFIX: &str = "Bisync critical error: ";
const BASELINE_LOST: &str = "Bisync aborted. Must run --resync";

fn push_bounded(v: &mut Vec<String>, s: String, dropped: &mut u64) {
    if v.len() < MAX_MESSAGES {
        v.push(s);
    } else {
        *dropped += 1;
    }
}

/// `"- Path1    Renaming Path1 copy   - p1/n3.conflict1.md"` → `("Renaming Path1 copy", "p1/n3.conflict1.md")`.
fn bisync_item(msg: &str) -> Option<(&str, &str)> {
    let rest = msg.strip_prefix("- ")?;
    // bisync prints `- %-9s%-35s - <path>`: neither the side nor the action contains " - ", so
    // the path is everything after the first separator, even when it contains " - " itself.
    let (head, tail) = rest.split_once(" - ")?;
    let head = head.trim();
    let action = head
        .strip_prefix("Path1")
        .or_else(|| head.strip_prefix("Path2"))
        .or_else(|| head.strip_prefix("WARNING"))
        .unwrap_or(head)
        .trim();
    Some((action, tail.trim()))
}

/// Vault-relative path of a conflict copy of `original`. bisync logs copies with the side's root
/// in front ("/Users/me/Vault/sub/n.conflict1.md", "remote:Obsidian/Vault/sub/n.conflict2.md"),
/// and a copy is always renamed in place, next to `original`: its folder plus the copy's name.
fn copy_path(original: &str, logged: &str) -> String {
    let name = logged.rsplit(['/', '\\']).next().unwrap_or(logged);
    match original.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{name}"),
        None => name.to_string(),
    }
}

impl Accumulator {
    pub fn push(&mut self, ev: &RcloneEvent) {
        match ev {
            RcloneEvent::Stats(s) => self.stats = s.clone(),
            RcloneEvent::Raw(l) => {
                if !l.trim().is_empty() {
                    let mut d = 0;
                    push_bounded(&mut self.raw, l.clone(), &mut d);
                }
            }
            RcloneEvent::Log {
                level,
                msg,
                object,
                root,
                skipped,
                ..
            } => {
                if *level >= Level::Error {
                    self.note_failure(msg, object.as_deref(), *root);
                }
                self.push_log(*level, msg, object.as_deref(), skipped.as_deref())
            }
        }
    }

    fn push_log(&mut self, level: Level, msg: &str, object: Option<&str>, skipped: Option<&str>) {
        let line = match object {
            Some(o) => format!("{o}: {msg}"),
            None => msg.to_string(),
        };
        let mut d = 0;
        match level {
            Level::Error | Level::Critical | Level::Fatal => {
                push_bounded(&mut self.errors, line.clone(), &mut self.errors_dropped);
                push_bounded(&mut self.error_msgs, msg.to_string(), &mut d);
            }
            Level::Warning => {
                push_bounded(&mut self.warnings, line.clone(), &mut self.errors_dropped);
                push_bounded(&mut self.warning_msgs, msg.to_string(), &mut d);
            }
            Level::Notice if !msg.starts_with("- ") => {
                // bisync starts its copies over: files that failed may work now.
                if msg.starts_with("Received error: ") && msg.contains("retrying as --resilient") {
                    self.object_errors.clear();
                }
                push_bounded(&mut self.notices, line.clone(), &mut d);
            }
            _ => {}
        }
        if msg.starts_with("Bisync successful") {
            self.success_marker = true;
        }
        // Phases.
        if msg.starts_with("Building Path1 and Path2 listings") || msg.starts_with("Synching Path1")
        {
            self.phase = Phase::Listing;
        } else if msg.starts_with("Applying changes")
            || msg.starts_with("Copying Path2 files to Path1")
            || msg.contains("Resync is copying files to")
            || msg.contains("Do queued copies to")
        {
            self.phase = Phase::Transferring;
        } else if msg.starts_with("Updating listings")
            || msg.starts_with("Resync updating listings")
        {
            self.phase = Phase::Finalizing;
        }

        if let Some((action, target)) = bisync_item(msg) {
            if action.starts_with("New or changed in both paths") {
                if !self.conflicts.iter().any(|c| c.path == target)
                    && self.conflicts.len() < MAX_NAMES
                {
                    self.conflicts.push(Conflict {
                        path: target.to_string(),
                        copies: Vec::new(),
                    });
                }
            } else if action.starts_with("Renaming Path1 copy")
                || action.starts_with("Renaming Path2 copy")
            {
                if let Some(c) = self.conflicts.last_mut() {
                    let copy = copy_path(&c.path, target);
                    if !c.copies.contains(&copy) {
                        c.copies.push(copy);
                    }
                }
            } else if action.starts_with("Do queued copies to")
                || action.starts_with("Resync is copying files to")
            {
                self.direction = match target {
                    "Path2" => Some(Direction::Upload),
                    "Path1" => Some(Direction::Download),
                    _ => self.direction,
                };
            }
        }

        // Real (non dry-run) transfers: "Copied (new)", "Copied (replaced existing)", "Deleted".
        let real_kind = if skipped.is_none() && object.is_some() {
            if msg.starts_with("Copied") || msg.starts_with("Updated") {
                Some("copy")
            } else if msg.starts_with("Deleted") {
                Some("delete")
            } else {
                None
            }
        } else {
            None
        };
        // Directory operations ("make directory", "set directory modification time") are not files.
        let kind = skipped.or(real_kind).filter(|k| !k.contains("directory"));
        if let (Some(kind), Some(dir)) = (kind, self.direction) {
            let counts = match dir {
                Direction::Upload => &mut self.uploads,
                Direction::Download => &mut self.downloads,
            };
            if kind.contains("delete") || kind.contains("remove") {
                counts.deletes += 1;
            } else {
                counts.copies += 1;
            }
            if let Some(o) = object {
                if counts.names.len() < MAX_NAMES {
                    counts.names.push(o.to_string());
                }
            }
        }
    }

    /// Track what stopped the run. For a file, bisync's closing line repeats the text of that
    /// file's own error line ("Failed to copy: <text>"), which names it in `object`.
    fn note_failure(&mut self, msg: &str, object: Option<&str>, root: bool) {
        if root {
            return;
        }
        if let Some(o) = object {
            if let Some((_, m)) = self.object_errors.iter_mut().find(|(k, _)| k == o) {
                *m = msg.to_string();
            } else if self.object_errors.len() < MAX_NAMES {
                self.object_errors.push((o.to_string(), msg.to_string()));
            }
        } else if let Some(text) = msg.strip_prefix(CRITICAL_PREFIX) {
            let text = text.trim();
            let file = self
                .object_errors
                .iter()
                .rev()
                .find(|(_, m)| !text.is_empty() && m.trim_end().ends_with(text))
                .map(|(o, _)| o.clone());
            self.critical = Some(CriticalError {
                text: text.to_string(),
                file,
            });
        } else if msg.starts_with(BASELINE_LOST) {
            self.baseline_lost = true;
        }
    }

    /// The files that made the run fail, after bisync's own retries.
    pub fn failed_files(&self) -> Vec<FailedFile> {
        let critical = self.critical.as_ref().and_then(|c| c.file.as_deref());
        self.object_errors
            .iter()
            .filter(|(o, m)| m.starts_with(COPY_FAILED) || critical == Some(o))
            .map(|(o, m)| FailedFile {
                path: o.clone(),
                error: m.strip_prefix(COPY_FAILED).unwrap_or(m).to_string(),
            })
            .collect()
    }

    /// Conflicts that bisync actually resolved by renaming both copies. Directories created on
    /// both sides are also logged as "New or changed in both paths" but have no copies.
    pub fn real_conflicts(&self) -> Vec<Conflict> {
        self.conflicts
            .iter()
            .filter(|c| !c.copies.is_empty())
            .cloned()
            .collect()
    }

    /// Lines the failure rules match: error and warning messages without their file names, raw
    /// output and the stats' last error.
    pub fn rule_lines(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .error_msgs
            .iter()
            .chain(self.warning_msgs.iter())
            .chain(self.raw.iter())
            .map(String::as_str)
            .collect();
        if let Some(e) = &self.stats.last_error {
            v.push(e);
        }
        v
    }

    /// Lines the warning rules match: [`Self::diagnostic_lines`] plus notices. They keep the
    /// file names, so a warning can say which file it is about; warnings never change the outcome.
    pub fn warning_rule_lines(&self) -> Vec<&str> {
        let mut v = self.diagnostic_lines();
        v.extend(self.notices.iter().map(String::as_str));
        v
    }

    /// Error message lines (no file names) for failure rules.
    pub fn error_messages(&self) -> impl Iterator<Item = &str> + Clone {
        self.error_msgs.iter().map(String::as_str)
    }

    /// Lines shown to people (excerpts): errors, warnings, raw output and the stats' last error.
    pub fn diagnostic_lines(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .errors
            .iter()
            .chain(self.warnings.iter())
            .chain(self.raw.iter())
            .map(String::as_str)
            .collect();
        if let Some(e) = &self.stats.last_error {
            v.push(e);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::events::{fixture, parse};

    fn run(name: &str) -> Accumulator {
        let mut a = Accumulator::default();
        for l in fixture(name).lines() {
            a.push(&parse(l));
        }
        a
    }

    #[test]
    fn conflict_stream() {
        let a = run("conflict.log");
        assert_eq!(
            a.conflicts,
            vec![Conflict {
                path: "n3.md".into(),
                copies: vec!["n3.conflict1.md".into(), "n3.conflict2.md".into()],
            }]
        );
        assert!(a.success_marker);
        assert_eq!(a.phase, Phase::Finalizing);
        assert_eq!(a.stats.transfers, 4);
        // "md5 differ" is logged at error level during the conflict check.
        assert_eq!(a.errors, vec!["n3.md: md5 differ"]);
    }

    #[test]
    fn conflict_names_containing_dash_separator() {
        // Captured local↔local run: names and folders containing " - ".
        let a = run("conflict-dash.log");
        let c = |p: &str, c1: &str, c2: &str| Conflict {
            path: p.into(),
            copies: vec![c1.into(), c2.into()],
        };
        assert_eq!(
            a.real_conflicts(),
            vec![
                c(
                    "Work - Projects/Meeting - 2026-12-14.md",
                    "Work - Projects/Meeting - 2026-12-14.conflict1.md",
                    "Work - Projects/Meeting - 2026-12-14.conflict2.md"
                ),
                c(
                    "X - Notes.md",
                    "X - Notes.conflict1.md",
                    "X - Notes.conflict2.md"
                ),
                c(
                    "Y - Notes.md",
                    "Y - Notes.conflict1.md",
                    "Y - Notes.conflict2.md"
                ),
            ]
        );
    }

    #[test]
    fn conflict_copies_are_vault_relative() {
        // Real run (local vault ↔ Dropbox): copies are logged with the absolute local root and
        // the remote root in front.
        let a = run("conflict-remote.log");
        assert_eq!(
            a.real_conflicts(),
            vec![Conflict {
                path: "Note.md".into(),
                copies: vec!["Note.conflict1.md".into(), "Note.conflict2.md".into()],
            }]
        );
        // In a subfolder the copies keep the folder, whatever the logged root looks like.
        for logged in [
            "/Users/me/Vault/sub/dir/n.conflict1.md",
            "remote:Obsidian/Vault/sub/dir/n.conflict1.md",
            "C:\\Users\\me\\Vault\\sub\\dir\\n.conflict1.md",
        ] {
            assert_eq!(copy_path("sub/dir/n.md", logged), "sub/dir/n.conflict1.md");
        }
    }

    #[test]
    fn dry_run_per_direction_counts() {
        let a = run("dry.log");
        assert_eq!(a.uploads.copies, 1);
        assert_eq!(a.uploads.names, vec!["new.md"]);
        assert_eq!(a.downloads.copies, 1);
        assert_eq!(a.downloads.names, vec!["up.md"]);
        let r = run("resync-dry.log");
        assert_eq!((r.uploads.copies, r.downloads.copies), (3, 0));
        // Directories are not counted as files.
        let d = run("resync-dry-dirs.log");
        assert_eq!(
            (d.uploads.copies, d.downloads.copies),
            (2, 1),
            "{:?} {:?}",
            d.uploads,
            d.downloads
        );
        assert!(!d.uploads.names.contains(&".obsidian".to_string()));
    }

    #[test]
    fn real_run_direction_counts() {
        let a = run("conflict.log");
        assert_eq!(a.uploads.names, vec!["n3.conflict1.md"]);
        assert_eq!(a.downloads.names, vec!["n3.conflict2.md"]);
    }

    #[test]
    fn bounded_errors() {
        let mut a = Accumulator::default();
        for i in 0..(MAX_MESSAGES + 25) {
            a.push(&RcloneEvent::Log {
                level: Level::Error,
                msg: format!("e{i}"),
                object: None,
                root: false,
                skipped: None,
                size: None,
            });
        }
        assert_eq!(a.errors.len(), MAX_MESSAGES);
        assert_eq!(a.errors_dropped, 25);
    }

    #[test]
    fn critical_error_names_its_file() {
        let a = run("filefail.log");
        assert!(a.baseline_lost);
        let c = a.critical.unwrap();
        assert_eq!(c.file.as_deref(), Some("Daily/locked.md"));
        assert!(c.text.ends_with("permission denied"), "{}", c.text);
        let failed = run("filefail.log").failed_files();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].path, "Daily/locked.md");
        assert!(failed[0].error.starts_with("failed to open"), "{failed:?}");
        assert!(run("dropbox-name.log").failed_files()[0].name_refused());
        // The baseline was missing already: nothing was lost by this run, no file is involved.
        let a = run("needsresync.log");
        assert!(!a.baseline_lost);
        assert_eq!(a.critical.unwrap().file, None);
    }

    #[test]
    fn closing_lines_survive_many_errors() {
        let mut a = Accumulator::default();
        let mut err = |object: Option<&str>, msg: &str| {
            a.push(&RcloneEvent::Log {
                level: Level::Error,
                msg: msg.into(),
                object: object.map(String::from),
                root: false,
                skipped: None,
                size: None,
            })
        };
        for i in 0..(MAX_MESSAGES + 100) {
            err(
                Some(&format!("n{i}.md")),
                &format!("Failed to copy: open n{i}.md: denied"),
            );
        }
        err(None, "Bisync critical error: open n550.md: denied");
        err(None, "Bisync aborted. Must run --resync to recover.");
        assert!(a.baseline_lost);
        assert_eq!(a.critical.unwrap().file.as_deref(), Some("n550.md"));
    }

    #[test]
    fn failure_streams() {
        let a = run("toomany.log");
        assert!(!a.success_marker);
        assert!(a.errors[0].contains("too many deletes"));
        let a = run("needsresync.log");
        assert!(a.stats.fatal_error);
    }
}
