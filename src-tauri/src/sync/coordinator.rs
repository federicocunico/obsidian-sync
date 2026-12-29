//! Single-flight sync coordinator actor with per-vault request coalescing and per-vault
//! scheduling (obsidian-manager-multicloud design D2; vault-library spec: shared sync queue).
//!
//! The coordinator decides *what* runs next; the runner's engine lock guarantees that only one
//! rclone process exists even if some code path bypassed the coordinator.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};

use super::accumulator::Conflict;
use super::accumulator::Phase;
use super::classify::{Outcome, Preview, RunSummary};
use super::conflicts;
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
    /// The account's vault root.
    pub target: crate::config::RemoteTarget,
    pub create_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListArgs {
    pub account_id: String,
    /// Folder to list, relative to the account base (`/` separators).
    pub path: String,
}

/// One folder entry of a remote listing (vault-browser spec).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    /// Path relative to the account base.
    pub path: String,
    pub is_dir: bool,
    pub is_vault: bool,
    pub size: Option<u64>,
    pub modified: Option<String>,
}

pub type VaultId = String;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    Sync(VaultId, SyncKind),
    /// Dry-run preview; `resync` previews the initial/guided resync.
    Preview {
        vault: VaultId,
        resync: bool,
    },
    Resync(VaultId),
    ForceDeletions(VaultId),
    Validate(ValidateArgs),
    List(ListArgs),
    /// Move a retired vault's remote folder to the provider's trash (vault-deletion spec).
    DeleteRemote(VaultId),
}

impl Job {
    pub fn label(&self) -> &'static str {
        match self {
            Job::Sync(_, k) => k.as_str(),
            Job::Preview { .. } => "preview",
            Job::Resync(_) => "resync",
            Job::ForceDeletions(_) => "force-deletions",
            Job::Validate(_) => "validation",
            Job::List(_) => "listing",
            Job::DeleteRemote(_) => "delete-remote",
        }
    }
    /// The vault a job acts on (account jobs have none).
    pub fn vault(&self) -> Option<&str> {
        match self {
            Job::Sync(v, _) | Job::Resync(v) | Job::ForceDeletions(v) | Job::DeleteRemote(v) => {
                Some(v)
            }
            Job::Preview { vault, .. } => Some(vault),
            Job::Validate(_) | Job::List(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobResult {
    Run(RunSummary),
    Preview(RunSummary, Preview),
    Validation(ValidationReport),
    Listing(Result<Vec<RemoteEntry>, crate::rclone::errors::MatchedCause>),
    /// Outcome of `DeleteRemote`.
    Deleted(Result<(), crate::rclone::errors::MatchedCause>),
    /// The job was not run.
    Rejected(Rejection),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", content = "detail")]
pub enum Rejection {
    Paused(PauseReason),
    /// Periodic tick while that vault is busy or queued.
    Skipped,
    NotConfigured,
    ShuttingDown,
    EngineMissing,
    /// The vault is being deleted.
    Retiring,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub job: String,
    #[serde(default)]
    pub vault: Option<String>,
    pub phase: Phase,
    pub bytes: u64,
    pub total_bytes: u64,
    pub transfers: u64,
    pub total_transfers: u64,
    pub current_file: Option<String>,
}

/// Per-vault part of the snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VaultStatus {
    pub id: String,
    pub paused: Option<PauseReason>,
    pub last: Option<RunSummary>,
    pub initialized: bool,
    pub consecutive_transient: u32,
    /// A failed final sync is retried each interval even after Obsidian closed.
    pub final_retry_pending: bool,
    pub queued: bool,
    pub next_periodic_at: Option<String>,
    /// End of the last successful run (RFC 3339).
    #[serde(default)]
    pub last_success_at: Option<String>,
    /// Conflicts whose copies are still in the vault, across runs (conflict-tracking spec).
    #[serde(default)]
    pub unresolved_conflicts: Vec<super::accumulator::Conflict>,
}

/// Snapshot exposed to the UI and the tray.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// Label of the running job, and its vault.
    pub running: Option<String>,
    pub running_vault: Option<String>,
    pub progress: Option<Progress>,
    pub obsidian_running: bool,
    pub quitting: bool,
    pub engine_error: Option<String>,
    pub vaults: Vec<VaultStatus>,
}

impl Status {
    pub fn vault(&self, id: &str) -> Option<&VaultStatus> {
        self.vaults.iter().find(|v| v.id == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // short-lived events, emitted a few times per run
pub enum CoordEvent {
    StatusChanged(Status),
    Progress(Progress),
    /// A run ended. `consecutive_transient` is that vault's counter after this run.
    RunFinished {
        job: Job,
        summary: RunSummary,
        consecutive_transient: u32,
    },
    TickSkipped(VaultId),
}

/// Executes one job. Implemented by the real engine glue and by test fakes.
pub trait Executor: Send + Sync + 'static {
    fn execute(
        &self,
        job: Job,
        ctx: ExecCtx,
    ) -> impl std::future::Future<Output = JobResult> + Send;
}

#[derive(Clone)]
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

type SaveStateFn = Box<dyn Fn(&str, &State) + Send + Sync>;
type FingerprintFn = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
type ConflictExistsFn = Box<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// What the coordinator needs from the rest of the app.
/// `(vault, obsidian_open) -> interval`.
pub type IntervalFn = Box<dyn Fn(&str, bool) -> Duration + Send + Sync>;

pub struct Hooks {
    /// The library's vault ids, last used first.
    pub vaults: Box<dyn Fn() -> Vec<VaultId> + Send + Sync>,
    pub load_state: Box<dyn Fn(&str) -> State + Send + Sync>,
    pub save_state: SaveStateFn,
    pub emit: Arc<dyn Fn(CoordEvent) + Send + Sync>,
    /// A vault's current interval while Obsidian is open (`true`) or closed (`false`), re-read
    /// on every scheduling decision.
    pub interval: IntervalFn,
    /// A vault's current baseline fingerprint (`None` = vault or account missing).
    pub fingerprint: FingerprintFn,
    /// `(vault, vault-relative path)`: does this conflict copy still exist in the local folder?
    pub conflict_copy_exists: ConflictExistsFn,
}

enum Msg {
    Job(Job, Option<oneshot::Sender<JobResult>>),
    ObsidianRunning(bool),
    SetPaused(VaultId, Option<PauseReason>),
    /// Freeze a vault for deletion; reply once no run of it is active.
    Retire(VaultId, oneshot::Sender<bool>),
    Unretire(VaultId),
    ConfigChanged,
    /// Undo a finished quit: the update installer could not be started, the app keeps running.
    Resume,
    Quit {
        final_sync: bool,
        budget: Duration,
        reply: oneshot::Sender<()>,
    },
    Cancel,
    /// Re-check a vault's unresolved conflicts against its folder.
    RefreshConflicts(VaultId),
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
    /// Resume a vault paused with `NeedsResync` and run a normal sync, which may restore the
    /// baseline (tray-ui spec: try again). `None` when the vault is not paused that way, or
    /// never completed its first resync. Clearing the pause re-checks the vault's settings, so
    /// a changed folder or exclusion list still asks for a resync.
    pub async fn retry(&self, vault: &str) -> Option<JobResult> {
        let ok = self
            .status()
            .vault(vault)
            .is_some_and(|v| v.paused == Some(PauseReason::NeedsResync) && v.initialized);
        if !ok {
            return None;
        }
        self.set_paused(vault, None);
        Some(
            self.request(Job::Sync(vault.to_string(), SyncKind::Manual))
                .await,
        )
    }
    /// Fire-and-forget submit.
    pub fn submit(&self, job: Job) {
        let _ = self.tx.send(Msg::Job(job, None));
    }
    pub fn set_obsidian_running(&self, running: bool) {
        let _ = self.tx.send(Msg::ObsidianRunning(running));
    }
    pub fn set_paused(&self, vault: &str, reason: Option<PauseReason>) {
        // Reflect it in the snapshot immediately so a UI refresh right after sees it.
        if let Some(v) = self
            .status
            .write()
            .unwrap()
            .vaults
            .iter_mut()
            .find(|v| v.id == vault)
        {
            v.paused = reason;
        }
        let _ = self.tx.send(Msg::SetPaused(vault.to_string(), reason));
    }
    /// Freeze a vault before deleting it (design D2): drop its queued jobs, pause it with
    /// `Deleting`, and resolve once no run of it is active. `false` when the vault is unknown
    /// or the coordinator is gone.
    pub async fn retire(&self, vault: &str) -> bool {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Retire(vault.to_string(), tx)).is_err() {
            return false;
        }
        rx.await.unwrap_or(false)
    }
    /// Undo `retire` (deletion cancelled before anything was deleted).
    pub fn unretire(&self, vault: &str) {
        let _ = self.tx.send(Msg::Unretire(vault.to_string()));
    }
    /// The library or a vault's settings changed: reload vaults and fingerprints.
    pub fn config_changed(&self) {
        let _ = self.tx.send(Msg::ConfigChanged);
    }
    /// Undo `quit` after it resolved (the app did not exit after all): scheduling restarts.
    pub fn resume(&self) {
        let _ = self.tx.send(Msg::Resume);
    }
    /// Drop the unresolved conflicts of `vault` whose copies are gone (conflict-tracking spec).
    pub fn refresh_conflicts(&self, vault: &str) {
        let _ = self.tx.send(Msg::RefreshConflicts(vault.to_string()));
    }
    pub fn cancel_current(&self) {
        let _ = self.tx.send(Msg::Cancel);
    }
    /// Quit semantics (tray-ui spec): wait for an active run up to `budget`, terminate it after
    /// that, optionally run one final sync per vault, then resolve.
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
/// A vault paused by a sync that did not finish tries again by itself after this long.
pub const RESUME_AFTER: Duration = Duration::from_secs(60 * 60);

/// Paused because a sync lost its baseline, which a normal sync may still restore. Not when the
/// baseline is known to be missing: only a resync helps then, and the user must confirm it.
fn resumes_by_itself(s: &State) -> bool {
    s.paused == Some(PauseReason::NeedsResync)
        && s.initialized
        && s.last_outcome.as_ref().is_some_and(|r| {
            let rule = r.cause.as_ref().map(|c| c.rule_id.as_str());
            rule != Some(crate::rclone::errors::BASELINE_MISSING)
        })
}

struct Active {
    job: Job,
    /// Every request the run answers: merged requests share its result (design D15).
    replies: Vec<oneshot::Sender<JobResult>>,
    /// The vault's fingerprint when the job started: what a resync's baseline reflects
    /// (design D16).
    fp_at_start: Option<String>,
    cancel: Arc<watch::Sender<Option<Duration>>>,
}

#[derive(Default)]
struct VaultRt {
    state: State,
    initialized: bool,
    last_run_end: Option<SystemTime>,
    final_retry_pending: bool,
}

struct Inner<E: Executor, C: Clock> {
    exec: Arc<E>,
    clock: Arc<C>,
    hooks: Hooks,
    status: Arc<RwLock<Status>>,
    /// Vault order (last used first) and runtime state.
    order: Vec<VaultId>,
    vaults: HashMap<VaultId, VaultRt>,
    /// One pending Manual/Final per vault (Final outranks Manual), served in arrival order.
    pending: VecDeque<VaultId>,
    pending_kind: HashMap<VaultId, (SyncKind, Vec<oneshot::Sender<JobResult>>)>,
    /// Interactive and account jobs, FIFO.
    queue: VecDeque<(Job, Option<oneshot::Sender<JobResult>>)>,
    active: Option<Active>,
    obsidian_running: bool,
    quitting: bool,
    quit_reply: Option<(oneshot::Sender<()>, Duration)>,
    quit_finals: HashSet<VaultId>,
    /// `retire` callers waiting for that vault's active run to end.
    retire_waiters: HashMap<VaultId, Vec<oneshot::Sender<bool>>>,
}

/// Spawn the coordinator. `tick` is the scheduler resolution (30 s in production).
pub fn spawn<E: Executor, C: Clock>(
    exec: Arc<E>,
    clock: Arc<C>,
    hooks: Hooks,
    tick: Duration,
    engine_error: Option<String>,
) -> CoordinatorHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let status = Arc::new(RwLock::new(Status {
        engine_error,
        ..Default::default()
    }));
    let mut inner = Inner {
        exec,
        clock,
        hooks,
        status: status.clone(),
        order: vec![],
        vaults: HashMap::new(),
        pending: VecDeque::new(),
        pending_kind: HashMap::new(),
        queue: VecDeque::new(),
        active: None,
        obsidian_running: false,
        quitting: false,
        quit_reply: None,
        quit_finals: HashSet::new(),
        retire_waiters: HashMap::new(),
    };
    inner.reload_vaults();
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
        if me.quitting && me.active.is_none() && me.queue.is_empty() && me.pending.is_empty() {
            if let Some((reply, _)) = me.quit_reply.take() {
                let _ = reply.send(());
            }
        }
    }
}

impl<E: Executor, C: Clock> Inner<E, C> {
    /// Re-read the library: add new vaults (loading their state), drop removed ones.
    fn reload_vaults(&mut self) {
        let ids = (self.hooks.vaults)();
        for id in &ids {
            if !self.vaults.contains_key(id) {
                let mut state = (self.hooks.load_state)(id);
                // Also vaults that an earlier version paused for a single file.
                if resumes_by_itself(&state) {
                    log::info!("{id} was paused by a sync that did not finish: trying again");
                    state.paused = None;
                    (self.hooks.save_state)(id, &state);
                }
                self.vaults.insert(
                    id.clone(),
                    VaultRt {
                        state,
                        ..Default::default()
                    },
                );
                if self.update_conflicts(id, &[]) {
                    let st = self.vaults[id].state.clone();
                    (self.hooks.save_state)(id, &st);
                }
            }
        }
        self.vaults.retain(|k, _| ids.contains(k));
        self.pending.retain(|k| ids.contains(k));
        self.pending_kind.retain(|k, _| ids.contains(k));
        self.order = ids;
        for id in self.order.clone() {
            self.refresh_initialized(&id);
        }
    }

    fn refresh_initialized(&mut self, id: &str) {
        let fp = (self.hooks.fingerprint)(id);
        let Some(rt) = self.vaults.get_mut(id) else {
            return;
        };
        let init = rt.state.is_initialized_for(fp.as_deref());
        if rt.state.initialized && !init && rt.state.paused.is_none() {
            // Baseline changed behind our back (settings edited): require a guided resync.
            rt.state.paused = Some(PauseReason::BaselineChanged);
            (self.hooks.save_state)(id, &rt.state);
        }
        rt.initialized = init;
    }

    fn publish(&self) {
        let snapshot = {
            let mut s = self.status.write().unwrap();
            s.obsidian_running = self.obsidian_running;
            s.quitting = self.quitting;
            s.running = self.active.as_ref().map(|a| a.job.label().to_string());
            s.running_vault = self
                .active
                .as_ref()
                .and_then(|a| a.job.vault().map(String::from));
            if s.running.is_none() {
                s.progress = None;
            }
            s.vaults = self
                .order
                .iter()
                .filter_map(|id| {
                    let rt = self.vaults.get(id)?;
                    Some(VaultStatus {
                        id: id.clone(),
                        paused: rt.state.paused,
                        last: rt.state.last_outcome.clone(),
                        initialized: rt.initialized,
                        consecutive_transient: rt.state.consecutive_transient,
                        final_retry_pending: rt.final_retry_pending,
                        queued: self.pending_kind.contains_key(id)
                            || self.queue.iter().any(|(j, _)| j.vault() == Some(id)),
                        next_periodic_at: self
                            .next_deadline(id)
                            .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()),
                        last_success_at: rt.state.last_success_at.clone(),
                        unresolved_conflicts: rt
                            .state
                            .unresolved_conflicts
                            .clone()
                            .unwrap_or_default(),
                    })
                })
                .collect();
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
            Msg::SetPaused(id, p) => {
                if let Some(rt) = self.vaults.get_mut(&id) {
                    rt.state.paused = p;
                    (self.hooks.save_state)(&id, &rt.state);
                }
                self.refresh_initialized(&id);
                self.publish();
            }
            Msg::Retire(id, reply) => {
                let Some(rt) = self.vaults.get_mut(&id) else {
                    let _ = reply.send(false);
                    return;
                };
                rt.state.paused = Some(PauseReason::Deleting);
                (self.hooks.save_state)(&id, &rt.state);
                if let Some((_, replies)) = self.pending_kind.remove(&id) {
                    for r in replies {
                        let _ = r.send(JobResult::Rejected(Rejection::Retiring));
                    }
                }
                self.pending.retain(|v| *v != id);
                let (drop, keep): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.queue)
                    .into_iter()
                    .partition(|(j, _)| j.vault() == Some(id.as_str()));
                self.queue = keep;
                for (_, r) in drop {
                    Self::reject(r, Rejection::Retiring);
                }
                if self.is_busy_with(&id) {
                    self.retire_waiters.entry(id).or_default().push(reply);
                } else {
                    let _ = reply.send(true);
                }
                self.publish();
            }
            Msg::Unretire(id) => {
                if let Some(rt) = self.vaults.get_mut(&id) {
                    if rt.state.paused == Some(PauseReason::Deleting) {
                        rt.state.paused = None;
                        (self.hooks.save_state)(&id, &rt.state);
                    }
                }
                self.publish();
            }
            Msg::ConfigChanged => {
                self.reload_vaults();
                self.publish();
            }
            Msg::Resume => {
                self.quitting = false;
                self.quit_reply = None;
                self.publish();
            }
            Msg::Cancel => {
                if let Some(a) = &self.active {
                    let _ = a.cancel.send(Some(CANCEL_GRACE));
                }
            }
            Msg::RefreshConflicts(id) => {
                if self.update_conflicts(&id, &[]) {
                    if let Some(rt) = self.vaults.get(&id) {
                        (self.hooks.save_state)(&id, &rt.state);
                    }
                    self.publish();
                }
            }
            Msg::Quit {
                final_sync,
                budget,
                reply,
            } => {
                self.quitting = true;
                for (_, r) in self.queue.drain(..) {
                    Self::reject(r, Rejection::ShuttingDown);
                }
                for (_, (_, replies)) in self.pending_kind.drain() {
                    for r in replies {
                        let _ = r.send(JobResult::Rejected(Rejection::ShuttingDown));
                    }
                }
                self.pending.clear();
                self.quit_reply = Some((reply, budget));
                if final_sync {
                    self.quit_finals = self
                        .order
                        .iter()
                        .filter(|id| self.sync_allowed(id).is_ok())
                        .cloned()
                        .collect();
                }
                if self.active.is_some() {
                    self.arm_quit_timer(budget);
                } else {
                    self.quit_final(done);
                }
                self.publish();
            }
        }
    }

    /// Terminate the active run so that it ends within the quit budget: wait, then ask rclone
    /// to shut down gracefully (SIGINT) early enough that the hard kill lands at the deadline.
    fn arm_quit_timer(&self, budget: Duration) {
        if let Some(a) = &self.active {
            let cancel = a.cancel.clone();
            let grace = QUIT_GRACE.min(budget);
            tokio::spawn(async move {
                tokio::time::sleep(budget - grace).await;
                let _ = cancel.send(Some(grace));
            });
        }
    }

    /// During quit: run the next final sync, one vault at a time, last used first.
    fn quit_final(&mut self, done: &mpsc::UnboundedSender<Done>) {
        let Some((_, budget)) = &self.quit_reply else {
            return;
        };
        let budget = *budget;
        let next = self
            .order
            .iter()
            .find(|id| self.quit_finals.contains(*id))
            .cloned();
        if let Some(id) = next {
            self.quit_finals.remove(&id);
            self.start(Job::Sync(id, SyncKind::Final), vec![], done);
            self.arm_quit_timer(budget);
        }
    }

    /// Gate for sync jobs of a vault: configured, not paused, initialized.
    fn sync_allowed(&self, id: &str) -> Result<(), Rejection> {
        let Some(rt) = self.vaults.get(id) else {
            return Err(Rejection::NotConfigured);
        };
        if (self.hooks.fingerprint)(id).is_none() {
            return Err(Rejection::NotConfigured);
        }
        if let Some(p) = rt.state.paused {
            return Err(Rejection::Paused(p));
        }
        if !rt.initialized {
            return Err(Rejection::Paused(PauseReason::NeedsResync));
        }
        Ok(())
    }

    fn is_busy_with(&self, id: &str) -> bool {
        self.active.as_ref().and_then(|a| a.job.vault()) == Some(id)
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
        if self.status.read().unwrap().engine_error.is_some() {
            return Self::reject(reply, Rejection::EngineMissing);
        }
        if let Some(v) = job.vault() {
            let Some(rt) = self.vaults.get(v) else {
                return Self::reject(reply, Rejection::NotConfigured);
            };
            // Only a retired vault's remote folder may be deleted, and nothing else may run
            // for a vault being deleted.
            let deleting = rt.state.paused == Some(PauseReason::Deleting);
            match (&job, deleting) {
                (Job::DeleteRemote(_), false) => {
                    return Self::reject(reply, Rejection::NotConfigured)
                }
                (Job::DeleteRemote(_), true) => {}
                (_, true) => return Self::reject(reply, Rejection::Paused(PauseReason::Deleting)),
                _ => {}
            }
        }
        if let Job::Sync(id, kind) = &job {
            if let Err(r) = self.sync_allowed(id) {
                return Self::reject(reply, r);
            }
            let (id, kind) = (id.clone(), *kind);
            let busy_or_queued = self.is_busy_with(&id) || self.pending_kind.contains_key(&id);
            if kind == SyncKind::Periodic && busy_or_queued {
                log::info!("periodic tick of {id} skipped: already running or queued");
                (self.hooks.emit)(CoordEvent::TickSkipped(id));
                return Self::reject(reply, Rejection::Skipped);
            }
            if self.active.is_none() && self.pending.is_empty() {
                return self.start(job, reply.into_iter().collect(), done);
            }
            let kind = if kind == SyncKind::PreLaunch {
                SyncKind::Manual
            } else {
                kind
            };
            match self.pending_kind.get_mut(&id) {
                Some((k, replies)) => {
                    if kind == SyncKind::Final {
                        *k = SyncKind::Final;
                    }
                    if let Some(r) = reply {
                        replies.push(r);
                    }
                }
                None => {
                    self.pending_kind
                        .insert(id.clone(), (kind, reply.into_iter().collect()));
                    self.pending.push_back(id);
                }
            }
            self.publish();
            return;
        }
        if self.active.is_none() {
            return self.start(job, reply.into_iter().collect(), done);
        }
        self.queue.push_back((job, reply));
    }

    fn start(
        &mut self,
        job: Job,
        replies: Vec<oneshot::Sender<JobResult>>,
        done: &mpsc::UnboundedSender<Done>,
    ) {
        let (ctx_tx, ctx_rx) = watch::channel(None);
        let cancel = Arc::new(ctx_tx);
        let emit = self.hooks.emit.clone();
        let status = self.status.clone();
        let vault = job.vault().map(String::from);
        let last_emit = Arc::new(Mutex::new(None::<std::time::Instant>));
        let progress: Arc<dyn Fn(Progress) + Send + Sync> = Arc::new(move |mut p: Progress| {
            // Throttle UI progress events to at most 4 per second.
            p.vault = vault.clone();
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
        let fp_at_start = job.vault().and_then(|id| (self.hooks.fingerprint)(id));
        self.active = Some(Active {
            job: job.clone(),
            replies,
            fp_at_start,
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

    /// Next job: pending syncs (arrival order, re-gated) first, then the FIFO queue.
    fn start_next(&mut self, done: &mpsc::UnboundedSender<Done>) {
        if self.active.is_some() {
            return;
        }
        if self.quitting {
            self.quit_final(done);
            return;
        }
        while let Some(id) = self.pending.pop_front() {
            let Some((kind, replies)) = self.pending_kind.remove(&id) else {
                continue;
            };
            if let Err(r) = self.sync_allowed(&id) {
                for tx in replies {
                    let _ = tx.send(JobResult::Rejected(r.clone()));
                }
                continue;
            }
            return self.start(Job::Sync(id, kind), replies, done);
        }
        if let Some((job, reply)) = self.queue.pop_front() {
            self.start(job, reply.into_iter().collect(), done);
        }
    }

    fn on_done(&mut self, job: Job, result: JobResult) {
        let active = self.active.take();
        let summary = match &result {
            JobResult::Run(s) | JobResult::Preview(s, _) => Some(s.clone()),
            _ => None,
        };
        if let (Some(s), Some(id)) = (&summary, job.vault().map(String::from)) {
            let fp = active.as_ref().and_then(|a| a.fp_at_start.clone());
            self.apply_outcome(&id, &job, s, fp);
            let ct = self
                .vaults
                .get(&id)
                .map(|r| r.state.consecutive_transient)
                .unwrap_or(0);
            (self.hooks.emit)(CoordEvent::RunFinished {
                job: job.clone(),
                summary: s.clone(),
                consecutive_transient: ct,
            });
        }
        if let Some(a) = active {
            for r in a.replies {
                let _ = r.send(result.clone());
            }
        }
        if let Some(waiters) = job.vault().and_then(|v| self.retire_waiters.remove(v)) {
            for w in waiters {
                let _ = w.send(true);
            }
        }
        self.publish();
    }

    /// Merge `new` into a vault's unresolved conflicts and drop those whose copies are gone.
    /// A state from before unresolved conflicts existed is seeded from its last run. Returns
    /// whether the list changed.
    fn update_conflicts(&mut self, id: &str, new: &[Conflict]) -> bool {
        let Some(rt) = self.vaults.get_mut(id) else {
            return false;
        };
        let before = rt.state.unresolved_conflicts.clone();
        let mut list = before.clone().unwrap_or_else(|| {
            rt.state
                .last_outcome
                .as_ref()
                .map(|s| s.conflicts.clone())
                .unwrap_or_default()
        });
        conflicts::merge(&mut list, new);
        conflicts::prune(&mut list, |p| (self.hooks.conflict_copy_exists)(id, p));
        rt.state.unresolved_conflicts = Some(list);
        rt.state.unresolved_conflicts != before
    }

    /// `fp_at_start`: the vault's fingerprint when the job started.
    fn apply_outcome(&mut self, id: &str, job: &Job, s: &RunSummary, fp_at_start: Option<String>) {
        let now = self.clock.now();
        let Some(rt) = self.vaults.get_mut(id) else {
            return;
        };
        if matches!(job, Job::Preview { .. }) {
            // Previews never touch the baseline; a failed one is still shown as last result.
            if !s.outcome.is_success() && s.outcome != Outcome::Cancelled {
                rt.state.last_outcome = Some(s.clone());
                (self.hooks.save_state)(id, &rt.state);
            }
            return;
        }
        rt.last_run_end = Some(now);
        let o = s.outcome;
        if o == Outcome::TransientError {
            rt.state.consecutive_transient += 1;
        } else if o != Outcome::Cancelled {
            rt.state.consecutive_transient = 0;
        }
        if let Some(p) = o.pauses() {
            rt.state.paused = Some(p);
        } else if o.is_success() && matches!(job, Job::Resync(_) | Job::ForceDeletions(_)) {
            rt.state.paused = None;
        }
        let resynced = matches!(job, Job::Resync(_)) && o.is_success();
        if resynced {
            rt.state.initialized = true;
            rt.state.baseline_fingerprint = fp_at_start;
        }
        if matches!(job, Job::Sync(_, SyncKind::Final)) {
            rt.final_retry_pending = !o.is_success();
        } else if o.is_success() {
            rt.final_retry_pending = false;
        }
        if o.is_success() && matches!(job, Job::Sync(..) | Job::Resync(_) | Job::ForceDeletions(_))
        {
            rt.state.last_success_at =
                Some(chrono::DateTime::<chrono::Utc>::from(now).to_rfc3339());
        }
        rt.state.last_outcome = Some(s.clone());
        self.update_conflicts(id, &s.conflicts);
        if let Some(rt) = self.vaults.get(id) {
            (self.hooks.save_state)(id, &rt.state);
        }
        if resynced {
            // Settings changed while it ran: that baseline is already out of date.
            self.refresh_initialized(id);
        }
        self.refresh_initialized(id);
    }

    /// Next periodic deadline of a vault, unless it is paused: its interval after the end of its
    /// last run: the "open" interval while Obsidian runs (or its failed final sync awaits
    /// retry), the "closed" one otherwise, so the local copy keeps up with other computers.
    fn next_deadline(&self, id: &str) -> Option<SystemTime> {
        let rt = self.vaults.get(id)?;
        if rt.state.paused.is_some() || !rt.initialized || self.quitting {
            return None;
        }
        let open = self.obsidian_running || rt.final_retry_pending;
        let every = (self.hooks.interval)(id, open);
        Some(rt.last_run_end? + every)
    }

    /// Lift the pause of a vault whose last sync did not finish, so that its next periodic sync
    /// runs: nobody has to notice the pause for the vault to sync again.
    fn resume_after_a_while(&mut self, id: &str, now: SystemTime) {
        let Some(rt) = self.vaults.get_mut(id) else {
            return;
        };
        let waited = rt.last_run_end.is_some_and(|t| now >= t + RESUME_AFTER);
        if waited && resumes_by_itself(&rt.state) {
            log::info!("{id} is paused by a sync that did not finish: trying again");
            rt.state.paused = None;
            (self.hooks.save_state)(id, &rt.state);
            self.refresh_initialized(id);
        }
    }

    fn on_tick(&mut self, done: &mpsc::UnboundedSender<Done>) {
        let now = self.clock.now();
        let mut due: Vec<(SystemTime, VaultId)> = vec![];
        for id in self.order.clone() {
            self.resume_after_a_while(&id, now);
            let eligible = {
                let Some(rt) = self.vaults.get(&id) else {
                    continue;
                };
                rt.last_run_end.is_none()
            };
            if eligible {
                // No run yet in this session: the first periodic run counts from now.
                if let Some(rt) = self.vaults.get_mut(&id) {
                    rt.last_run_end = Some(now);
                }
                continue;
            }
            if let Some(d) = self.next_deadline(&id) {
                // Wall-clock comparison: a deadline that passed during sleep fires now.
                if now >= d && !self.is_busy_with(&id) && !self.pending_kind.contains_key(&id) {
                    due.push((d, id));
                }
            }
        }
        due.sort();
        for (_, id) in due {
            let final_retry = self
                .vaults
                .get(&id)
                .map(|r| r.final_retry_pending)
                .unwrap_or(false);
            let kind = if self.obsidian_running || !final_retry {
                SyncKind::Periodic
            } else {
                SyncKind::Final
            };
            // Another vault's run only delays it: it queues behind that run.
            self.enqueue(Job::Sync(id.clone(), kind), None, done);
            if let Some(rt) = self.vaults.get_mut(&id) {
                if self.active.as_ref().and_then(|a| a.job.vault()) != Some(id.as_str())
                    && !self.pending_kind.contains_key(&id)
                {
                    // Rejected: wait a full interval before retrying.
                    rt.last_run_end = Some(now);
                }
            }
        }
        self.publish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Interval of every vault while Obsidian is closed, in these tests.
    const CLOSED_INTERVAL: Duration = Duration::from_secs(30 * 60);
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
            newly_skipped: vec![],
            vault: None,
        }
    }

    /// Fake executor: each job waits for a release signal (unless `auto`), records start/end
    /// with its vault, and returns a scripted outcome.
    struct Fake {
        log: Mutex<Vec<String>>,
        concurrent: AtomicUsize,
        max_concurrent: AtomicUsize,
        outcomes: Mutex<HashMap<String, VecDeque<Outcome>>>,
        /// Conflicts reported by the next run of a vault.
        conflicts: Mutex<HashMap<String, Vec<Conflict>>>,
        gate: tokio::sync::Semaphore,
        auto: bool,
    }

    impl Fake {
        fn new(auto: bool) -> Arc<Self> {
            Arc::new(Self {
                log: Mutex::new(vec![]),
                concurrent: AtomicUsize::new(0),
                max_concurrent: AtomicUsize::new(0),
                outcomes: Mutex::new(HashMap::new()),
                conflicts: Mutex::new(HashMap::new()),
                gate: tokio::sync::Semaphore::new(0),
                auto,
            })
        }
        fn script(&self, vault: &str, o: &[Outcome]) {
            self.outcomes
                .lock()
                .unwrap()
                .entry(vault.into())
                .or_default()
                .extend(o.iter().copied());
        }
        fn release(&self) {
            self.gate.add_permits(1);
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    fn tag(job: &Job) -> String {
        match job.vault() {
            Some(v) => format!("{}:{v}", job.label()),
            None => job.label().to_string(),
        }
    }

    impl Executor for Fake {
        async fn execute(&self, job: Job, mut ctx: ExecCtx) -> JobResult {
            let n = self.concurrent.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_concurrent.fetch_max(n, Ordering::SeqCst);
            self.log
                .lock()
                .unwrap()
                .push(format!("start {}", tag(&job)));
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
                let v = job.vault().unwrap_or("").to_string();
                self.outcomes
                    .lock()
                    .unwrap()
                    .get_mut(&v)
                    .and_then(|q| q.pop_front())
                    .unwrap_or(Outcome::Success)
            };
            self.log.lock().unwrap().push(format!("end {}", tag(&job)));
            self.concurrent.fetch_sub(1, Ordering::SeqCst);
            match job {
                Job::Validate(_) => JobResult::Validation(ValidationReport::default()),
                Job::List(_) => JobResult::Listing(Ok(vec![])),
                Job::DeleteRemote(_) => JobResult::Deleted(Ok(())),
                Job::Preview { .. } => {
                    JobResult::Preview(summary(&job, outcome), Preview::default())
                }
                _ => {
                    let mut s = summary(&job, outcome);
                    let v = job.vault().unwrap_or("").to_string();
                    s.conflicts = self
                        .conflicts
                        .lock()
                        .unwrap()
                        .remove(&v)
                        .unwrap_or_default();
                    JobResult::Run(s)
                }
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
        saved: Arc<Mutex<HashMap<String, State>>>,
        interval: Arc<Mutex<HashMap<String, Duration>>>,
        /// Conflict copies the user deleted (`conflict_copy_exists` is false for them).
        gone: Arc<Mutex<HashSet<String>>>,
        /// The vaults' current fingerprint (filters and settings).
        fp: Arc<Mutex<String>>,
    }

    fn initialized_state() -> State {
        State {
            initialized: true,
            baseline_fingerprint: Some("fp".into()),
            ..State::default()
        }
    }

    fn rig_with(auto: bool, vaults: &[(&str, State)]) -> Rig {
        let fake = Fake::new(auto);
        let clock = Arc::new(FakeClock(Mutex::new(
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000),
        )));
        let events = Arc::new(Mutex::new(vec![]));
        let saved: Arc<Mutex<HashMap<String, State>>> = Arc::new(Mutex::new(
            vaults
                .iter()
                .map(|(id, st)| (id.to_string(), st.clone()))
                .collect(),
        ));
        let interval = Arc::new(Mutex::new(
            vaults
                .iter()
                .map(|(id, _)| (id.to_string(), Duration::from_secs(300)))
                .collect::<HashMap<_, _>>(),
        ));
        let ids: Vec<String> = vaults.iter().map(|(id, _)| id.to_string()).collect();
        let gone: Arc<Mutex<HashSet<String>>> = Arc::default();
        let gone2 = gone.clone();
        let fp = Arc::new(Mutex::new("fp".to_string()));
        let fp2 = fp.clone();
        let (e2, s2, s3, i2) = (
            events.clone(),
            saved.clone(),
            saved.clone(),
            interval.clone(),
        );
        let hooks = Hooks {
            vaults: Box::new(move || ids.clone()),
            load_state: Box::new(move |id| s3.lock().unwrap().get(id).cloned().unwrap_or_default()),
            save_state: Box::new(move |id, s| {
                s2.lock().unwrap().insert(id.to_string(), s.clone());
            }),
            emit: Arc::new(move |e| e2.lock().unwrap().push(e)),
            interval: Box::new(move |id, open| {
                if open {
                    i2.lock().unwrap()[id]
                } else {
                    CLOSED_INTERVAL
                }
            }),
            fingerprint: Box::new(move |_| Some(fp2.lock().unwrap().clone())),
            conflict_copy_exists: Box::new(move |_, p| !gone2.lock().unwrap().contains(p)),
        };
        let h = spawn(
            fake.clone(),
            clock.clone(),
            hooks,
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
            gone,
            fp,
        }
    }

    fn rig(auto: bool, state: State) -> Rig {
        rig_with(auto, &[("v", state)])
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    fn sync(v: &str, k: SyncKind) -> Job {
        Job::Sync(v.into(), k)
    }

    #[tokio::test]
    async fn periodic_tick_during_run_is_skipped() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Manual));
        settle().await;
        let res = r.h.request(sync("v", SyncKind::Periodic)).await;
        assert_eq!(res, JobResult::Rejected(Rejection::Skipped));
        assert!(r
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, CoordEvent::TickSkipped(_))));
        r.fake.release();
        settle().await;
        assert_eq!(r.fake.log(), vec!["start manual:v", "end manual:v"]);
        assert_eq!(r.fake.max_concurrent.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn double_sync_now_runs_exactly_one_more() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Periodic));
        settle().await;
        r.h.submit(sync("v", SyncKind::Manual));
        r.h.submit(sync("v", SyncKind::Manual));
        settle().await;
        for _ in 0..3 {
            r.fake.release();
            settle().await;
        }
        assert_eq!(
            r.fake.log(),
            vec![
                "start periodic:v",
                "end periodic:v",
                "start manual:v",
                "end manual:v"
            ]
        );
    }

    /// Two pre-launch requests merged into one run both get its result (design D15): the
    /// second launch opens Obsidian instead of seeing a "merged" rejection.
    #[tokio::test]
    async fn merged_requests_share_the_run_result() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Periodic));
        settle().await;
        let h1 = r.h.clone();
        let h2 = r.h.clone();
        let a = tokio::spawn(async move { h1.request(sync("v", SyncKind::PreLaunch)).await });
        let b = tokio::spawn(async move { h2.request(sync("v", SyncKind::PreLaunch)).await });
        settle().await;
        for _ in 0..3 {
            r.fake.release();
            settle().await;
        }
        let (a, b) = (a.await.unwrap(), b.await.unwrap());
        assert!(
            matches!(&a, JobResult::Run(s) if s.outcome == Outcome::Success),
            "{a:?}"
        );
        assert_eq!(a, b);
        assert_eq!(
            r.fake.log(),
            vec![
                "start periodic:v",
                "end periodic:v",
                "start manual:v",
                "end manual:v"
            ]
        );
    }

    #[tokio::test]
    async fn obsidian_closes_mid_periodic_runs_final_next() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Periodic));
        settle().await;
        r.h.submit(sync("v", SyncKind::Manual));
        r.h.submit(sync("v", SyncKind::Final)); // Final outranks the queued Manual
        settle().await;
        r.fake.release();
        settle().await;
        r.fake.release();
        settle().await;
        assert_eq!(
            r.fake.log(),
            vec![
                "start periodic:v",
                "end periodic:v",
                "start final:v",
                "end final:v"
            ]
        );
    }

    #[tokio::test]
    async fn try_again_resumes_or_pauses_again() {
        let mut st = initialized_state();
        st.paused = Some(PauseReason::NeedsResync);
        let r = rig(true, st);
        r.fake.outcomes.lock().unwrap().insert(
            "v".into(),
            VecDeque::from([Outcome::NeedsResync, Outcome::Success]),
        );
        settle().await;
        let paused = || r.h.status().vault("v").unwrap().paused;
        // Still failing: paused again.
        let res = r.h.retry("v").await;
        assert!(
            matches!(&res, Some(JobResult::Run(s)) if s.outcome == Outcome::NeedsResync),
            "{res:?}"
        );
        settle().await;
        assert_eq!(paused(), Some(PauseReason::NeedsResync));
        // Fixed: resumed, without a resync.
        let res = r.h.retry("v").await;
        assert!(matches!(&res, Some(JobResult::Run(s)) if s.outcome == Outcome::Success));
        settle().await;
        assert_eq!(paused(), None);
        assert_eq!(r.saved.lock().unwrap()["v"].paused, None);
        // Nothing to retry on a vault that is not paused.
        assert_eq!(r.h.retry("v").await, None);
    }

    fn paused_by(cause: crate::rclone::errors::MatchedCause) -> State {
        let mut last = summary(&sync("v", SyncKind::Periodic), Outcome::NeedsResync);
        last.cause = Some(cause);
        State {
            paused: Some(PauseReason::NeedsResync),
            last_outcome: Some(last),
            ..initialized_state()
        }
    }

    fn baseline_missing() -> crate::rclone::errors::MatchedCause {
        let line = "cannot find prior Path1 or Path2 listings";
        crate::rclone::errors::match_lines([line]).unwrap()
    }

    #[tokio::test]
    async fn an_unfinished_sync_resumes_at_startup() {
        // As saved by earlier versions: the generic cause.
        let r = rig(true, paused_by(crate::rclone::errors::baseline_lost("")));
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().paused, None);
        assert_eq!(r.saved.lock().unwrap()["v"].paused, None);
        let res = r.h.request(sync("v", SyncKind::PreLaunch)).await;
        assert!(matches!(res, JobResult::Run(s) if s.outcome == Outcome::Success));
        // Only a resync helps here, and the user must confirm it.
        let r = rig(true, paused_by(baseline_missing()));
        settle().await;
        let paused = r.h.status().vault("v").unwrap().paused;
        assert_eq!(paused, Some(PauseReason::NeedsResync));
    }

    #[tokio::test]
    async fn an_unfinished_sync_resumes_after_an_hour() {
        let r = rig(true, initialized_state());
        settle().await;
        let paused = || r.h.status().vault("v").unwrap().paused;
        let next = VecDeque::from([Outcome::NeedsResync]);
        r.fake.outcomes.lock().unwrap().insert("v".into(), next);
        r.h.request(sync("v", SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(paused(), Some(PauseReason::NeedsResync));
        let runs = r.fake.log().len();
        r.clock.advance(RESUME_AFTER - Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), runs, "not yet");
        r.clock.advance(Duration::from_secs(1));
        settle().await;
        assert_eq!(paused(), None);
        assert_eq!(r.fake.log().len(), runs + 2, "{:?}", r.fake.log());
    }

    #[test]
    fn what_resumes_by_itself() {
        let file = || crate::rclone::errors::file_failed("a.md", "");
        assert!(resumes_by_itself(&paused_by(file())));
        assert!(!resumes_by_itself(&paused_by(baseline_missing())));
        for s in [
            State {
                paused: Some(PauseReason::SafetyStop),
                ..paused_by(file())
            },
            State {
                initialized: false,
                ..paused_by(file())
            },
            State {
                paused: None,
                ..paused_by(file())
            },
        ] {
            assert!(!resumes_by_itself(&s));
        }
    }

    #[tokio::test]
    async fn try_again_is_only_for_a_lost_baseline() {
        for (initialized, reason) in [
            (true, PauseReason::SafetyStop),
            (true, PauseReason::BaselineChanged),
            // The first resync never completed: there is no baseline to restore.
            (false, PauseReason::NeedsResync),
        ] {
            let mut st = if initialized {
                initialized_state()
            } else {
                State::default()
            };
            st.paused = Some(reason);
            let r = rig(true, st);
            settle().await;
            assert_eq!(r.h.retry("v").await, None, "{reason:?}");
            assert_eq!(r.h.status().vault("v").unwrap().paused, Some(reason));
        }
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
                r.h.request(sync("v", k)).await,
                JobResult::Rejected(Rejection::Paused(PauseReason::NeedsResync))
            );
        }
        assert!(matches!(
            r.h.request(Job::Preview {
                vault: "v".into(),
                resync: true
            })
            .await,
            JobResult::Preview(..)
        ));
        assert!(
            matches!(r.h.request(Job::Resync("v".into())).await, JobResult::Run(s) if s.outcome == Outcome::Success)
        );
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().paused, None);
        let saved = r.saved.lock().unwrap()["v"].clone();
        assert!(saved.initialized && saved.paused.is_none());
        assert!(matches!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }

    #[tokio::test]
    async fn interactive_jobs_queue_fifo() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Manual));
        settle().await;
        r.h.submit(Job::Preview {
            vault: "v".into(),
            resync: true,
        });
        r.h.submit(Job::Validate(ValidateArgs {
            profile_id: "p".into(),
            target: Default::default(),
            create_missing: false,
        }));
        r.h.submit(Job::List(ListArgs {
            account_id: "p".into(),
            path: "Obsidian".into(),
        }));
        settle().await;
        for _ in 0..4 {
            r.fake.release();
            settle().await;
        }
        assert_eq!(
            r.fake.log(),
            vec![
                "start manual:v",
                "end manual:v",
                "start preview:v",
                "end preview:v",
                "start validation",
                "end validation",
                "start listing",
                "end listing"
            ]
        );
    }

    fn conflict(p: &str, copies: &[&str]) -> Conflict {
        Conflict {
            path: p.into(),
            copies: copies.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn unresolved(r: &Rig) -> Vec<Conflict> {
        r.h.status()
            .vault("v")
            .unwrap()
            .unresolved_conflicts
            .clone()
    }

    #[tokio::test]
    async fn unresolved_conflicts_outlive_later_runs_until_copies_are_gone() {
        let r = rig(true, initialized_state());
        let c = conflict("Note.md", &["Note.conflict1.md", "Note.conflict2.md"]);
        r.fake
            .conflicts
            .lock()
            .unwrap()
            .insert("v".into(), vec![c.clone()]);
        r.fake
            .script("v", &[Outcome::SuccessWithConflicts, Outcome::Success]);
        r.h.request(sync("v", SyncKind::Manual)).await;
        r.h.request(sync("v", SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(unresolved(&r), vec![c.clone()]);
        assert_eq!(
            r.saved.lock().unwrap()["v"].unresolved_conflicts,
            Some(vec![c.clone()])
        );
        // One copy deleted: the conflict stays with the other one.
        r.gone.lock().unwrap().insert("Note.conflict2.md".into());
        r.h.refresh_conflicts("v");
        settle().await;
        assert_eq!(
            unresolved(&r),
            vec![conflict("Note.md", &["Note.conflict1.md"])]
        );
        // Both deleted: cleared at the end of the next run.
        r.gone.lock().unwrap().insert("Note.conflict1.md".into());
        r.h.request(sync("v", SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(unresolved(&r), vec![]);
    }

    #[tokio::test]
    async fn conflicts_of_a_failed_run_are_kept() {
        let r = rig(true, initialized_state());
        let c = conflict("Note.md", &["Note.conflict1.md"]);
        r.fake
            .conflicts
            .lock()
            .unwrap()
            .insert("v".into(), vec![c.clone()]);
        r.fake.script("v", &[Outcome::TransientError]);
        r.h.request(sync("v", SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(unresolved(&r), vec![c]);
    }

    #[tokio::test]
    async fn unresolved_conflicts_survive_a_restart_and_old_states_are_seeded() {
        let c = conflict("Note.md", &["Note.conflict1.md"]);
        // Saved by this version.
        let st = State {
            unresolved_conflicts: Some(vec![c.clone()]),
            ..initialized_state()
        };
        let r = rig(true, st);
        settle().await;
        assert_eq!(unresolved(&r), vec![c.clone()]);
        // Written before unresolved conflicts existed: seeded from the last run.
        let mut last = summary(
            &sync("v", SyncKind::Periodic),
            Outcome::SuccessWithConflicts,
        );
        last.conflicts = vec![c.clone()];
        let old = State {
            unresolved_conflicts: None,
            last_outcome: Some(last),
            ..initialized_state()
        };
        let r = rig(true, old);
        settle().await;
        assert_eq!(unresolved(&r), vec![c.clone()]);
        assert_eq!(
            r.saved.lock().unwrap()["v"].unresolved_conflicts,
            Some(vec![c])
        );
    }

    #[tokio::test]
    async fn pausing_outcomes_and_state_updates() {
        let r = rig(true, initialized_state());
        r.fake.script("v", &[Outcome::SafetyStop]);
        let res = r.h.request(sync("v", SyncKind::Manual)).await;
        assert!(matches!(res, JobResult::Run(s) if s.outcome == Outcome::SafetyStop));
        settle().await;
        assert_eq!(
            r.h.status().vault("v").unwrap().paused,
            Some(PauseReason::SafetyStop)
        );
        assert_eq!(
            r.saved.lock().unwrap()["v"].paused,
            Some(PauseReason::SafetyStop)
        );
        assert!(matches!(
            r.h.request(Job::ForceDeletions("v".into())).await,
            JobResult::Run(_)
        ));
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().paused, None);
    }

    #[tokio::test]
    async fn transient_counter_and_quota_retry() {
        let r = rig(true, initialized_state());
        r.fake.script(
            "v",
            &[
                Outcome::TransientError,
                Outcome::TransientError,
                Outcome::TransientError,
                Outcome::Success,
                Outcome::QuotaExceeded,
            ],
        );
        let mut counters = vec![];
        for _ in 0..4 {
            r.h.request(sync("v", SyncKind::Periodic)).await;
            settle().await;
            counters.push(r.h.status().vault("v").unwrap().consecutive_transient);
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
        r.h.request(sync("v", SyncKind::Periodic)).await;
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().paused, None);
        assert!(matches!(
            r.h.request(sync("v", SyncKind::Periodic)).await,
            JobResult::Run(_)
        ));
    }

    #[tokio::test]
    async fn scheduler_interval_from_last_run_end_idle_while_obsidian_is_closed() {
        let r = rig(true, initialized_state());
        r.h.request(sync("v", SyncKind::PreLaunch)).await;
        settle().await;
        // Obsidian closed: one sync every closed interval.
        r.clock.advance(CLOSED_INTERVAL - Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), 2);
        r.clock.advance(Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), 4, "{:?}", r.fake.log());
        assert_eq!(r.fake.log()[2], "start periodic:v");
        // Obsidian running: the vault's own interval, from the end of the last run.
        r.h.set_obsidian_running(true);
        settle().await;
        assert_eq!(r.fake.log().len(), 4, "{:?}", r.fake.log());
        r.clock.advance(Duration::from_secs(299));
        settle().await;
        assert_eq!(r.fake.log().len(), 4);
        r.clock.advance(Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), 6);
        r.interval
            .lock()
            .unwrap()
            .insert("v".into(), Duration::from_secs(900));
        r.h.config_changed();
        r.clock.advance(Duration::from_secs(600));
        settle().await;
        assert_eq!(r.fake.log().len(), 6);
        r.clock.advance(Duration::from_secs(300));
        settle().await;
        assert_eq!(r.fake.log().len(), 8);
        r.h.set_paused("v", Some(PauseReason::BaselineChanged));
        r.clock.advance(Duration::from_secs(3600));
        settle().await;
        assert_eq!(r.fake.log().len(), 8);
    }

    #[tokio::test]
    async fn retire_drops_queued_jobs_waits_for_the_run_and_blocks_syncs() {
        let r = rig_with(
            false,
            &[("v", initialized_state()), ("w", initialized_state())],
        );
        // v is running, a Manual sync of v is queued behind it.
        let h = r.h.clone();
        let running = tokio::spawn(async move { h.request(sync("v", SyncKind::Manual)).await });
        settle().await;
        let h = r.h.clone();
        let queued = tokio::spawn(async move { h.request(sync("v", SyncKind::Manual)).await });
        settle().await;
        let h = r.h.clone();
        let retired = tokio::spawn(async move { h.retire("v").await });
        settle().await;
        assert_eq!(
            queued.await.unwrap(),
            JobResult::Rejected(Rejection::Retiring)
        );
        assert!(!retired.is_finished(), "waits for the active run");
        r.fake.release();
        settle().await;
        assert!(retired.await.unwrap());
        assert!(matches!(running.await.unwrap(), JobResult::Run(_)));
        assert_eq!(
            r.h.status().vault("v").unwrap().paused,
            Some(PauseReason::Deleting)
        );
        // Nothing but the remote deletion runs for v; other vaults keep syncing.
        assert_eq!(
            r.h.request(Job::Resync("v".into())).await,
            JobResult::Rejected(Rejection::Paused(PauseReason::Deleting))
        );
        let h = r.h.clone();
        let other = tokio::spawn(async move { h.request(sync("w", SyncKind::Manual)).await });
        settle().await;
        r.fake.release();
        assert!(matches!(other.await.unwrap(), JobResult::Run(_)));
        let h = r.h.clone();
        let del = tokio::spawn(async move { h.request(Job::DeleteRemote("v".into())).await });
        settle().await;
        r.fake.release();
        assert_eq!(del.await.unwrap(), JobResult::Deleted(Ok(())));
    }

    #[tokio::test]
    async fn delete_remote_needs_retire_and_unretire_resumes() {
        let r = rig(true, initialized_state());
        assert_eq!(
            r.h.request(Job::DeleteRemote("v".into())).await,
            JobResult::Rejected(Rejection::NotConfigured)
        );
        assert!(r.h.retire("v").await);
        assert!(!r.h.retire("unknown").await);
        r.h.unretire("v");
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().paused, None);
        assert!(matches!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }

    #[tokio::test]
    async fn last_success_survives_a_later_failure() {
        let r = rig(true, initialized_state());
        r.fake
            .script("v", &[Outcome::Success, Outcome::TransientError]);
        r.h.request(sync("v", SyncKind::Manual)).await;
        settle().await;
        let first = r.h.status().vault("v").unwrap().last_success_at.clone();
        assert!(first.is_some());
        assert_eq!(r.saved.lock().unwrap()["v"].last_success_at, first);
        r.clock.advance(Duration::from_secs(60));
        r.h.request(sync("v", SyncKind::Manual)).await;
        settle().await;
        assert_eq!(r.h.status().vault("v").unwrap().last_success_at, first);
    }

    #[tokio::test]
    async fn failed_final_sync_retries_each_interval() {
        let r = rig(true, initialized_state());
        r.fake
            .script("v", &[Outcome::TransientError, Outcome::Success]);
        r.h.request(sync("v", SyncKind::Final)).await;
        settle().await;
        assert!(r.h.status().vault("v").unwrap().final_retry_pending);
        r.clock.advance(Duration::from_secs(300));
        settle().await;
        assert_eq!(
            r.fake.log(),
            vec![
                "start final:v",
                "end final:v",
                "start final:v",
                "end final:v"
            ]
        );
        assert!(!r.h.status().vault("v").unwrap().final_retry_pending);
        // Retry done: back to the closed interval.
        r.clock.advance(CLOSED_INTERVAL - Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log().len(), 4);
        r.clock.advance(Duration::from_secs(1));
        settle().await;
        assert_eq!(r.fake.log()[4], "start periodic:v");
    }

    #[tokio::test]
    async fn quit_waits_then_terminates_then_final() {
        let r = rig(false, initialized_state());
        r.h.submit(sync("v", SyncKind::Periodic));
        settle().await;
        let h = r.h.clone();
        let q = tokio::spawn(async move { h.quit(true, Duration::from_millis(200)).await });
        settle().await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        r.fake.release();
        tokio::time::timeout(Duration::from_secs(5), q)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            r.fake.log(),
            vec![
                "start periodic:v",
                "end periodic:v",
                "start final:v",
                "end final:v"
            ]
        );
        assert!(r.events.lock().unwrap().iter().any(|e| matches!(e,
            CoordEvent::RunFinished { summary, .. } if summary.outcome == Outcome::Cancelled)));
        assert_eq!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::ShuttingDown)
        );
    }

    #[tokio::test]
    async fn quit_idle_with_obsidian_open_runs_final() {
        let r = rig(true, initialized_state());
        r.h.set_obsidian_running(true);
        r.h.quit(true, Duration::from_secs(60)).await;
        assert_eq!(r.fake.log(), vec!["start final:v", "end final:v"]);
    }

    #[tokio::test]
    async fn resume_after_quit_accepts_jobs_again() {
        let r = rig(true, initialized_state());
        r.h.quit(false, Duration::from_secs(60)).await;
        assert_eq!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::ShuttingDown)
        );
        r.h.resume();
        settle().await;
        assert!(!r.h.status().quitting);
        assert!(matches!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }

    /// A filter change while a resync runs: the baseline records the settings the run used,
    /// so the vault asks for another resync instead of trusting a mismatched baseline.
    #[tokio::test]
    async fn filters_changed_during_resync_need_another_resync() {
        let r = rig(false, State::default());
        r.h.submit(Job::Resync("v".into()));
        settle().await;
        *r.fp.lock().unwrap() = "fp-new".into();
        r.h.config_changed();
        settle().await;
        r.fake.release();
        settle().await;
        let saved = r.saved.lock().unwrap()["v"].clone();
        assert_eq!(saved.baseline_fingerprint.as_deref(), Some("fp"));
        assert_eq!(saved.paused, Some(PauseReason::BaselineChanged));
        assert!(!r.h.status().vault("v").unwrap().initialized);
        // Without a change, the resync's baseline matches and the vault is ready.
        r.h.submit(Job::Resync("v".into()));
        settle().await;
        r.fake.release();
        settle().await;
        let saved = r.saved.lock().unwrap()["v"].clone();
        assert_eq!(saved.baseline_fingerprint.as_deref(), Some("fp-new"));
        assert_eq!(saved.paused, None);
        assert!(r.h.status().vault("v").unwrap().initialized);
    }

    #[tokio::test]
    async fn uninitialized_rejects_sync_until_resync() {
        let r = rig(true, State::default());
        assert_eq!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::Paused(PauseReason::NeedsResync))
        );
        r.h.request(Job::Resync("v".into())).await;
        settle().await;
        assert!(r.h.status().vault("v").unwrap().initialized);
        assert!(matches!(
            r.h.request(sync("v", SyncKind::Manual)).await,
            JobResult::Run(_)
        ));
    }

    // ---- multi-vault (vault-library spec) ----

    #[tokio::test]
    async fn two_vaults_never_overlap_and_run_in_order() {
        let r = rig_with(
            false,
            &[("a", initialized_state()), ("b", initialized_state())],
        );
        r.h.submit(sync("a", SyncKind::Manual));
        settle().await;
        r.h.submit(sync("b", SyncKind::Manual));
        r.h.submit(sync("a", SyncKind::Manual));
        settle().await;
        for _ in 0..3 {
            r.fake.release();
            settle().await;
        }
        assert_eq!(
            r.fake.log(),
            vec![
                "start manual:a",
                "end manual:a",
                "start manual:b",
                "end manual:b",
                "start manual:a",
                "end manual:a"
            ]
        );
        assert_eq!(r.fake.max_concurrent.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn paused_vault_does_not_block_another() {
        let r = rig_with(
            true,
            &[("a", initialized_state()), ("b", initialized_state())],
        );
        r.fake.script("a", &[Outcome::SafetyStop]);
        r.h.request(sync("a", SyncKind::Manual)).await;
        settle().await;
        assert_eq!(
            r.h.status().vault("a").unwrap().paused,
            Some(PauseReason::SafetyStop)
        );
        assert_eq!(r.h.status().vault("b").unwrap().paused, None);
        assert!(matches!(
            r.h.request(sync("b", SyncKind::Manual)).await,
            JobResult::Run(s) if s.outcome == Outcome::Success
        ));
        assert!(matches!(
            r.h.request(sync("a", SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::Paused(PauseReason::SafetyStop))
        ));
    }

    #[tokio::test]
    async fn two_vaults_with_different_intervals() {
        let r = rig_with(
            true,
            &[("a", initialized_state()), ("b", initialized_state())],
        );
        r.interval
            .lock()
            .unwrap()
            .insert("b".into(), Duration::from_secs(900));
        r.h.set_obsidian_running(true);
        settle().await; // first tick: deadlines count from now
        r.clock.advance(Duration::from_secs(300));
        settle().await;
        assert_eq!(r.fake.log(), vec!["start periodic:a", "end periodic:a"]);
        r.clock.advance(Duration::from_secs(600));
        settle().await;
        let log = r.fake.log();
        assert!(log.contains(&"start periodic:b".to_string()), "{log:?}");
        assert_eq!(
            log.iter()
                .filter(|l| l.starts_with("start periodic:a"))
                .count(),
            2,
            "{log:?}"
        );
    }

    #[tokio::test]
    async fn quit_runs_final_for_every_vault_last_used_first() {
        let r = rig_with(
            true,
            &[("b", initialized_state()), ("a", initialized_state())],
        );
        r.h.set_obsidian_running(true);
        r.h.quit(true, Duration::from_secs(60)).await;
        assert_eq!(
            r.fake.log(),
            vec![
                "start final:b",
                "end final:b",
                "start final:a",
                "end final:a"
            ]
        );
    }

    #[tokio::test]
    async fn unknown_vault_rejected() {
        let r = rig(true, initialized_state());
        assert_eq!(
            r.h.request(sync("nope", SyncKind::Manual)).await,
            JobResult::Rejected(Rejection::NotConfigured)
        );
    }
}
