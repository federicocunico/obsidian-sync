//! Per-run log files and `runs/index.json` with retention (sync-engine spec: sync run logging).
//!
//! Retention keeps every run that is among the newest 50 **or** younger than 14 days, so at
//! least "the last 50 runs or 14 days, whichever is more" is always kept.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration as ChronoDuration, Utc};

use super::classify::RunSummary;
use crate::config::store::{load_json, write_json, Loaded};

pub const KEEP_RUNS: usize = 50;
pub const KEEP_DAYS: i64 = 14;

pub struct RunLog {
    dir: PathBuf,
}

impl RunLog {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index.json")
    }

    /// A fresh log file name for a run of `kind` started now.
    pub fn new_log_file(&self, kind: &str, id: &str) -> (String, PathBuf) {
        let _ = fs::create_dir_all(&self.dir);
        let ts = Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
        let prefix = if kind == "validation" { "diag" } else { "run" };
        let name = format!("{prefix}-{ts}-{kind}-{}.log", &id[..id.len().min(8)]);
        let path = self.dir.join(&name);
        (name, path)
    }

    pub fn list(&self) -> Vec<RunSummary> {
        match load_json::<Vec<RunSummary>>(&self.index_path()) {
            Ok(Loaded::Ok(v)) => v,
            _ => Vec::new(),
        }
    }

    /// Newest first.
    pub fn list_newest_first(&self) -> Vec<RunSummary> {
        let mut v = self.list();
        v.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        v
    }

    pub fn append(&self, run: RunSummary) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut v = self.list();
        v.push(run);
        let (keep, drop) = retain(v, Utc::now());
        for r in &drop {
            let _ = fs::remove_file(self.dir.join(&r.log_file));
        }
        write_json(&self.index_path(), &keep)
    }

    /// Read a run's redacted log, refusing names that escape the runs directory.
    pub fn read(&self, log_file: &str) -> io::Result<String> {
        if log_file.contains(['/', '\\']) || log_file.contains("..") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad log name"));
        }
        fs::read_to_string(self.dir.join(log_file))
    }
}

/// Split into (kept, dropped). Pure for testing.
pub fn retain(mut runs: Vec<RunSummary>, now: DateTime<Utc>) -> (Vec<RunSummary>, Vec<RunSummary>) {
    runs.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    let cutoff = now - ChronoDuration::days(KEEP_DAYS);
    let mut keep = Vec::new();
    let mut drop = Vec::new();
    for (i, r) in runs.into_iter().enumerate() {
        let recent = DateTime::parse_from_rfc3339(&r.started_at)
            .map(|t| t.with_timezone(&Utc) >= cutoff)
            .unwrap_or(false);
        if i < KEEP_RUNS || recent {
            keep.push(r);
        } else {
            drop.push(r);
        }
    }
    keep.reverse(); // oldest first on disk
    (keep, drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::classify::Outcome;

    fn run(i: usize, t: DateTime<Utc>) -> RunSummary {
        RunSummary {
            id: format!("id{i}"),
            kind: "periodic".into(),
            started_at: t.to_rfc3339(),
            duration_ms: 1,
            outcome: Outcome::Success,
            cause: None,
            warnings: vec![],
            blocked: None,
            uploads: 0,
            downloads: 0,
            bytes: 0,
            conflicts: vec![],
            hazards: vec![],
            preview: None,
            log_file: format!("run-{i}.log"),
        }
    }

    #[test]
    fn keeps_last_50_when_all_old() {
        let now = Utc::now();
        let runs: Vec<_> = (0..60)
            .map(|i| {
                run(
                    i,
                    now - ChronoDuration::days(30) - ChronoDuration::minutes(i as i64),
                )
            })
            .collect();
        let (keep, drop) = retain(runs, now);
        assert_eq!(keep.len(), 50);
        assert_eq!(drop.len(), 10);
        // The dropped ones are the oldest.
        assert!(drop
            .iter()
            .all(|r| r.id.trim_start_matches("id").parse::<usize>().unwrap() >= 50));
    }

    #[test]
    fn keeps_everything_within_14_days_even_beyond_50() {
        let now = Utc::now();
        let mut runs: Vec<_> = (0..120)
            .map(|i| run(i, now - ChronoDuration::hours(i as i64)))
            .collect(); // all within 5 days
        runs.push(run(999, now - ChronoDuration::days(20)));
        let (keep, drop) = retain(runs, now);
        assert_eq!(keep.len(), 120);
        assert_eq!(drop.len(), 1);
        assert_eq!(drop[0].id, "id999");
    }

    #[test]
    fn boundary_at_14_days() {
        let now = Utc::now();
        let mut runs: Vec<_> = (0..50).map(|i| run(i, now)).collect();
        runs.push(run(
            100,
            now - ChronoDuration::days(14) + ChronoDuration::seconds(5),
        ));
        runs.push(run(
            101,
            now - ChronoDuration::days(14) - ChronoDuration::seconds(5),
        ));
        let (keep, drop) = retain(runs, now);
        assert!(keep.iter().any(|r| r.id == "id100"));
        assert_eq!(
            drop.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["id101"]
        );
    }

    #[test]
    fn append_prunes_files_and_read_is_confined() {
        let d = tempfile::tempdir().unwrap();
        let log = RunLog::new(d.path().to_path_buf());
        let old = Utc::now() - ChronoDuration::days(40);
        for i in 0..51 {
            let r = run(i, old + ChronoDuration::minutes(i as i64));
            fs::write(d.path().join(&r.log_file), "x").unwrap();
            log.append(r).unwrap();
        }
        assert_eq!(log.list().len(), 50);
        assert!(!d.path().join("run-0.log").exists());
        assert!(d.path().join("run-50.log").exists());
        assert_eq!(log.list_newest_first()[0].id, "id50");
        assert!(log.read("../index.json").is_err());
        assert_eq!(log.read("run-50.log").unwrap(), "x");
    }
}
