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

#[derive(Debug, Clone, Default)]
pub struct Accumulator {
    pub stats: Stats,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub errors_dropped: u64,
    pub conflicts: Vec<Conflict>,
    pub phase: Phase,
    pub uploads: DirectionCounts,
    pub downloads: DirectionCounts,
    /// Lines that are not JSON (e.g. emitted before the logger initialises).
    pub raw: Vec<String>,
    pub success_marker: bool,
    direction: Option<Direction>,
}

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
    let (head, tail) = rest.rsplit_once(" - ")?;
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
                skipped,
                ..
            } => self.push_log(*level, msg, object.as_deref(), skipped.as_deref()),
        }
    }

    fn push_log(&mut self, level: Level, msg: &str, object: Option<&str>, skipped: Option<&str>) {
        let line = match object {
            Some(o) => format!("{o}: {msg}"),
            None => msg.to_string(),
        };
        match level {
            Level::Error | Level::Critical | Level::Fatal => {
                push_bounded(&mut self.errors, line.clone(), &mut self.errors_dropped)
            }
            Level::Warning => {
                push_bounded(&mut self.warnings, line.clone(), &mut self.errors_dropped)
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

    /// Conflicts that bisync actually resolved by renaming both copies. Directories created on
    /// both sides are also logged as "New or changed in both paths" but have no copies.
    pub fn real_conflicts(&self) -> Vec<Conflict> {
        self.conflicts
            .iter()
            .filter(|c| !c.copies.is_empty())
            .cloned()
            .collect()
    }

    /// All lines rules should look at: errors, warnings, raw output and the stats' last error.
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
                skipped: None,
                size: None,
            });
        }
        assert_eq!(a.errors.len(), MAX_MESSAGES);
        assert_eq!(a.errors_dropped, 25);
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
