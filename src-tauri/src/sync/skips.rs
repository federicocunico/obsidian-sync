//! Files that a vault's syncs leave out because they cannot be synced (sync-engine spec: one
//! file never stops a vault). bisync gives up on the whole run when one file fails, so the run
//! is repeated without that file. Kept in memory: after a restart the file is simply tried again.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use super::accumulator::FailedFile;

/// A file with no other sign of being fixed is tried again after this long.
pub const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// A file left out of a run, and why, for the vault's file warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub path: String,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The provider does not accept the name: only a rename helps.
    Refused,
    /// This computer cannot read it (locked by a program, no permission).
    Unreadable,
    Other,
}

#[derive(Debug, Clone)]
struct Entry {
    why: Why,
    hint: String,
    /// Size and time of the local file when it failed.
    stamp: Option<(u64, SystemTime)>,
    since: Instant,
    /// Being tried again. Remembered until a sync succeeds, so that a file that keeps failing is
    /// not reported as new every time.
    released: bool,
}

#[derive(Debug, Default)]
pub struct Skips(Mutex<HashMap<String, BTreeMap<String, Entry>>>);

fn stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Opening is not enough: on Windows a program can lock the content of a file that still opens.
/// Only the start is read, which is where whole-file locks and lost disk blocks show up.
fn readable(p: &Path) -> bool {
    let start = std::fs::File::open(p).map(|f| f.take(1 << 20));
    start.is_ok_and(|mut f| std::io::copy(&mut f, &mut std::io::sink()).is_ok())
}

fn worth_trying(e: &Entry, file: &Path, now: Instant) -> bool {
    let current = stamp(file);
    if e.stamp.is_some() && current.is_none() {
        return true; // Deleted or renamed.
    }
    match e.why {
        Why::Refused => false,
        Why::Unreadable => readable(file),
        Why::Other => current != e.stamp || now.saturating_duration_since(e.since) >= RETRY_AFTER,
    }
}

impl Skips {
    /// The files to leave out of the vault's next run, after releasing those worth trying again.
    pub fn current(&self, vault: &str, root: &Path) -> Vec<Skipped> {
        self.current_at(vault, root, Instant::now())
    }

    fn current_at(&self, vault: &str, root: &Path, now: Instant) -> Vec<Skipped> {
        let mut all = self.0.lock().unwrap();
        let Some(files) = all.get_mut(vault) else {
            return vec![];
        };
        for (path, e) in files.iter_mut().filter(|(_, e)| !e.released) {
            e.released = worth_trying(e, &root.join(path), now);
        }
        files
            .iter()
            .filter(|(_, e)| !e.released)
            .map(|(path, e)| Skipped {
                path: path.clone(),
                hint: e.hint.clone(),
            })
            .collect()
    }

    /// Leave `failed` out from now on. Returns the paths that were not already known to fail.
    pub fn add(&self, vault: &str, root: &Path, failed: &[FailedFile]) -> Vec<String> {
        let mut all = self.0.lock().unwrap();
        let files = all.entry(vault.to_string()).or_default();
        let mut new = vec![];
        for f in failed {
            let local = root.join(&f.path);
            let (why, hint) = if f.name_refused() {
                (
                    Why::Refused,
                    "not synced: the cloud provider does not accept this name. Rename it to sync it."
                        .to_string(),
                )
            } else if local.exists() && !readable(&local) {
                (
                    Why::Unreadable,
                    "not synced: another program is using it, or it cannot be read. It syncs by itself once it can be read."
                        .to_string(),
                )
            } else {
                let error: String = f.error.chars().take(200).collect();
                (
                    Why::Other,
                    format!("not synced: {error}. It is tried again when it changes, or within an hour."),
                )
            };
            let entry = Entry {
                why,
                hint,
                stamp: stamp(&local),
                since: Instant::now(),
                released: false,
            };
            if files.insert(f.path.clone(), entry).is_none() {
                new.push(f.path.clone());
            }
        }
        new
    }

    /// A sync succeeded: the files that were tried again are fine now.
    pub fn succeeded(&self, vault: &str) {
        if let Some(files) = self.0.lock().unwrap().get_mut(vault) {
            files.retain(|_, e| !e.released);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(path: &str, error: &str) -> FailedFile {
        FailedFile {
            path: path.into(),
            error: error.into(),
        }
    }

    fn paths(s: &[Skipped]) -> Vec<&str> {
        s.iter().map(|s| s.path.as_str()).collect()
    }

    #[test]
    fn other_failures_are_retried_on_change_or_after_a_while() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.md"), "1").unwrap();
        let s = Skips::default();
        assert_eq!(
            s.add("v", d.path(), &[failed("a.md", "odd error")]),
            ["a.md"]
        );
        let now = Instant::now();
        let list = s.current_at("v", d.path(), now);
        assert_eq!(paths(&list), ["a.md"]);
        assert!(list[0].hint.contains("odd error"));
        assert!(s.current_at("other", d.path(), now).is_empty());
        // Released once the hour is over; failing again is not news.
        assert!(s.current_at("v", d.path(), now + RETRY_AFTER).is_empty());
        assert!(s
            .add("v", d.path(), &[failed("a.md", "odd error")])
            .is_empty());
        // Edited: tried at once. After a success the file starts afresh.
        std::fs::write(d.path().join("a.md"), "longer").unwrap();
        assert!(s.current_at("v", d.path(), now).is_empty());
        s.succeeded("v");
        assert_eq!(s.add("v", d.path(), &[failed("a.md", "x")]), ["a.md"]);
    }

    #[test]
    fn refused_names_wait_for_a_rename() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("bad.md"), "1").unwrap();
        let s = Skips::default();
        s.add("v", d.path(), &[failed("bad.md", "path/disallowed_name")]);
        std::fs::write(d.path().join("bad.md"), "changed").unwrap();
        let later = Instant::now() + RETRY_AFTER * 3;
        assert_eq!(paths(&s.current_at("v", d.path(), later)), ["bad.md"]);
        std::fs::rename(d.path().join("bad.md"), d.path().join("good.md")).unwrap();
        assert!(s.current_at("v", d.path(), later).is_empty());
    }

    #[test]
    fn unreadable_files_come_back_when_readable() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.md");
        std::fs::write(&f, "1").unwrap();
        #[cfg(unix)]
        let mode = |m| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(m)).unwrap()
        };
        #[cfg(unix)]
        mode(0o000);
        #[cfg(windows)]
        let lock = std::fs::File::open(&f).unwrap();
        #[cfg(windows)]
        lock.lock().unwrap();
        let s = Skips::default();
        s.add("v", d.path(), &[failed("a.md", "permission denied")]);
        let later = Instant::now() + RETRY_AFTER * 3;
        assert_eq!(paths(&s.current_at("v", d.path(), later)), ["a.md"]);
        #[cfg(unix)]
        mode(0o644);
        #[cfg(windows)]
        drop(lock);
        assert!(s.current_at("v", d.path(), Instant::now()).is_empty());
    }
}
