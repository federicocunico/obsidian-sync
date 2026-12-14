//! rclone sidecar process lifecycle (design D5).
//!
//! Every rclone invocation goes through [`RcloneRunner::run`], which holds the engine lock until
//! the child is reaped: at most one rclone process exists at any time.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{watch, Mutex};

use super::events::{self, RcloneEvent, Stats};
use super::redact;
use crate::sync::accumulator::Accumulator;
use crate::sync::classify::Termination;

pub const ENGINE_MISSING: &str = "Sync engine missing — reinstall the application";
pub const STALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Cap on raw stdout kept in memory for commands that print results (lsjson, about, authorize).
const MAX_STDOUT: usize = 8 * 1024 * 1024;

/// Path of the bundled binary: next to the main executable (Tauri `externalBin`).
pub fn sidecar_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    Some(dir.join(if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    }))
}

/// Requests a running child to stop. The value is the grace period before a hard kill.
#[derive(Clone)]
pub struct CancelHandle(Arc<watch::Sender<Option<Duration>>>);

impl CancelHandle {
    pub fn new() -> (Self, watch::Receiver<Option<Duration>>) {
        let (tx, rx) = watch::channel(None);
        (Self(Arc::new(tx)), rx)
    }
    pub fn cancel(&self, grace: Duration) {
        let _ = self.0.send(Some(grace));
    }
}

/// Called for every parsed event, after it was added to the run accumulator.
pub type EventSink = Arc<dyn Fn(&RcloneEvent, &Accumulator) + Send + Sync>;

pub struct RunSpec {
    pub args: Vec<String>,
    /// Redacted output is appended here, when set.
    pub log_path: Option<PathBuf>,
    pub on_event: Option<EventSink>,
    /// Keep unredacted stdout in memory (never logged). Needed to read tokens and JSON results.
    pub capture_stdout: bool,
    pub cancel: Option<watch::Receiver<Option<Duration>>>,
    /// Kill the run when progress counters do not change for this long.
    pub stall_timeout: Option<Duration>,
    /// Hard deadline (validation steps, authorize). Expiry counts as a cancel.
    pub deadline: Option<Duration>,
}

impl RunSpec {
    pub fn new(args: Vec<String>) -> Self {
        Self {
            args,
            log_path: None,
            on_event: None,
            capture_stdout: false,
            cancel: None,
            stall_timeout: None,
            deadline: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct RunOutput {
    pub termination: Option<Termination>,
    pub acc: Accumulator,
    pub stdout: String,
    pub started_at: Option<SystemTime>,
    pub started: Option<Instant>,
    pub ended: Option<Instant>,
    /// Redacted command line, for diagnostics.
    pub command: String,
    pub deadline_hit: bool,
}

impl RunOutput {
    pub fn term(&self) -> Termination {
        self.termination.unwrap_or(Termination::SpawnFailed)
    }
    pub fn duration(&self) -> Duration {
        match (self.started, self.ended) {
            (Some(a), Some(b)) => b.duration_since(a),
            _ => Duration::ZERO,
        }
    }
    pub fn exit_code(&self) -> Option<i32> {
        match self.termination {
            Some(Termination::Exited(c)) => Some(c),
            _ => None,
        }
    }
}

/// Abstraction over the runner so the coordinator and validation can be tested without rclone.
pub trait Engine: Send + Sync + 'static {
    fn run(&self, spec: RunSpec) -> impl std::future::Future<Output = RunOutput> + Send;
    /// Run `f` while holding the engine lock (rclone.conf writes).
    fn with_lock<T: Send>(
        &self,
        f: impl FnOnce() -> T + Send,
    ) -> impl std::future::Future<Output = T> + Send;
    fn engine_error(&self) -> Option<String>;
    fn version(&self) -> Option<String>;
    /// An rclone left running by an earlier session could not be stopped: its locks must stay.
    fn leftovers_alive(&self) -> bool {
        false
    }
}

/// Stall watchdog over the bytes/checks/transfers counters, driven by an injectable clock.
#[derive(Debug, Clone)]
pub struct Watchdog {
    timeout: Duration,
    last: (u64, u64, u64),
    last_change: Duration,
}

impl Watchdog {
    /// `now` is time since an arbitrary epoch (the run start in production).
    pub fn new(timeout: Duration, now: Duration) -> Self {
        Self {
            timeout,
            last: (0, 0, 0),
            last_change: now,
        }
    }
    pub fn observe(&mut self, s: &Stats, now: Duration) {
        let cur = (s.bytes, s.checks, s.transfers);
        if cur != self.last {
            self.last = cur;
            self.last_change = now;
        }
    }
    pub fn stalled(&self, now: Duration) -> bool {
        now.saturating_sub(self.last_change) >= self.timeout
    }
}

pub struct RcloneRunner {
    binary: PathBuf,
    config: PathBuf,
    engine_lock: Arc<Mutex<()>>,
    engine_error: StdMutex<Option<String>>,
    version: StdMutex<Option<String>>,
    pids: Option<super::pids::PidFile>,
    /// Pids of earlier sessions' rclone processes that are still running; set once, under
    /// the engine lock, before the first job.
    leftovers: tokio::sync::OnceCell<Vec<u32>>,
}

impl RcloneRunner {
    pub fn new(binary: PathBuf, config: PathBuf) -> Self {
        Self {
            binary,
            config,
            engine_lock: Arc::new(Mutex::new(())),
            engine_error: StdMutex::new(None),
            version: StdMutex::new(None),
            pids: None,
            leftovers: tokio::sync::OnceCell::new(),
        }
    }

    /// Keep a pid file of running rclone processes (design D14).
    pub fn with_pid_file(mut self, path: PathBuf) -> Self {
        self.pids = Some(super::pids::PidFile::new(path));
        self
    }

    /// Stop the rclone processes an earlier session left running. Once, under the engine lock.
    async fn clear_leftovers(&self) -> &[u32] {
        self.leftovers
            .get_or_init(|| async {
                match &self.pids {
                    Some(f) => {
                        let alive = super::pids::stop_leftovers(
                            f.path(),
                            crate::sync::coordinator::CANCEL_GRACE,
                        )
                        .await;
                        if !alive.is_empty() {
                            log::error!(
                                "rclone left by an earlier session is still running: {alive:?}"
                            );
                        }
                        alive
                    }
                    None => vec![],
                }
            })
            .await
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    /// Startup probe: `rclone version`. A missing or failing binary sets a sticky EngineError.
    pub async fn probe(&self) -> Result<String, String> {
        if !is_executable(&self.binary) {
            self.set_engine_error();
            return Err(ENGINE_MISSING.into());
        }
        let out = self
            .run(RunSpec {
                capture_stdout: true,
                deadline: Some(Duration::from_secs(20)),
                ..RunSpec::new(super::args::version())
            })
            .await;
        let first = out.stdout.lines().next().unwrap_or("").trim().to_string();
        match (out.exit_code(), first.strip_prefix("rclone ")) {
            (Some(0), Some(v)) => {
                *self.version.lock().unwrap() = Some(v.to_string());
                Ok(v.to_string())
            }
            _ => {
                self.set_engine_error();
                Err(ENGINE_MISSING.into())
            }
        }
    }

    fn set_engine_error(&self) {
        *self.engine_error.lock().unwrap() = Some(ENGINE_MISSING.into());
    }

    fn command(&self, args: &[String]) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.arg("--config").arg(&self.config);
        cmd.args(args);
        // Never let the user's own rclone environment leak in.
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("RCLONE_")
            {
                cmd.env_remove(&k);
            }
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Own process group with a hidden console, so Cancel and Quit can interrupt it
        // gracefully (CTRL_BREAK, see `terminate`).
        #[cfg(windows)]
        cmd.creation_flags(
            super::winproc::CREATE_NO_WINDOW | super::winproc::CREATE_NEW_PROCESS_GROUP,
        );
        #[cfg(unix)]
        cmd.process_group(0);
        cmd
    }

    async fn run_locked(&self, spec: RunSpec) -> RunOutput {
        let mut out = RunOutput {
            command: redact::args(
                &std::iter::once("rclone".to_string())
                    .chain(spec.args.iter().cloned())
                    .collect::<Vec<_>>(),
            ),
            ..Default::default()
        };
        let mut log = match &spec.log_path {
            Some(p) => tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .await
                .ok(),
            None => None,
        };
        if let Some(f) = log.as_mut() {
            let _ = f.write_all(format!("$ {}\n", out.command).as_bytes()).await;
        }
        if self.engine_error().is_some() {
            out.termination = Some(Termination::SpawnFailed);
            return out;
        }
        out.started_at = Some(SystemTime::now());
        let started = Instant::now();
        out.started = Some(started);
        let mut child = match self.command(&spec.args).spawn() {
            Ok(c) => c,
            Err(e) => {
                log::error!("failed to start rclone: {e}");
                if let Some(f) = log.as_mut() {
                    let _ = f
                        .write_all(format!("failed to start: {e}\n").as_bytes())
                        .await;
                }
                self.set_engine_error();
                out.termination = Some(Termination::SpawnFailed);
                out.ended = Some(Instant::now());
                return out;
            }
        };

        // rclone must not outlive the app, even after a crash (design D14).
        let pid = child.id();
        if let (Some(f), Some(pid)) = (&self.pids, pid) {
            f.add(pid, &self.binary);
        }
        #[cfg(windows)]
        if let Some(h) = child.raw_handle() {
            if !super::winproc::kill_with_app(h) {
                log::warn!("could not tie rclone to the app's lifetime");
            }
        }

        let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String)>();
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let tx1 = line_tx.clone();
        let r1 = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if tx1.send((true, l)).is_err() {
                    break;
                }
            }
        });
        let r2 = tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if line_tx.send((false, l)).is_err() {
                    break;
                }
            }
        });

        let mut cancel = spec.cancel;
        let mut watchdog = spec.stall_timeout.map(|t| Watchdog::new(t, Duration::ZERO));
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let deadline = spec.deadline.map(|d| tokio::time::Instant::now() + d);
        let mut status = None;
        let mut kill: Option<(Termination, Duration)> = None;

        loop {
            tokio::select! {
                biased;
                line = line_rx.recv() => {
                    match line {
                        Some((is_stdout, raw)) => {
                            if is_stdout && spec.capture_stdout && out.stdout.len() < MAX_STDOUT {
                                out.stdout.push_str(&raw);
                                out.stdout.push('\n');
                            }
                            let clean = redact::line(&raw);
                            if let Some(f) = log.as_mut() {
                                let _ = f.write_all(clean.as_bytes()).await;
                                let _ = f.write_all(b"\n").await;
                            }
                            let ev = events::parse(&clean);
                            if let (Some(w), RcloneEvent::Stats(s)) = (watchdog.as_mut(), &ev) {
                                w.observe(s, started.elapsed());
                            }
                            out.acc.push(&ev);
                            if let Some(sink) = &spec.on_event {
                                sink(&ev, &out.acc);
                            }
                        }
                        None => {
                            // Both readers finished; wait for the exit status.
                            if status.is_none() {
                                status = Some(child.wait().await);
                            }
                            break;
                        }
                    }
                }
                st = child.wait(), if status.is_none() && kill.is_none() => {
                    status = Some(st);
                    // Drain remaining output: readers end at EOF.
                }
                changed = async {
                    match cancel.as_mut() {
                        Some(rx) => rx.changed().await.map(|_| *rx.borrow()),
                        None => std::future::pending().await,
                    }
                }, if kill.is_none() && status.is_none() => {
                    match changed {
                        Ok(Some(grace)) => kill = Some((Termination::Cancelled, grace)),
                        Ok(None) => {}
                        Err(_) => cancel = None,
                    }
                }
                _ = tick.tick(), if kill.is_none() && status.is_none() => {
                    if let Some(w) = &watchdog {
                        if w.stalled(started.elapsed()) {
                            log::warn!("rclone made no progress for {:?}; terminating", spec.stall_timeout);
                            kill = Some((Termination::Stalled, Duration::from_secs(10)));
                        }
                    }
                    if let Some(d) = deadline {
                        if tokio::time::Instant::now() >= d {
                            out.deadline_hit = true;
                            kill = Some((Termination::Cancelled, Duration::from_secs(2)));
                        }
                    }
                }
            }
            if let Some((why, grace)) = kill {
                if status.is_none() {
                    let st = terminate(&mut child, grace).await;
                    status = Some(st);
                    out.termination = Some(why);
                    if let Some(f) = log.as_mut() {
                        let _ = f
                            .write_all(format!("-- run terminated ({why:?})\n").as_bytes())
                            .await;
                    }
                }
            }
        }
        // The loop ends only once the child was reaped.
        if let (Some(f), Some(pid)) = (&self.pids, pid) {
            f.remove(pid);
        }
        let _ = r1.await;
        let _ = r2.await;
        out.ended = Some(Instant::now());
        if out.termination.is_none() {
            out.termination = Some(match status {
                Some(Ok(s)) => match s.code() {
                    Some(c) => Termination::Exited(c),
                    None => Termination::Signalled,
                },
                _ => Termination::Signalled,
            });
        }
        if let Some(f) = log.as_mut() {
            let _ = f
                .write_all(format!("-- exit: {:?}\n", out.termination.unwrap()).as_bytes())
                .await;
            let _ = f.flush().await;
        }
        out
    }
}

impl Engine for RcloneRunner {
    async fn run(&self, spec: RunSpec) -> RunOutput {
        let _guard = self.engine_lock.lock().await;
        self.clear_leftovers().await;
        self.run_locked(spec).await
        // `_guard` is released only after the child was reaped inside run_locked.
    }

    async fn with_lock<T: Send>(&self, f: impl FnOnce() -> T + Send) -> T {
        let _guard = self.engine_lock.lock().await;
        self.clear_leftovers().await;
        f()
    }

    fn leftovers_alive(&self) -> bool {
        self.leftovers.get().is_some_and(|v| !v.is_empty())
    }

    fn engine_error(&self) -> Option<String> {
        self.engine_error.lock().unwrap().clone()
    }

    fn version(&self) -> Option<String> {
        self.version.lock().unwrap().clone()
    }
}

/// Stop a child: an interrupt first (SIGINT to its group on Unix, CTRL_BREAK on Windows), then a
/// hard kill if it is still running after `grace`.
pub async fn terminate(
    child: &mut Child,
    grace: Duration,
) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(unix)]
    {
        if let Some(pid) = child.id() {
            // The child leads its own process group (process_group(0)).
            unsafe {
                libc::kill(-(pid as i32), libc::SIGINT);
            }
            if let Ok(st) = tokio::time::timeout(grace, child.wait()).await {
                return st;
            }
        }
    }
    #[cfg(windows)]
    {
        if let Some(pid) = child.id() {
            if super::winproc::send_ctrl_break(pid) {
                if let Ok(st) = tokio::time::timeout(grace, child.wait()).await {
                    return st;
                }
            }
        }
    }
    let _ = child.start_kill();
    child.wait().await
}

fn is_executable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// Path of the bundled binary for tests (`src-tauri/binaries/rclone-<host triple>`).
#[cfg(test)]
pub(crate) fn test_binary() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("rclone-") && is_executable(p) && n.contains(host_os_tag())
        })
}

#[cfg(test)]
fn host_os_tag() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "linux"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(dir: &Path) -> Option<RcloneRunner> {
        let bin = test_binary()?;
        let cfg = dir.join("rclone.conf");
        std::fs::write(&cfg, "").unwrap();
        Some(RcloneRunner::new(bin, cfg))
    }

    #[test]
    fn watchdog_fires_and_does_not_fire() {
        let t = STALL_TIMEOUT;
        let mut w = Watchdog::new(t, Duration::ZERO);
        let mins = |m: u64| Duration::from_secs(m * 60);
        let mut s = Stats::default();
        // Progress keeps changing for 45 minutes: never stalled.
        for m in 0..45 {
            s.bytes += 1024;
            w.observe(&s, mins(m));
            assert!(!w.stalled(mins(m)));
        }
        // No change from minute 44 on: stalled exactly 30 minutes later.
        w.observe(&s, mins(50));
        assert!(!w.stalled(mins(73)));
        assert!(w.stalled(mins(74)));
        // A checks-only change also counts as progress.
        let mut w = Watchdog::new(t, Duration::ZERO);
        s.checks += 1;
        w.observe(&s, mins(29));
        assert!(!w.stalled(mins(58)));
        assert!(w.stalled(mins(59)));
    }

    #[tokio::test]
    async fn missing_binary_is_sticky_engine_error() {
        let d = tempfile::tempdir().unwrap();
        let r = RcloneRunner::new(d.path().join("nope/rclone"), d.path().join("rclone.conf"));
        assert_eq!(r.probe().await.unwrap_err(), ENGINE_MISSING);
        assert_eq!(r.engine_error().as_deref(), Some(ENGINE_MISSING));
        let out = r.run(RunSpec::new(vec!["version".into()])).await;
        assert_eq!(out.term(), Termination::SpawnFailed);
    }

    #[tokio::test]
    async fn probe_reports_bundled_version() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else {
            eprintln!("bundled rclone not provisioned; skipping");
            return;
        };
        let pinned = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../rclone.version"),
        )
        .unwrap();
        let v = r.probe().await.unwrap();
        assert_eq!(v, format!("v{}", pinned.trim()));
    }

    #[tokio::test]
    async fn env_is_scrubbed_and_config_explicit() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else { return };
        // RCLONE_CONFIG would redirect rclone to another config file if it leaked through.
        std::env::set_var("RCLONE_CONFIG", "/definitely/not/here.conf");
        let out = r
            .run(RunSpec {
                capture_stdout: true,
                ..RunSpec::new(vec!["config".into(), "file".into()])
            })
            .await;
        std::env::remove_var("RCLONE_CONFIG");
        assert_eq!(out.exit_code(), Some(0));
        assert!(out.stdout.contains("rclone.conf"), "{}", out.stdout);
        assert!(!out.stdout.contains("not/here"));
    }

    #[tokio::test]
    async fn concurrent_runs_never_overlap() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else { return };
        let r = Arc::new(r);
        let mut handles = Vec::new();
        for _ in 0..4 {
            let r = r.clone();
            handles.push(tokio::spawn(async move {
                // `rclone test makefiles`-free, slow-ish command: list a temp dir.
                let out = r.run(RunSpec::new(vec!["version".into()])).await;
                (out.started.unwrap(), out.ended.unwrap())
            }));
        }
        let mut spans = Vec::new();
        for h in handles {
            spans.push(h.await.unwrap());
        }
        spans.sort();
        for w in spans.windows(2) {
            assert!(w[0].1 <= w[1].0, "runs overlapped: {:?}", w);
        }
    }

    #[tokio::test]
    async fn cancel_terminates_long_running_child() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else { return };
        let (handle, rx) = CancelHandle::new();
        let served = d.path().join("served");
        std::fs::create_dir(&served).unwrap();
        let spec = RunSpec {
            cancel: Some(rx),
            ..RunSpec::new(vec![
                "serve".into(),
                "http".into(),
                served.to_string_lossy().into(),
                "--addr".into(),
                "127.0.0.1:0".into(),
            ])
        };
        let t0 = Instant::now();
        let fut = tokio::spawn({
            let r = Arc::new(r);
            async move { r.run(spec).await }
        });
        tokio::time::sleep(Duration::from_millis(800)).await;
        handle.cancel(Duration::from_secs(5));
        let out = tokio::time::timeout(Duration::from_secs(15), fut)
            .await
            .expect("terminated in time")
            .unwrap();
        assert_eq!(out.term(), Termination::Cancelled);
        assert!(t0.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn deadline_kills_child() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else { return };
        let served = d.path().join("served");
        std::fs::create_dir(&served).unwrap();
        let out = r
            .run(RunSpec {
                deadline: Some(Duration::from_secs(1)),
                ..RunSpec::new(vec![
                    "serve".into(),
                    "http".into(),
                    served.to_string_lossy().into(),
                    "--addr".into(),
                    "127.0.0.1:0".into(),
                ])
            })
            .await;
        assert!(out.deadline_hit);
        assert_eq!(out.term(), Termination::Cancelled);
    }

    #[tokio::test]
    async fn redaction_before_log_and_dispatch() {
        let d = tempfile::tempdir().unwrap();
        let Some(r) = runner(d.path()) else { return };
        // `rclone obscure` echoes nothing secret; use an unknown command whose error echoes args.
        let log = d.path().join("run.log");
        let seen = Arc::new(StdMutex::new(Vec::<String>::new()));
        let seen2 = seen.clone();
        let out = r
            .run(RunSpec {
                log_path: Some(log.clone()),
                on_event: Some(Arc::new(move |e, _| {
                    seen2.lock().unwrap().push(format!("{e:?}"));
                })),
                ..RunSpec::new(vec![
                    "lsjson".into(),
                    "client_secret=GOCSPX-supersecret:".into(),
                ])
            })
            .await;
        assert_ne!(out.exit_code(), Some(0));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("GOCSPX-supersecret"), "{text}");
        assert!(!out.command.contains("GOCSPX-supersecret"));
        for e in seen.lock().unwrap().iter() {
            assert!(!e.contains("GOCSPX-supersecret"), "{e}");
        }
        assert!(!seen.lock().unwrap().is_empty());
    }
}
