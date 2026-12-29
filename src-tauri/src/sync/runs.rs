//! Per-run log files and `runs/index.json` with retention (sync-engine spec: sync run logging).
//!
//! Retention keeps every run that is among its vault's newest 50 **or** younger than 14 days, so
//! at least "the last 50 runs or 14 days, whichever is more" is always kept for each vault. A
//! total cap of 2,000 then drops the oldest runs that are not among a vault's newest 50
//! (design D17).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration as ChronoDuration, Utc};

use super::classify::RunSummary;
use crate::config::store::{load_json, write_json, Loaded};

pub const KEEP_RUNS: usize = 50;
pub const KEEP_DAYS: i64 = 14;
pub const MAX_RUNS: usize = 2000;

pub struct RunLog {
    dir: PathBuf,
    /// Runs not yet written because the index could not be read; written by the next append.
    pending: std::sync::Mutex<Vec<RunSummary>>,
}

impl RunLog {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            pending: Default::default(),
        }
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

    /// The recorded runs. A missing index is empty; an unparseable one is set aside as
    /// `index.json.corrupt-<ts>` and reads as empty; one that cannot be read is an error, so
    /// that it is never overwritten.
    pub fn list(&self) -> io::Result<Vec<RunSummary>> {
        match load_json::<Vec<RunSummary>>(&self.index_path())? {
            Loaded::Ok(v) => Ok(v),
            Loaded::Missing => Ok(vec![]),
            Loaded::Corrupt { backup, error } => {
                log::error!(
                    "run index unreadable ({error}); kept as {}",
                    backup.display()
                );
                Ok(vec![])
            }
        }
    }

    /// Newest first, runs waiting to be written included. An unreadable index lists only those.
    pub fn list_newest_first(&self) -> Vec<RunSummary> {
        let mut v = self.list().unwrap_or_else(|e| {
            log::error!("cannot read the run index: {e}");
            vec![]
        });
        v.extend(self.pending.lock().unwrap().iter().cloned());
        v.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        v
    }

    /// Record a run. When the index cannot be read nothing is written: the run is kept in
    /// memory and written by the next append that succeeds.
    pub fn append(&self, run: RunSummary) -> io::Result<()> {
        let mut pending = self.pending.lock().unwrap();
        pending.push(run);
        fs::create_dir_all(&self.dir)?;
        let mut v = self.list()?;
        v.extend(pending.iter().cloned());
        let (keep, drop) = retain(v, Utc::now());
        write_json(&self.index_path(), &keep)?;
        pending.clear();
        for r in &drop {
            let _ = fs::remove_file(self.dir.join(&r.log_file));
        }
        Ok(())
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
    let mut per_vault: std::collections::HashMap<Option<String>, usize> = Default::default();
    // (run, among its vault's newest KEEP_RUNS)
    let mut keep: Vec<(RunSummary, bool)> = Vec::new();
    let mut drop = Vec::new();
    for r in runs {
        let n = per_vault.entry(r.vault.clone()).or_default();
        *n += 1;
        let newest = *n <= KEEP_RUNS;
        let recent = DateTime::parse_from_rfc3339(&r.started_at)
            .map(|t| t.with_timezone(&Utc) >= cutoff)
            .unwrap_or(false);
        if newest || recent {
            keep.push((r, newest));
        } else {
            drop.push(r);
        }
    }
    // Total cap: drop the oldest runs that are only kept for being recent.
    let mut excess = keep.len().saturating_sub(MAX_RUNS);
    let mut capped = Vec::with_capacity(keep.len());
    for (r, newest) in keep.into_iter().rev() {
        if excess > 0 && !newest {
            excess -= 1;
            drop.push(r);
        } else {
            capped.push(r); // oldest first on disk
        }
    }
    (capped, drop)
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
            newly_skipped: vec![],
            vault: None,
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

    fn in_vault(mut r: RunSummary, v: &str) -> RunSummary {
        r.vault = Some(v.into());
        r
    }

    /// A busy vault cannot push another vault's history out, and the total stays capped.
    #[test]
    fn total_cap_keeps_each_vaults_newest() {
        let now = Utc::now();
        let mut runs = vec![];
        for (k, v) in ["a", "b", "c"].iter().enumerate() {
            // "a" ran recently and often; "b" and "c" long ago.
            for i in 0..20_000 {
                let t = if k == 0 {
                    now - ChronoDuration::seconds(i as i64)
                } else {
                    now - ChronoDuration::days(30 * k as i64) - ChronoDuration::seconds(i as i64)
                };
                runs.push(in_vault(run(k * 100_000 + i, t), v));
            }
        }
        let (keep, drop) = retain(runs, now);
        assert_eq!(keep.len(), MAX_RUNS);
        assert_eq!(keep.len() + drop.len(), 60_000);
        for v in ["a", "b", "c"] {
            let n = keep
                .iter()
                .filter(|r| r.vault.as_deref() == Some(v))
                .count();
            assert!(n >= KEEP_RUNS, "{v}: {n}");
        }
        // Oldest first on disk, and what is kept of "a" is its newest.
        assert!(keep.windows(2).all(|w| w[0].started_at <= w[1].started_at));
        assert!(keep.iter().any(|r| r.id == "id0"));
    }

    #[test]
    fn missing_unreadable_and_corrupt_index() {
        let d = tempfile::tempdir().unwrap();
        let log = RunLog::new(d.path().to_path_buf());
        // Missing.
        assert!(log.list().unwrap().is_empty());
        // Unreadable (a folder where the file should be): nothing is written, the run waits.
        fs::create_dir(d.path().join("index.json")).unwrap();
        assert!(log.list().is_err());
        assert!(log.append(run(1, Utc::now())).is_err());
        assert!(d.path().join("index.json").is_dir(), "never overwritten");
        assert_eq!(log.list_newest_first().len(), 1, "still shown");
        // Readable again: the waiting run is written with the next one.
        fs::remove_dir(d.path().join("index.json")).unwrap();
        log.append(run(2, Utc::now())).unwrap();
        assert_eq!(log.list().unwrap().len(), 2);
        assert_eq!(log.list_newest_first().len(), 2);
        // Corrupt: set aside, and a new index is started.
        fs::write(d.path().join("index.json"), "{not json").unwrap();
        assert!(log.list().unwrap().is_empty());
        let backups = fs::read_dir(d.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("index.json.corrupt-")
            })
            .count();
        assert_eq!(backups, 1);
        log.append(run(3, Utc::now())).unwrap();
        assert_eq!(log.list().unwrap().len(), 1);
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
        assert_eq!(log.list().unwrap().len(), 50);
        assert!(!d.path().join("run-0.log").exists());
        assert!(d.path().join("run-50.log").exists());
        assert_eq!(log.list_newest_first()[0].id, "id50");
        assert!(log.read("../index.json").is_err());
        assert_eq!(log.read("run-50.log").unwrap(), "x");
    }
}
