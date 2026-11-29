//! Single-flight sync coordinator actor with request coalescing (design D6) and the periodic
//! scheduler (obsidian-launcher spec: periodic sync while Obsidian is open).
//!
//! The coordinator decides *what* runs next; the runner's engine lock guarantees that only one
//! rclone process exists even if some code path bypassed the coordinator.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};

use super::accumulator::Phase;
use super::classify::{Outcome, Preview, RunSummary};
use crate::accounts::validate::ValidationReport;
use crate::config::{PauseReason, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SyncKind {
    PreLaunch,
    Periodic,
    Manual,
    Final,
}

impl SyncKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SyncKind::PreLaunch => "prelaunch",
            SyncKind::Periodic => "periodic",
            SyncKind::Manual => "manual",
            SyncKind::Final => "final",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidateArgs {
    pub profile_id: String,
    pub target: crate::config::RemoteTarget,
    pub create_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    Sync(SyncKind),
    /// Dry-run preview; `resync` previews the initial/guided resync.
    Preview {
        resync: bool,
    },
    Resync,
    ForceDeletions,
    Validate(ValidateArgs),
}

impl Job {
    pub fn label(&self) -> &'static str {
        match self {
            Job::Sync(k) => k.as_str(),
            Job::Preview { .. } => "preview",
            Job::Resync => "resync",
            Job::ForceDeletions => "force-deletions",
            Job::Validate(_) => "validation",
        }
    }
    fn is_gated_sync(&self) -> bool {
        matches!(self, Job::Sync(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobResult {
    Run(RunSummary),
    Preview(RunSummary, Preview),
    Validation(ValidationReport),
    /// The job was not run.
    Rejected(Rejection),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", content = "detail")]
pub enum Rejection {
    Paused(PauseReason),
    /// Periodic tick while busy.
    Skipped,
    /// Merged into an already queued request.
    Coalesced,
    NotConfigured,
    ShuttingDown,
    EngineMissing,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub job: String,
    pub phase: Phase,
    pub bytes: u64,
    pub total_bytes: u64,
    pub transfers: u64,
    pub total_transfers: u64,
    pub current_file: Option<String>,
}

/// Snapshot exposed to the UI and the tray.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub running: Option<String>,
    pub progress: Option<Progress>,
    pub paused: Option<PauseReason>,
    pub last: Option<RunSummary>,
    pub initialized: bool,
    pub obsidian_running: bool,
    pub consecutive_transient: u32,
    /// A failed final sync is retried each interval even after Obsidian closed.
    pub final_retry_pending: bool,
    pub quitting: bool,
    pub engine_error: Option<String>,
    pub next_periodic_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CoordEvent {
    StatusChanged(Status),
    Progress(Progress),
    /// A run ended. `consecutive_transient` is the counter after this run.
    RunFinished {
        job: Job,
        summary: RunSummary,
        consecutive_transient: u32,
    },
    TickSkipped,
}

/// Executes one job. Implemented by the real engine glue and by test fakes.
pub trait Executor: Send + Sync + 'static {
    fn execute(
        &self,
        job: Job,
        ctx: ExecCtx,
    ) -> impl std::future::Future<Output = JobResult> + Send;
}

pub struct ExecCtx {
    pub cancel: watch::Receiver<Option<Duration>>,
    pub progress: Arc<dyn Fn(Progress) + Send + Sync>,
}

pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> SystemTime;
}

pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// What the coordinator needs from the rest of the app.
pub struct Hooks {
    pub save_state: Box<dyn Fn(&State) + Send + Sync>,
    pub emit: Arc<dyn Fn(CoordEvent) + Send + Sync>,
    /// Current interval (re-read on every scheduling decision).
    pub interval: Box<dyn Fn() -> Duration + Send + Sync>,
    /// The baseline fingerprint of the current config (`None` = not configured).
    pub fingerprint: Box<dyn Fn() -> Option<String> + Send + Sync>,
}

enum Msg {
    Job(Job, Option<oneshot::Sender<JobResult>>),
    ObsidianRunning(bool),
    SetPaused(Option<PauseReason>),
    ConfigChanged,
    Quit {
        final_sync: bool,
        budget: Duration,
        reply: oneshot::Sender<()>,
    },
    Cancel,
}

#[derive(Clone)]
pub struct CoordinatorHandle {
    tx: mpsc::UnboundedSender<Msg>,
    status: Arc<RwLock<Status>>,
}

impl CoordinatorHandle {
    /// Submit a job and wait for its result.
    pub async fn request(&self, job: Job) -> JobResult {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Job(job, Some(tx))).is_err() {
            return JobResult::Rejected(Rejection::ShuttingDown);
        }
        rx.await
            .unwrap_or(JobResult::Rejected(Rejection::ShuttingDown))
    }
    /// Fire-and-forget submit.
    pub fn submit(&self, job: Job) {
        let _ = self.tx.send(Msg::Job(job, None));
    }
    pub fn set_obsidian_running(&self, running: bool) {
        let _ = self.tx.send(Msg::ObsidianRunning(running));
    }
    pub fn set_paused(&self, reason: Option<PauseReason>) {
        // Reflect it in the snapshot immediately so a UI refresh right after sees it.
        self.status.write().unwrap().paused = reason;
        let _ = self.tx.send(Msg::SetPaused(reason));
    }
    pub fn config_changed(&self) {
        let _ = self.tx.send(Msg::ConfigChanged);
    }
    pub fn cancel_current(&self) {
        let _ = self.tx.send(Msg::Cancel);
    }
    /// Quit semantics (tray-ui spec): wait for an active run up to `budget`, terminate it after
    /// that, optionally run one final sync, then resolve.
    pub async fn quit(&self, final_sync: bool, budget: Duration) {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .send(Msg::Quit {
                final_sync,
                budget,
                reply: tx,
            })
            .is_ok()
        {
            let _ = rx.await;
        }
    }
    pub fn status(&self) -> Status {
        self.status.read().unwrap().clone()
    }
}

/// Grace before a hard kill on explicit cancel. rclone bisync's own graceful shutdown on SIGINT
/// takes up to ~30 s plus listing finalization, so a 30 s grace would kill it just before it
/// releases its lock.
pub const CANCEL_GRACE: Duration = Duration::from_secs(40);
/// On quit, graceful termination starts this long before the quit budget ends.
pub const QUIT_GRACE: Duration = Duration::from_secs(35);
pub const TRANSIENT_NOTIFY_AT: u32 = 3;

struct Active {
    job: Job,
    reply: Option<oneshot::Sender<JobResult>>,
    cancel: Arc<watch::Sender<Option<Duration>>>,
}

struct Inner<E: Executor, C: Clock> {
    exec: Arc<E>,
    clock: Arc<C>,
    hooks: Hooks,
    state: State,
    status: Arc<RwLock<Status>>,
    /// Single slot for Manual/Final (Final outranks Manual).
    pending: Option<(SyncKind, Vec<oneshot::Sender<JobResult>>)>,
    /// Interactive jobs FIFO.
    queue: VecDeque<(Job, Option<oneshot::Sender<JobResult>>)>,
    active: Option<Active>,
    obsidian_running: bool,
    final_retry_pending: bool,
    last_run_end: Option<SystemTime>,
    quitting: bool,
    quit_reply: Option<(oneshot::Sender<()>, bool, SystemTime, Duration)>,
}

/// Spawn the coordinator. `tick` is the scheduler resolution (30 s in production).
pub fn spawn<E: Executor, C: Clock>(
    exec: Arc<E>,
    clock: Arc<C>,
    hooks: Hooks,
    state: State,
    tick: Duration,
    engine_error: Option<String>,
) -> CoordinatorHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let status = Arc::new(RwLock::new(Status {
        paused: state.paused,
        last: state.last_outcome.clone(),
        consecutive_transient: state.consecutive_transient,
        engine_error,
        ..Default::default()
    }));
    let inner = Inner {
        exec,
        clock,
        hooks,
        state,
        status: status.clone(),
        pending: None,
        queue: VecDeque::new(),
        active: None,
        obsidian_running: false,
        final_retry_pending: false,
        last_run_end: None,
        quitting: false,
        quit_reply: None,
    };
    tokio::spawn(run_actor(inner, rx, tx.clone(), tick));
    CoordinatorHandle { tx, status }
}

type Done = (Job, JobResult);

async fn run_actor<E: Executor, C: Clock>(
    mut me: Inner<E, C>,
    mut rx: mpsc::UnboundedReceiver<Msg>,
    _keepalive: mpsc::UnboundedSender<Msg>,
    tick: Duration,
) {
    let (done_tx, mut done_rx) = mpsc::unbounded_channel::<Done>();
    let mut ticker = tokio::time::interval(tick);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    me.refresh_initialized();
    me.publish();
    loop {
        tokio::select! {
            // Control messages (pause, Obsidian state, quit) are always handled before a timer
            // tick that became ready at the same time, so a tick never starts a sync that a
            // just-sent pause should have prevented.
            biased;
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                me.on_msg(msg, &done_tx);
            }
            Some((job, result)) = done_rx.recv() => {
                me.on_done(job, result);
                me.start_next(&done_tx);
            }
            _ = ticker.tick() => {
                me.on_tick(&done_tx);
            }
        }
        if me.quitting && me.active.is_none() && me.queue.is_empty() && me.pending.is_none() {
            if let Some((reply, _, _, _)) = me.quit_reply.take() {
                let _ = reply.send(());
            }
        }
    }
}

impl<E: Executor, C: Clock> Inner<E, C> {
    fn refresh_initialized(&mut self) {
        let fp = (self.hooks.fingerprint)();
        let init = self.state.is_initialized_for(fp.as_deref());
        if self.state.initialized && !init && self.state.paused.is_none() {
            // Baseline changed behind our back (e.g. config edited): require a guided resync.
            self.state.paused = Some(PauseReason::BaselineChanged);
            (self.hooks.save_state)(&self.state);
        }
        self.status.write().unwrap().initialized = init;
    }

    fn publish(&self) {
        let snapshot = {
            let mut s = self.status.write().unwrap();
            s.paused = self.state.paused;
            s.last = self.state.last_outcome.clone();
            s.consecutive_transient = self.state.consecutive_transient;
            s.obsidian_running = self.obsidian_running;
            s.final_retry_pending = self.final_retry_pending;
            s.quitting = self.quitting;
            s.running = self.active.as_ref().map(|a| a.job.label().to_string());
            if s.running.is_none() {
                s.progress = None;
            }
            s.next_periodic_at = self
                .next_deadline()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
            s.clone()
        };
        (self.hooks.emit)(CoordEvent::StatusChanged(snapshot));
    }

    fn reject(reply: Option<oneshot::Sender<JobResult>>, r: Rejection) {
        if let Some(tx) = reply {
            let _ = tx.send(JobResult::Rejected(r));
        }
    }

    fn on_msg(&mut self, msg: Msg, done: &mpsc::UnboundedSender<Done>) {
        match msg {
            Msg::Job(job, reply) => self.enqueue(job, reply, done),
            Msg::ObsidianRunning(r) => {
                self.obsidian_running = r;
                self.publish();
            }
            Msg::SetPaused(p) => {
                self.state.paused = p;
                (self.hooks.save_state)(&self.state);
                self.refresh_initialized();
                self.publish();
            }
            Msg::ConfigChanged => {
                self.refresh_initialized();
                self.publish();
            }
            Msg::Cancel => {
                if let Some(a) = &self.active {
                    let _ = a.cancel.send(Some(CANCEL_GRACE));
                }
            }
            Msg::Quit {
                final_sync,
                budget,
                reply,
            } => {
                self.quitting = true;
                // Drop everything queued except an in-flight run.
                for (_, r) in self.queue.drain(..) {
                    Self::reject(r, Rejection::ShuttingDown);
                }
                if let Some((_, replies)) = self.pending.take() {
                    for r in replies {
                        let _ = r.send(JobResult::Rejected(Rejection::ShuttingDown));
                    }
                }
                let started = self.clock.now();
                self.quit_reply = Some((reply, final_sync, started, budget));
                if self.active.is_some() {
                    self.arm_quit_timer(budget, done);
                } else {
                    self.quit_final(done);
                }
                self.publish();
            }
        }
    }

    /// Terminate the active run so that it ends within the quit budget: wait, then ask rclone
    /// to shut down gracefully (SIGINT) early enough that the hard kill lands at the deadline.
    fn arm_quit_timer(&self, budget: Duration, _done: &mpsc::UnboundedSender<Done>) {
        if let Some(a) = &self.active {
            let cancel = a.cancel.clone();
            let grace = QUIT_GRACE.min(budget);
            tokio::spawn(async move {
                tokio::time::sleep(budget - grace).await;
                let _ = cancel.send(Some(grace));
            });
        }
    }

    /// After the active run (if any) ended during quit: run the final sync when requested.
    fn quit_final(&mut self, done: &mpsc::UnboundedSender<Done>) {
        let Some((_, final_sync, _, budget)) = &self.quit_reply else {
            return;
        };
        if *final_sync && self.state.paused.is_none() && (self.hooks.fingerprint)().is_some() {
            let budget = *budget;
            if let Some((_, f, _, _)) = self.quit_reply.as_mut() {
                *f = false; // only once
            }
            self.start(Job::Sync(SyncKind::Final), None, done);
            self.arm_quit_timer(budget, done);
        }
    }

    fn enqueue(
        &mut self,
        job: Job,
        reply: Option<oneshot::Sender<JobResult>>,
        done: &mpsc::UnboundedSender<Done>,
    ) {
        if self.quitting {
            return Self::reject(reply, Rejection::ShuttingDown);
        }
        if let Some(err) = self.status.read().unwrap().engine_error.clone() {
            let _ = err;
            return Self::reject(reply, Rejection::EngineMissing);
        }
        if job.is_gated_sync() {
            if (self.hooks.fingerprint)().is_none() {
                return Self::reject(reply, Rejection::NotConfigured);
            }
            if let Some(p) = self.state.paused {
                return Self::reject(reply, Rejection::Paused(p));
            }
            if !self.status.read().unwrap().initialized {
                return Self::reject(reply, Rejection::Paused(PauseReason::NeedsResync));
            }
        }
        if self.active.is_none() {
            return self.start(job, reply, done);
        }
        match job {
            Job::Sync(SyncKind::Periodic) => {
                log::info!("periodic tick skipped: a run is in progress");
                (self.hooks.emit)(CoordEvent::TickSkipped);
                Self::reject(reply, Rejection::Skipped);
            }
            Job::Sync(kind @ (SyncKind::Manual | SyncKind::Final | SyncKind::PreLaunch)) => {
                let kind = if kind == SyncKind::PreLaunch {
                    SyncKind::Manual
                } else {
                    kind
                };
                match &mut self.pending {
                    Some((k, replies)) => {
                        if kind == SyncKind::Final {
                            *k = SyncKind::Final;
                        }
                        if let Some(r) = reply {
                            replies.push(r);
                        }
                    }
                    None => self.pending = Some((kind, reply.into_iter().collect())),
                }
            }
            other => self.queue.push_back((other, reply)),
        }
    }

    fn start(
        &mut self,
        job: Job,
        reply: Option<oneshot::Sender<JobResult>>,
        done: &mpsc::UnboundedSender<Done>,
    ) {
        let (ctx_tx, ctx_rx) = watch::channel(None);
        let cancel = Arc::new(ctx_tx);
        let emit = self.hooks.emit.clone();
        let status = self.status.clone();
        let last_emit = Arc::new(Mutex::new(None::<std::time::Instant>));
        let progress: Arc<dyn Fn(Progress) + Send + Sync> = Arc::new(move |p: Progress| {
            // Throttle UI progress events to at most 4 per second.
            let now = std::time::Instant::now();
            let mut last = last_emit.lock().unwrap();
            status.write().unwrap().progress = Some(p.clone());
            if last.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(250)) {
                *last = Some(now);
                emit(CoordEvent::Progress(p));
            }
        });
        let ctx = ExecCtx {
            cancel: ctx_rx,
            progress,
        };
        self.active = Some(Active {
            job: job.clone(),
            reply,
            cancel,
        });
        self.publish();
        let exec = self.exec.clone();
        let done = done.clone();
        tokio::spawn(async move {
            let result = exec.execute(job.clone(), ctx).await;
            let _ = done.send((job, result));
        });
    }

    fn start_next(&mut self, done: &mpsc::UnboundedSender<Done>) {
        if self.active.is_some() {
            return;
        }
        if self.quitting {
            self.quit_final(done);
            return;
        }
        if let Some((kind, replies)) = self.pending.take() {
            // Re-check gating: the finished run may have paused syncing.
            if let Some(p) = self.state.paused {
                for r in replies {
                    let _ = r.send(JobResult::Rejected(Rejection::Paused(p)));
                }
            } else {
                let mut replies = replies.into_iter();
                let first = replies.next();
                for r in replies {
                    let _ = r.send(JobResult::Rejected(Rejection::Coalesced));
                }
                return self.start(Job::Sync(kind), first, done);
            }
        }
        if let Some((job, reply)) = self.queue.pop_front() {
            self.start(job, reply, done);
        }
    }

    fn on_done(&mut self, job: Job, result: JobResult) {
        let active = self.active.take();
        self.last_run_end = Some(self.clock.now());
        let summary = match &result {
            JobResult::Run(s) | JobResult::Preview(s, _) => Some(s.clone()),
            _ => None,
        };
        if let Some(s) = &summary {
            self.apply_outcome(&job, s);
            (self.hooks.emit)(CoordEvent::RunFinished {
                job: job.clone(),
                summary: s.clone(),
                consecutive_transient: self.state.consecutive_transient,
            });
        }
        if let Some(Active { reply: Some(r), .. }) = active {
            let _ = r.send(result);
        }
        self.publish();
    }

    fn apply_outcome(&mut self, job: &Job, s: &RunSummary) {
        if matches!(job, Job::Preview { .. } | Job::Validate(_)) {
            // Previews never touch the baseline; they still count for the "last run" display
            // only when they fail.
            if !s.outcome.is_success() && s.outcome != Outcome::Cancelled {
                self.state.last_outcome = Some(s.clone());
                (self.hooks.save_state)(&self.state);
            }
            return;
        }
        let o = s.outcome;
        if o == Outcome::TransientError {
            self.state.consecutive_transient += 1;
        } else if o != Outcome::Cancelled {
            self.state.consecutive_transient = 0;
        }
        if let Some(p) = o.pauses() {
            self.state.paused = Some(p);
        } else if o.is_success() && matches!(job, Job::Resync | Job::ForceDeletions) {
            self.state.paused = None;
        }
        if matches!(job, Job::Resync) && o.is_success() {
            self.state.initialized = true;
            self.state.baseline_fingerprint = (self.hooks.fingerprint)();
        }
        if matches!(job, Job::Sync(SyncKind::Final)) {
            self.final_retry_pending = !o.is_success();
        } else if o.is_success() {
            self.final_retry_pending = false;
        }
        self.state.last_outcome = Some(s.clone());
        (self.hooks.save_state)(&self.state);
        self.refresh_initialized();
    }

    /// Next periodic deadline: interval after the end of the last run, while Obsidian runs
    /// (or a failed final sync awaits retry) and syncing is not paused.
    fn next_deadline(&self) -> Option<SystemTime> {
        if !(self.obsidian_running || self.final_retry_pending)
            || self.state.paused.is_some()
            || self.quitting
        {
            return None;
        }
        let base = self.last_run_end?;
        Some(base + (self.hooks.interval)())
    }

    fn on_tick(&mut self, done: &mpsc::UnboundedSender<Done>) {
        let deadline = match self.next_deadline() {
            Some(d) => d,
            None => {
                // First run after Obsidian appears counts from now.
                if (self.obsidian_running || self.final_retry_pending)
                    && self.last_run_end.is_none()
                {
                    self.last_run_end = Some(self.clock.now());
                }
                return;
            }
        };
        // Wall-clock comparison: a deadline that passed during sleep fires on the first tick.
        if self.clock.now() >= deadline && self.active.is_none() {
            let kind = if self.obsidian_running {
                SyncKind::Periodic
            } else {
                SyncKind::Final
            };
            self.enqueue(Job::Sync(kind), None, done);
            if self.active.is_none() {
                // Rejected (e.g. not initialized): wait a full interval before retrying.
                self.last_run_end = Some(self.clock.now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn summary(job: &Job, outcome: Outcome) -> RunSummary {
        RunSummary {
            id: uuid::Uuid::new_v4().to_string(),
            kind: job.label().into(),
            started_at: chrono::Utc::now().to_rfc3339(),
            duration_ms: 1,
            outcome,
            cause: None,
            warnings: vec![],
            blocked: None,
            uploads: 0,
            downloads: 0,
            bytes: 0,
            conflicts: vec![],
            hazards: vec![],
            preview: None,
            log_file: "x.log".into(),
        }
    }

    /// Fake executor: each job waits for a release signal, records start/end order and
    /// returns a scripted outcome.
    struct Fake {
        log: Mutex<Vec<String>>,
        concurrent: AtomicUsize,
        max_concurrent: AtomicUsize,
        outcomes: Mutex<VecDeque<Outcome>>,
        gate: tokio::sync::Semaphore,
        auto: bool,
    }

    impl Fake {
        fn new(auto: bool) -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(vec![]),
                concurrent: AtomicUsize::new(0),
                max_concurrent: AtomicUsize::new(0),
                outcomes: Mutex::new(VecDeque::new()),
                gate: tokio::sync::Semaphore::new(0),
                auto,
            })
        }
        fn script(&self, o: &[Outcome]) {
            self.outcomes.lock().unwrap().extend(o.iter().copied());
        }
        fn release(&self) {
            self.gate.add_permits(1);
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl Executor for Fake {
        async fn execute(&self, job: Job, mut ctx: ExecCtx) -> JobResult {
            let n = self.concurrent.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_concurrent.fetch_max(n, Ordering::SeqCst);
            self.log
                .lock()
                .unwrap()
                .push(format!("start {}", job.label()));
            let mut cancelled = false;
            if !self.auto {
                tokio::select! {
                    p = self.gate.acquire() => p.unwrap().forget(),
                    _ = ctx.cancel.changed() => cancelled = true,
                }
            }
            let outcome = if cancelled {
                Outcome::Cancelled
            } else {
                self.outcomes
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(Outcome::Success)
            };
            self.log
                .lock()
                .unwrap()
                .push(format!("end {}", job.label()));
            self.concurrent.fetch_sub(1, Ordering::SeqCst);
            match job {
                Job::Validate(_) => JobResult::Validation(ValidationReport::default()),
                Job::Preview { .. } => {
                    JobResult::Preview(summary(&job, outcome), Preview::default())
                }
                _ => JobResult::Run(summary(&job, outcome)),
            }
        }
    }

    struct FakeClock(Mutex<SystemTime>);
    impl FakeClock {
        fn advance(&self, d: Duration) {
            *self.0.lock().unwrap() += d;
        }
    }
    impl Clock for FakeClock {
        fn now(&self) -> SystemTime {
            *self.0.lock().unwrap()
        }
    }

    struct Rig {
        h: CoordinatorHandle,
        fake: Arc<Fake>,
        clock: Arc<FakeClock>,
        events: Arc<Mutex<Vec<CoordEvent>>>,
        saved: Arc<Mutex<Option<State>>>,
        interval: Arc<Mutex<Duration>>,
    }

    fn initialized_state() -> State {
        State {
            initialized: true,
            baseline_fingerprint: Some("fp".into()),
            ..State::default()
        }
    }

    fn rig(auto: bool, state: State) -> Rig {
        let fake = Fake::new(auto);
        let clock = Arc::new(FakeClock(Mutex::new(
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000),
        )));
        let events = Arc::new(Mutex::new(vec![]));
        let saved = Arc::new(Mutex::new(None));
        let interval = Arc::new(Mutex::new(Duration::from_secs(300)));
        let (e2, s2, i2) = (events.clone(), saved.clone(), interval.clone());
        let hooks = Hooks {
            save_state: Box::new(move |s| *s2.lock().unwrap() = Some(s.clone())),
            emit: Arc::new(move |e| e2.lock().unwrap().push(e)),
            interval: Box::new(move || *i2.lock().unwrap()),
            fingerprint: Box::new(|| Some("fp".into())),
        };
        let h = spawn(
            fake.clone(),
            clock.clone(),
            hooks,
            state,
            Duration::from_millis(20),
            None,
        );
        Rig {
            h,
            fake,
            clock,
            events,
            saved,
            interval,
        }
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    #[tokio::test]
    async fn periodic_tick_during_run_is_skipped() {
        let r = rig(false, initialized_state());
        r.h.submit(Job::Sync(SyncKind::Manual));
        settle().await;
        let res = r.h.request(Job::Sync(SyncKind::Periodic)).await;
        assert_eq!(res, JobResult::Rejected(Rejection::Skipped));
        assert!(r
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, CoordEvent::TickSkipped)));
        r.fake.release();
        settle().await;
        assert_eq!(r.fake.log(), vec!["start manual", "end manual"]);
        assert_eq!(r.fake.max_concurrent.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn double_sync_now_runs_exactly_one_more() {
        let r = rig(false, initialized_state());
        r.h.submit(Job::Sync(SyncKind::Periodic));
        settle().await;
        r.h.submit(Job::Sync(SyncKind::Manual));
        r.h.submit(Job::Sync(SyncKind::Manual));
        settle().await;
        r.fake.release();
        settle().await;
        r.fake.release();
        settle().await;
        r.fake.release();
        settle().await;
        assert_eq!(
            r.fake.log(),
            vec![
                "start periodic",
                "end periodic",
                "start manual",
                "end manual"
            ]
        );
        assert_eq!(r.fake.max_concurrent.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn obsidian_closes_mid_periodic_runs_final_next() {
        let r = rig(false, initialized_state());
        r.h.submit(Job::Sync(SyncKind::Periodic));
        settle().await;
        r.h.submit(Job::Sync(SyncKind::Manual));
        r.h.submit(Job::Sync(SyncKind::Final)); // Final outranks the queued Manual
        settle().await;
        r.fake.release();
        settle().await;
        r.fake.release();
        settle().await;
        assert_eq!(
            r.fake.log(),
            vec!["start periodic", "end periodic", "start final", "end final"]
        );
    }

    #[tokio::test]
    async fn paused_rejects_syncs_but_allows_recovery() {
        let mut st = initialized_state();
        st.paused = Some(PauseReason::NeedsResync);
        let r = rig(true, st);
        for k in [
            SyncKind::Periodic,
            SyncKind::Manual,
            SyncKind::Final,
            SyncKind::PreLaunch,
        ] {
            assert_eq!(
                r.h.request(Job::Sync(k)).await,
                JobResult::Rejected(Rejection::Paused(PauseReason::NeedsResync))
            );
        }
        assert!(matches!(
            r.h.request(Job::Preview { resync: true }).await,
            JobResult::Preview(..)
        ));
        assert!(
            matches!(r.h.request(Job::Resync).await, JobResult::Run(s) if s.outcome == Outcome::Success)
        );
        settle().await;
        assert_eq!(r.h.status().paused, None);
        let saved = r.saved.lock().unwrap().clone().unwrap();
        assert!(saved.initialized && saved.paused.is_none());
        assert!(matches!(
            r.h.request(Job::Sync(SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }

    #[tokio::test]
    async fn interactive_jobs_queue_fifo() {
        let r = rig(false, initialized_state());
        r.h.submit(Job::Sync(SyncKind::Manual));
        settle().await;
        r.h.submit(Job::Preview { resync: true });
        r.h.submit(Job::Validate(ValidateArgs {
            profile_id: "p".into(),
            target: Default::default(),
            create_missing: false,
        }));
        settle().await;
        for _ in 0..3 {
            r.fake.release();
            settle().await;
        }
        assert_eq!(
            r.fake.log(),
            vec![
                "start manual",
                "end manual",
                "start preview",
                "end preview",
                "start validation",
                "end validation"
            ]
        );
    }

    #[tokio::test]
    async fn pausing_outcomes_and_state_updates() {
        let r = rig(true, initialized_state());
        r.fake.script(&[Outcome::SafetyStop]);
        let res = r.h.request(Job::Sync(SyncKind::Manual)).await;
        assert!(matches!(res, JobResult::Run(s) if s.outcome == Outcome::SafetyStop));
        settle().await;
        assert_eq!(r.h.status().paused, Some(PauseReason::SafetyStop));
        assert_eq!(
            r.saved.lock().unwrap().clone().unwrap().paused,
            Some(PauseReason::SafetyStop)
        );
        assert!(r.events.lock().unwrap().iter().any(|e| matches!(e, CoordEvent::StatusChanged(s) if s.paused == Some(PauseReason::SafetyStop))));
        // ForceDeletions success clears the pause.
        assert!(matches!(
            r.h.request(Job::ForceDeletions).await,
            JobResult::Run(_)
        ));
        settle().await;
        assert_eq!(r.h.status().paused, None);
    }

    #[tokio::test]
    async fn transient_counter_and_quota_retry() {
        let r = rig(true, initialized_state());
        r.fake.script(&[
            Outcome::TransientError,
            Outcome::TransientError,
            Outcome::TransientError,
            Outcome::Success,
            Outcome::QuotaExceeded,
        ]);
        let mut counters = vec![];
        for _ in 0..4 {
            r.h.request(Job::Sync(SyncKind::Periodic)).await;
            settle().await;
            counters.push(r.h.status().consecutive_transient);
        }
        assert_eq!(counters, vec![1, 2, 3, 0]);
        let at_three = r
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    CoordEvent::RunFinished {
                        consecutive_transient: 3,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(at_three, 1);
        // QuotaExceeded does not pause: periodic syncing keeps retrying each interval.
        r.h.request(Job::Sync(SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(r.h.status().paused, None);
        assert!(matches!(
            r.h.request(Job::Sync(SyncKind::Periodic)).await,
            JobResult::Run(_)
        ));
    }

    #[tokio::test]
    async fn scheduler_interval_from_last_run_end_only_while_obsidian_runs() {
        let r = rig(true, initialized_state());
        r.h.request(Job::Sync(SyncKind::PreLaunch)).await; // last run ends at T0
        settle().await;
        // Obsidian not running: no periodic sync even after many intervals.
        r.clock.advance(Duration::from_secs(3600));
        settle().await;
        assert_eq!(r.fake.log().len(), 2);
        r.h.set_obsidian_running(true);
        settle().await;
        // The deadline (T0 + 5 min) has long passed (e.g. after wake): fires immediately.
        assert_eq!(r.fake.log().len(), 4, "{:?}", r.fake.log());
        // Next: nothing until a full interval after that run's end.
        r.clock.advance(Duration::from_secs(299));
        settle().await;
        assert_eq!(r.fake.log().len(), 4);
        r.clock.advance(Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), 6);
        // Interval change re-arms: 15 min now.
        *r.interval.lock().unwrap() = Duration::from_secs(900);
        r.h.config_changed();
        r.clock.advance(Duration::from_secs(600));
        settle().await;
        assert_eq!(r.fake.log().len(), 6);
        r.clock.advance(Duration::from_secs(300));
        settle().await;
        assert_eq!(r.fake.log().len(), 8);
        // Paused: scheduler stops.
        r.h.set_paused(Some(PauseReason::BaselineChanged));
        r.clock.advance(Duration::from_secs(3600));
        settle().await;
        assert_eq!(r.fake.log().len(), 8);
    }

    #[tokio::test]
    async fn failed_final_sync_retries_each_interval() {
        let r = rig(true, initialized_state());
        r.fake.script(&[Outcome::TransientError, Outcome::Success]);
        r.h.request(Job::Sync(SyncKind::Final)).await;
        settle().await;
        assert!(r.h.status().final_retry_pending);
        r.clock.advance(Duration::from_secs(300));
        settle().await;
        assert_eq!(
            r.fake.log(),
            vec!["start final", "end final", "start final", "end final"]
        );
        assert!(!r.h.status().final_retry_pending);
        r.clock.advance(Duration::from_secs(3000));
        settle().await;
        assert_eq!(r.fake.log().len(), 4);
    }

    #[tokio::test]
    async fn quit_waits_then_terminates_then_final() {
        let r = rig(false, initialized_state());
        r.h.submit(Job::Sync(SyncKind::Periodic));
        settle().await;
        let h = r.h.clone();
        let t0 = std::time::Instant::now();
        let q = tokio::spawn(async move { h.quit(true, Duration::from_millis(200)).await });
        settle().await;
        // Run did not finish within the budget → cancelled; then one final sync runs.
        tokio::time::sleep(Duration::from_millis(250)).await;
        r.fake.release();
        tokio::time::timeout(Duration::from_secs(5), q)
            .await
            .unwrap()
            .unwrap();
        assert!(t0.elapsed() >= Duration::from_millis(200));
        assert_eq!(
            r.fake.log(),
            vec!["start periodic", "end periodic", "start final", "end final"]
        );
        assert!(r.events.lock().unwrap().iter().any(|e| matches!(e,
            CoordEvent::RunFinished { summary, .. } if summary.outcome == Outcome::Cancelled)));
        assert_eq!(
            r.h.request(Job::Sync(SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::ShuttingDown)
        );
    }

    #[tokio::test]
    async fn quit_idle_with_obsidian_open_runs_final() {
        let r = rig(true, initialized_state());
        r.h.set_obsidian_running(true);
        r.h.quit(true, Duration::from_secs(60)).await;
        assert_eq!(r.fake.log(), vec!["start final", "end final"]);
    }

    #[tokio::test]
    async fn uninitialized_rejects_sync_until_resync() {
        let r = rig(true, State::default());
        assert_eq!(
            r.h.request(Job::Sync(SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::Paused(PauseReason::NeedsResync))
        );
        r.h.request(Job::Resync).await;
        settle().await;
        assert!(r.h.status().initialized);
        assert!(matches!(
            r.h.request(Job::Sync(SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }
}
