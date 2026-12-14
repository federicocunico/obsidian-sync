//! Pid file of the rclone processes the app started (design D14): `<data_dir>/rclone.pids`.
//!
//! A crash (or, on macOS and Linux, any exit that skips cleanup) can leave rclone running. At
//! startup, before the first job, each process still listed is stopped, but only when its start
//! time and executable match what was recorded, so a reused pid is never touched. Locks are then
//! removed only when no listed process is still alive.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub pid: u32,
    /// Process start time, seconds since the Unix epoch (as the OS reports it).
    pub start: u64,
    pub exe: PathBuf,
}

/// One line per process: `pid<TAB>start<TAB>exe`. Unreadable lines are skipped.
pub fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, '\t');
            Some(Entry {
                pid: it.next()?.parse().ok()?,
                start: it.next()?.parse().ok()?,
                exe: PathBuf::from(it.next()?),
            })
        })
        .collect()
}

pub fn render(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|e| format!("{}\t{}\t{}\n", e.pid, e.start, e.exe.display()))
        .collect()
}

/// The processes currently running from this app, kept in the file.
pub struct PidFile {
    path: PathBuf,
    entries: Mutex<Vec<Entry>>,
}

impl PidFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            entries: Mutex::new(vec![]),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Record a started process; a process that already ended is not recorded.
    pub fn add(&self, pid: u32, exe: &Path) {
        let Some(start) = probe(pid).map(|(start, _)| start) else {
            return;
        };
        let mut e = self.entries.lock().unwrap();
        e.push(Entry {
            pid,
            start,
            exe: exe.to_path_buf(),
        });
        self.write(&e);
    }

    pub fn remove(&self, pid: u32) {
        let mut e = self.entries.lock().unwrap();
        e.retain(|x| x.pid != pid);
        self.write(&e);
    }

    fn write(&self, entries: &[Entry]) {
        let r = if entries.is_empty() {
            match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            std::fs::write(&self.path, render(entries))
        };
        if let Err(e) = r {
            log::warn!("could not update {}: {e}", self.path.display());
        }
    }
}

/// Start time and executable of a live process.
fn probe(pid: u32) -> Option<(u64, Option<PathBuf>)> {
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let proc_ = sys.process(p)?;
    Some((proc_.start_time(), proc_.exe().map(Path::to_path_buf)))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (x, y) = (c(a), c(b));
    if cfg!(any(windows, target_os = "macos")) {
        x.to_string_lossy().to_lowercase() == y.to_string_lossy().to_lowercase()
    } else {
        x == y
    }
}

/// Is the recorded process still the one running under that pid?
pub fn still_running(e: &Entry) -> bool {
    match probe(e.pid) {
        Some((start, Some(exe))) => start == e.start && same_file(&exe, &e.exe),
        _ => false,
    }
}

fn interrupt(pid: u32) {
    #[cfg(unix)]
    // SAFETY: plain signal to the process group the child leads (`process_group(0)`).
    unsafe {
        libc::kill(-(pid as i32), libc::SIGINT);
    }
    #[cfg(windows)]
    super::winproc::send_ctrl_break(pid);
}

fn kill(pid: u32) {
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        true,
        ProcessRefreshKind::nothing(),
    );
    if let Some(proc_) = sys.process(p) {
        proc_.kill();
    }
}

async fn wait_gone(e: &Entry, within: Duration) -> bool {
    let t = Instant::now();
    loop {
        if !still_running(e) {
            return true;
        }
        if t.elapsed() >= within {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Stop the processes left in the pid file by an earlier run of the app: an interrupt, then a
/// hard kill after `grace`. Returns the pids that could not be stopped; the file is kept for
/// them, and removed when none remain.
pub async fn stop_leftovers(path: &Path, grace: Duration) -> Vec<u32> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let mut alive = vec![];
    for e in parse(&text) {
        if !still_running(&e) {
            continue;
        }
        log::warn!(
            "stopping rclone left running by an earlier session (pid {})",
            e.pid
        );
        interrupt(e.pid);
        if wait_gone(&e, grace).await {
            continue;
        }
        kill(e.pid);
        if !wait_gone(&e, Duration::from_secs(5)).await {
            alive.push(e);
        }
    }
    if alive.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let _ = std::fs::write(path, render(&alive));
    }
    alive.into_iter().map(|e| e.pid).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long_child() -> std::process::Child {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            std::process::Command::new("sleep")
                .arg("60")
                .process_group(0)
                .spawn()
                .unwrap()
        }
        // Started like rclone: own process group, hidden console (ping ignores CTRL_BREAK, so
        // the hard kill is what stops it).
        #[cfg(windows)]
        {
            use super::super::winproc::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
            use std::os::windows::process::CommandExt;
            std::process::Command::new("ping")
                .args(["-n", "60", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
                .spawn()
                .unwrap()
        }
    }

    fn exe_of(pid: u32) -> PathBuf {
        probe(pid)
            .and_then(|(_, e)| e)
            .expect("exe of a live child")
    }

    #[test]
    fn file_format_round_trips() {
        let e = vec![
            Entry {
                pid: 12,
                start: 1_700_000_000,
                exe: PathBuf::from("/Applications/Obsidian Manager.app/Contents/MacOS/rclone"),
            },
            Entry {
                pid: 7,
                start: 1,
                exe: PathBuf::from(r"C:\Program Files\Obsidian Manager\rclone.exe"),
            },
        ];
        assert_eq!(parse(&render(&e)), e);
        assert_eq!(parse("garbage\n12\tx\t/a\n"), vec![]);
    }

    #[test]
    fn records_and_forgets_children() {
        let d = tempfile::tempdir().unwrap();
        let f = PidFile::new(d.path().join("rclone.pids"));
        let mut c = long_child();
        let exe = exe_of(c.id());
        f.add(c.id(), &exe);
        let listed = parse(&std::fs::read_to_string(f.path()).unwrap());
        assert_eq!(listed.len(), 1);
        assert!(still_running(&listed[0]));
        f.remove(c.id());
        assert!(!f.path().exists(), "an empty list removes the file");
        c.kill().unwrap();
        c.wait().unwrap();
    }

    #[tokio::test]
    async fn leftovers_are_stopped_but_reused_pids_are_not() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("rclone.pids");
        let mut ours = long_child();
        let mut stranger = long_child();
        let mut late = long_child();
        let (start, exe) = probe(ours.id()).map(|(s, e)| (s, e.unwrap())).unwrap();
        let entries = vec![
            Entry {
                pid: ours.id(),
                start,
                exe: exe.clone(),
            },
            // Same pid number reused by another program.
            Entry {
                pid: stranger.id(),
                start: probe(stranger.id()).unwrap().0,
                exe: d.path().join("rclone"),
            },
            // Same program, but not the process that was recorded.
            Entry {
                pid: late.id(),
                start: probe(late.id()).unwrap().0 + 3600,
                exe: exe.clone(),
            },
        ];
        std::fs::write(&path, render(&entries)).unwrap();
        let alive = stop_leftovers(&path, Duration::from_millis(500)).await;
        assert!(alive.is_empty(), "{alive:?}");
        assert!(!path.exists());
        let t = Instant::now();
        while ours.try_wait().unwrap().is_none() {
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "leftover still running"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            stranger.try_wait().unwrap().is_none(),
            "a reused pid was stopped"
        );
        assert!(
            late.try_wait().unwrap().is_none(),
            "a different process was stopped"
        );
        for c in [&mut stranger, &mut late] {
            c.kill().unwrap();
            c.wait().unwrap();
        }
    }
}
