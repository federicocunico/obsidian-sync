//! Parser for rclone `--use-json-log` lines (design D7).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Notice,
    Warning,
    Error,
    Critical,
    Fatal,
}

impl Level {
    fn parse(s: &str) -> Level {
        match s {
            "debug" => Level::Debug,
            "notice" => Level::Notice,
            "warning" | "warn" => Level::Warning,
            "error" => Level::Error,
            "critical" => Level::Critical,
            "fatal" | "emergency" | "alert" => Level::Fatal,
            _ => Level::Info,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Transferring {
    pub name: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub size: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub transfers: u64,
    #[serde(default)]
    pub total_transfers: u64,
    #[serde(default)]
    pub checks: u64,
    #[serde(default)]
    pub total_checks: u64,
    #[serde(default)]
    pub errors: u64,
    #[serde(default)]
    pub deletes: u64,
    #[serde(default)]
    pub renames: u64,
    #[serde(default)]
    pub eta: Option<f64>,
    #[serde(default)]
    pub fatal_error: bool,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub transferring: Vec<Transferring>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RcloneEvent {
    Stats(Stats),
    Log {
        level: Level,
        msg: String,
        object: Option<String>,
        /// `object` describes a whole side ("Dropbox root 'Obsidian/Vault'"), not a file or folder.
        root: bool,
        /// The `skipped` field of dry-run lines (e.g. `copy`, `delete`).
        skipped: Option<String>,
        size: Option<i64>,
    },
    Raw(String),
}

#[derive(Deserialize)]
struct JsonLine {
    level: Option<String>,
    msg: Option<String>,
    object: Option<serde_json::Value>,
    /// Go type of `object`, e.g. `*local.Object` or `*dropbox.Fs`.
    #[serde(rename = "objectType")]
    object_type: Option<String>,
    skipped: Option<String>,
    size: Option<i64>,
    stats: Option<Stats>,
}

static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap());

pub fn strip_ansi(s: &str) -> String {
    ANSI.replace_all(s, "").into_owned()
}

/// Parse one (already redacted) output line.
pub fn parse(line: &str) -> RcloneEvent {
    let trimmed = line.trim();
    if trimmed.starts_with('{') {
        if let Ok(j) = serde_json::from_str::<JsonLine>(trimmed) {
            if let Some(mut stats) = j.stats {
                stats.last_error = stats.last_error.map(|e| strip_ansi(&e));
                return RcloneEvent::Stats(stats);
            }
            if j.level.is_some() || j.msg.is_some() {
                let object = match j.object {
                    Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s),
                    _ => None,
                };
                return RcloneEvent::Log {
                    level: Level::parse(j.level.as_deref().unwrap_or("info")),
                    msg: strip_ansi(j.msg.as_deref().unwrap_or("")),
                    object,
                    root: j.object_type.is_some_and(|t| t.ends_with(".Fs")),
                    skipped: j.skipped,
                    size: j.size,
                };
            }
        }
    }
    RcloneEvent::Raw(strip_ansi(line))
}

#[cfg(test)]
pub(crate) fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rclone")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_captured_conflict_run() {
        let events: Vec<_> = fixture("conflict.log").lines().map(parse).collect();
        assert!(events.iter().all(|e| !matches!(e, RcloneEvent::Raw(_))));
        let stats: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                RcloneEvent::Stats(s) => Some(s),
                _ => None,
            })
            .collect();
        let last = stats.last().expect("final stats line");
        assert_eq!(last.transfers, 4);
        assert_eq!(last.total_transfers, 4);
        assert_eq!(last.bytes, 28);
        assert_eq!(last.checks, 7);
        assert!(!last.fatal_error);
        assert!(events.iter().any(|e| matches!(e,
            RcloneEvent::Log { level: Level::Notice, msg, .. }
            if msg.contains("New or changed in both paths") && msg.ends_with("n3.md"))));
        // ANSI colour codes are stripped.
        assert!(events.iter().all(|e| match e {
            RcloneEvent::Log { msg, .. } => !msg.contains('\x1b'),
            _ => true,
        }));
    }

    #[test]
    fn parses_dry_run_skip_lines() {
        let ev: Vec<_> = fixture("dry.log").lines().map(parse).collect();
        let skipped: Vec<_> = ev
            .iter()
            .filter_map(|e| match e {
                RcloneEvent::Log {
                    skipped: Some(s),
                    object,
                    ..
                } => Some((s.as_str(), object.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            skipped,
            vec![
                ("copy", Some("up.md".into())),
                ("copy", Some("new.md".into()))
            ]
        );
    }

    #[test]
    fn fatal_stats_and_levels() {
        let ev: Vec<_> = fixture("toomany.log").lines().map(parse).collect();
        assert!(ev.iter().any(|e| matches!(e,
            RcloneEvent::Log { level: Level::Error, msg, .. } if msg.starts_with("too many deletes"))));
        let ev: Vec<_> = fixture("safety.log").lines().map(parse).collect();
        assert!(ev
            .iter()
            .any(|e| matches!(e, RcloneEvent::Stats(s) if s.fatal_error && s.errors == 1)));
        let ev: Vec<_> = fixture("cfgerr.log").lines().map(parse).collect();
        assert!(ev.iter().any(|e| matches!(
            e,
            RcloneEvent::Log {
                level: Level::Critical,
                ..
            }
        )));
    }

    #[test]
    fn malformed_and_non_json_lines_are_raw() {
        assert_eq!(
            parse("2026/11/29 NOTICE: plain"),
            RcloneEvent::Raw("2026/11/29 NOTICE: plain".into())
        );
        assert!(matches!(
            parse(r#"{"level":"info","msg":"trunc"#),
            RcloneEvent::Raw(_)
        ));
        assert!(matches!(parse(r#"{"unrelated":1}"#), RcloneEvent::Raw(_)));
        assert!(matches!(parse(""), RcloneEvent::Raw(_)));
        assert!(matches!(parse("\x1b[31mred\x1b[0m"), RcloneEvent::Raw(s) if s == "red"));
    }
}
