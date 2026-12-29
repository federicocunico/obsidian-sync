//! The real [`Executor`]: turns coordinator jobs into rclone runs, classifies them and records
//! them (design D5, D7).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::accumulator::{Accumulator, FailedFile, Phase};
use super::classify::{
    classify, file_is_the_problem, Classification, Outcome, PostScan, Preview, RunSummary,
    Termination,
};
use super::coordinator::{
    ExecCtx, Executor, Job, JobResult, ListArgs, Progress, Rejection, RemoteEntry, SyncKind,
};
use super::preflight::{self, Hazard, HazardKind, ScanOptions};
use super::runs::RunLog;
use super::skips::{Skipped, Skips};
use crate::accounts::validate::{self, StepResult, ValidateContext};
use crate::config::filters::ALWAYS_EXCLUDED;
use crate::rclone::args::{self, BisyncOpts, BisyncPaths};
use crate::rclone::errors::MatchedCause;
use crate::rclone::events::RcloneEvent;
use crate::rclone::runner::{Engine, RunSpec, STALL_TIMEOUT};

/// Everything a bisync run needs, resolved from the current configuration.
#[derive(Debug, Clone)]
pub struct SyncContext {
    pub vault: PathBuf,
    /// e.g. `p_<id>:Obsidian/Vault`
    pub remote: String,
    pub filters_file: PathBuf,
    pub workdir: PathBuf,
    pub cache_dir: PathBuf,
    /// Default + user exclusion patterns (for the hazard scan and file counts).
    pub excludes: Vec<String>,
    pub windows: bool,
    /// Provider file size limit and its name: bigger files are skipped and reported.
    pub max_file: Option<(u64, String)>,
}

/// What a remote listing needs.
#[derive(Debug, Clone)]
pub struct ListContext {
    /// `p_<id>:<path>` of the folder to list.
    pub remote: String,
    /// The listed folder, relative to the account base (prefix of the returned paths).
    pub base: String,
}

/// What `DeleteRemote` purges.
#[derive(Debug, Clone)]
pub struct DeleteContext {
    /// `p_<id>:<vault path>`.
    pub remote: String,
    /// Google Drive (trash forced on).
    pub drive: bool,
}

/// May `vault_path` be purged on an account whose vault folder is `root_path`? Only a folder
/// strictly inside the vault folder, never the vault folder itself.
pub fn deletable_remote_path(root_path: &str, vault_path: &str) -> bool {
    let root = root_path.trim_matches('/');
    let p = vault_path.trim_matches('/');
    !p.is_empty()
        && !p.split('/').any(|s| s.is_empty() || s == "." || s == "..")
        && (root.is_empty() || p.starts_with(&format!("{root}/")))
}

/// A token the app refreshes itself before a job (public PKCE clients, design D3).
#[derive(Debug, Clone)]
pub struct TokenRefresh {
    pub provider: crate::accounts::pkce::Provider,
    pub client_id: String,
    pub conf_path: PathBuf,
    pub section: String,
}

pub trait ContextProvider: Send + Sync + 'static {
    /// The token to refresh before `job`, if its account uses the app's public client.
    fn token_refresh(&self, _job: &Job) -> Option<TokenRefresh> {
        None
    }
    fn sync_context(&self, vault_id: &str) -> Result<SyncContext, Rejection>;
    fn list_context(&self, args: &ListArgs) -> Result<ListContext, Rejection>;
    /// The vault's remote folder to purge, after the path guard (vault-deletion spec).
    fn delete_context(&self, _vault_id: &str) -> Result<DeleteContext, Rejection> {
        Err(Rejection::NotConfigured)
    }
    fn validate_context(
        &self,
        args: &super::coordinator::ValidateArgs,
    ) -> Result<ValidateContext, String>;
}

pub struct EngineExecutor<E: Engine, P: ContextProvider> {
    pub engine: Arc<E>,
    pub provider: Arc<P>,
    pub runlog: Arc<RunLog>,
    pub on_step: Arc<dyn Fn(StepResult) + Send + Sync>,
    pub skips: Skips,
}

/// At most this many bisync runs for one sync: the first, one more in case the problem was
/// momentary, and two without the files that fail.
const MAX_RUNS: usize = 4;

struct BisyncRun {
    summary: RunSummary,
    preview: Option<Preview>,
    failed: Vec<FailedFile>,
}

fn now_rfc3339(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()
}

/// Refresh the stored token when it expires soon. Failures are logged and the run goes on:
/// a revoked token then surfaces as the run's authentication error.
pub async fn refresh_token_if_needed<E: Engine>(engine: &E, r: &TokenRefresh) {
    use crate::accounts::pkce;
    use crate::config::rclone_conf;
    let Some(token) = rclone_conf::get_key(&r.conf_path, &r.section, "token") else {
        return;
    };
    if !pkce::needs_refresh(&token, SystemTime::now()) {
        return;
    }
    match pkce::refresh(r.provider, &r.client_id, &token).await {
        Ok(new) => {
            let (path, section) = (r.conf_path.clone(), r.section.clone());
            let res = engine
                .with_lock(move || rclone_conf::set_key(&path, &section, "token", &new))
                .await;
            if let Err(e) = res {
                log::error!("could not store the refreshed token of {}: {e}", r.section);
            } else {
                log::info!("refreshed the token of {}", r.section);
            }
        }
        Err(e) => log::warn!("token refresh for {} failed: {e}", r.section),
    }
}

impl<E: Engine, P: ContextProvider> Executor for EngineExecutor<E, P> {
    async fn execute(&self, job: Job, ctx: ExecCtx) -> JobResult {
        if let Some(r) = self.provider.token_refresh(&job) {
            refresh_token_if_needed(&*self.engine, &r).await;
        }
        match &job {
            Job::Validate(a) => match self.provider.validate_context(a) {
                Ok(vctx) => JobResult::Validation(
                    validate::run(
                        &*self.engine,
                        &self.runlog,
                        vctx,
                        a.create_missing,
                        self.on_step.clone(),
                        ctx.cancel,
                    )
                    .await,
                ),
                Err(e) => {
                    log::warn!("validation not possible: {e}");
                    JobResult::Rejected(Rejection::NotConfigured)
                }
            },
            Job::List(a) => match self.provider.list_context(a) {
                Ok(lctx) => JobResult::Listing(list_remote(&*self.engine, &lctx, ctx).await),
                Err(r) => JobResult::Rejected(r),
            },
            Job::DeleteRemote(v) => match self.provider.delete_context(v) {
                Ok(dctx) => JobResult::Deleted(purge_remote(&*self.engine, &dctx, ctx).await),
                Err(r) => JobResult::Rejected(r),
            },
            Job::Sync(..) | Job::Resync(_) | Job::ForceDeletions(_) | Job::Preview { .. } => {
                let vault = job.vault().unwrap_or_default().to_string();
                let sctx = match self.provider.sync_context(&vault) {
                    Ok(c) => c,
                    Err(r) => return JobResult::Rejected(r),
                };
                let opts = match job {
                    Job::Resync(_) => BisyncOpts {
                        resync: true,
                        ..Default::default()
                    },
                    Job::ForceDeletions(_) => BisyncOpts {
                        force: true,
                        ..Default::default()
                    },
                    Job::Preview { resync, .. } => BisyncOpts {
                        resync,
                        dry_run: true,
                        ..Default::default()
                    },
                    _ => BisyncOpts::default(),
                };
                let opts = BisyncOpts {
                    max_size: sctx.max_file.as_ref().map(|(n, _)| *n),
                    ..opts
                };
                let run = self.until_synced(&job, &vault, &sctx, opts, ctx).await;
                let (summary, preview) = (run.summary, run.preview);
                match preview {
                    Some(p) => JobResult::Preview(summary, p),
                    None => JobResult::Run(summary),
                }
            }
        }
    }
}

impl<E: Engine, P: ContextProvider> EngineExecutor<E, P> {
    /// Run a bisync job. One file that cannot be synced makes bisync give up on the whole run
    /// and drop its baseline, so a sync or resync is repeated (design D3): once as it is, then
    /// without the files that keep failing. The rest of the vault always gets synced.
    ///
    /// At once, not at the next interval: files the failed run uploaded are not in the baseline
    /// that `--recover` restores, so a note edited again in the meantime would end up as two
    /// conflict copies.
    async fn until_synced(
        &self,
        job: &Job,
        vault: &str,
        sctx: &SyncContext,
        opts: BisyncOpts,
        ctx: ExecCtx,
    ) -> BisyncRun {
        let root = &sctx.vault;
        let mut skip = self.skips.current(vault, root);
        let mut run = self.bisync(job, sctx, opts, &skip, ctx.clone()).await;
        let mut new = vec![];
        // Not after "Confirm deletions": against the older baseline that `--recover` restores,
        // a forced run could delete more than the user confirmed.
        let repeat = matches!(job, Job::Sync(..) | Job::Resync(_));
        for n in 2..=MAX_RUNS {
            if !repeat || !worth_recovering(&run.summary) {
                break;
            }
            let leave_out: Vec<FailedFile> = (run.failed.iter())
                .filter(|f| f.name_refused() || (n > 2 && file_is_the_problem(f)))
                .cloned()
                .collect();
            if n > 2 && leave_out.is_empty() {
                break;
            }
            log::info!(
                "sync of {vault} did not finish ({}): run {n}, leaving out {} more file(s)",
                display_cause(&run.summary),
                leave_out.len()
            );
            new.extend(self.skips.add(vault, root, &leave_out));
            if !leave_out.is_empty() {
                skip = self.skips.current(vault, root);
            }
            let next = self.bisync(job, sctx, opts, &skip, ctx.clone()).await;
            let stuck = cannot_recover(&next.summary);
            run = BisyncRun {
                summary: after_recovery(run.summary, next.summary),
                ..next
            };
            if stuck {
                break;
            }
        }
        run.summary.newly_skipped = new;
        if repeat && run.summary.outcome.is_success() {
            self.skips.succeeded(vault);
            if matches!(job, Job::Resync(_)) {
                // rclone keeps a backup of the baseline only from the first normal sync on.
                // Until then a failed sync could not recover without another resync.
                let plain = BisyncOpts {
                    resync: false,
                    ..opts
                };
                let sync = Job::Sync(vault.to_string(), SyncKind::Periodic);
                let s = self.bisync(&sync, sctx, plain, &skip, ctx).await.summary;
                if !s.outcome.is_success() {
                    log::warn!("sync after the resync of {vault}: {}", display_cause(&s));
                }
                super::conflicts::merge(&mut run.summary.conflicts, &s.conflicts);
            }
        }
        run
    }

    async fn bisync(
        &self,
        job: &Job,
        sctx: &SyncContext,
        opts: BisyncOpts,
        skip: &[Skipped],
        ctx: ExecCtx,
    ) -> BisyncRun {
        let id = uuid::Uuid::new_v4().to_string();
        let kind = job.label();
        let (log_file, log_path) = self.runlog.new_log_file(kind, &id);
        let started_at = SystemTime::now();
        let excludes: Vec<String> = (sctx.excludes.iter().cloned())
            .chain(ALWAYS_EXCLUDED.iter().map(|p| p.to_string()))
            .collect();
        let excluded = preflight::filter_matcher(&excludes);

        // The local vault must exist: a missing vault (unmounted drive) is a ConfigError, and
        // running bisync against it would look like a mass deletion.
        if !sctx.vault.is_dir() {
            let cause = crate::rclone::errors::match_lines(["local vault folder is missing"]);
            let summary = self.summary(
                id,
                kind,
                started_at,
                0,
                Classification {
                    outcome: Outcome::ConfigError,
                    cause,
                    warnings: vec![],
                    blocked: None,
                },
                &Accumulator::default(),
                vec![],
                log_file.clone(),
            );
            let summary = RunSummary {
                vault: job.vault().map(String::from),
                ..summary
            };
            let _ = std::fs::write(
                &log_path,
                format!("Vault folder not found: {}\n", sctx.vault.display()),
            );
            let _ = self.runlog.append(summary.clone());
            return BisyncRun {
                summary,
                preview: None,
                failed: vec![],
            };
        }

        let mut hazards: Vec<Hazard> = {
            let vault = sctx.vault.clone();
            let windows = sctx.windows;
            let excludes = excludes.clone();
            let max_file = sctx.max_file.clone();
            tokio::task::spawn_blocking(move || {
                let m = preflight::filter_matcher(&excludes);
                preflight::scan(
                    &vault,
                    &ScanOptions {
                        excluded: &m,
                        windows,
                        max_file: max_file.as_ref().map(|(n, p)| (*n, p.as_str())),
                    },
                )
            })
            .await
            .unwrap_or_default()
        };
        if !hazards.is_empty() || !skip.is_empty() {
            let mut text = String::new();
            if !hazards.is_empty() {
                text.push_str("Cross-OS filename hazards (reported, not renamed):\n");
            }
            for h in &hazards {
                text.push_str(&format!("  {} — {}\n", h.path, h.hint));
            }
            if !skip.is_empty() {
                text.push_str("Left out of this run:\n");
            }
            for f in skip {
                text.push_str(&format!("  {} — {}\n", f.path, f.hint));
            }
            let _ = std::fs::write(&log_path, text);
        }
        hazards.extend(skip.iter().map(|f| Hazard {
            path: f.path.clone(),
            kind: HazardKind::NotSynced,
            hint: f.hint.clone(),
        }));
        let skip: Vec<String> = skip.iter().map(|f| f.path.clone()).collect();

        // Conflict copies present before the run (design D3): those that appear during it are
        // the run's conflicts even when the log cannot be attributed.
        let snapshot = {
            let vault = sctx.vault.clone();
            let excludes = excludes.clone();
            move || {
                let m = preflight::filter_matcher(&excludes);
                preflight::conflict_files(&vault, &m)
            }
        };
        let before = if opts.dry_run {
            Default::default()
        } else {
            tokio::task::spawn_blocking(snapshot.clone())
                .await
                .unwrap_or_default()
        };

        let argv = args::bisync(
            &sctx.vault.to_string_lossy(),
            &sctx.remote,
            &BisyncPaths {
                workdir: &sctx.workdir,
                cache_dir: &sctx.cache_dir,
                filters_file: &sctx.filters_file,
                skip: &skip,
            },
            opts,
        );
        let progress = ctx.progress.clone();
        let label = kind.to_string();
        let sink = Arc::new(move |ev: &RcloneEvent, acc: &Accumulator| {
            if matches!(ev, RcloneEvent::Stats(_)) || acc.phase != Phase::Starting {
                let s = &acc.stats;
                progress(Progress {
                    job: label.clone(),
                    vault: None,
                    phase: acc.phase,
                    bytes: s.bytes,
                    total_bytes: s.total_bytes,
                    transfers: s.transfers,
                    total_transfers: s.total_transfers,
                    current_file: s.transferring.first().map(|t| t.name.clone()),
                });
            }
        });
        // Any bisync lock in our workdir is stale here: the coordinator runs one job at a time
        // and single-instance rules out a second app process. rclone v1.76 discards its
        // listings when it finds an *expired* lock (forcing a resync), but recovers cleanly
        // with --recover when the lock is simply gone, so remove it before running.
        // Unless an rclone left by an earlier session could not be stopped (design D14).
        let workdir = sctx.workdir.clone();
        self.engine.with_lock(|| ()).await;
        let removed = if self.engine.leftovers_alive() {
            log::warn!("an earlier rclone is still running: bisync locks are kept");
            vec![]
        } else {
            self.engine
                .with_lock(move || remove_stale_locks(&workdir))
                .await
        };
        if !removed.is_empty() {
            log::warn!("removed stale bisync lock(s) left by an interrupted run: {removed:?}");
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
                .and_then(|mut f| {
                    std::io::Write::write_all(
                        &mut f,
                        format!("Removed stale lock(s) from an interrupted run: {removed:?}\n")
                            .as_bytes(),
                    )
                });
        }
        let out = self
            .engine
            .run(RunSpec {
                log_path: Some(log_path.clone()),
                on_event: Some(sink),
                cancel: Some(ctx.cancel),
                stall_timeout: Some(STALL_TIMEOUT),
                ..RunSpec::new(argv)
            })
            .await;

        let term = out.term();
        let duration_ms = out.duration().as_millis() as u64;
        // After every real run, also a failed one: a run may rename conflict copies and fail
        // afterwards (conflict-tracking spec: conflicts from a failed run are kept).
        let found = if opts.dry_run || term == Termination::SpawnFailed {
            vec![]
        } else {
            let after = tokio::task::spawn_blocking(snapshot)
                .await
                .unwrap_or_default();
            super::conflicts::from_new_copies(&before, &after, &out.acc.real_conflicts())
        };
        let scan = PostScan {
            new_conflict_files: found.iter().flat_map(|c| c.copies.clone()).collect(),
        };
        let mut c = classify(term, &out.acc, &scan);
        if term == Termination::Cancelled {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .open(&log_path)
                .and_then(|mut f| {
                    std::io::Write::write_all(
                        &mut f,
                        b"-- interrupted: run was terminated before it finished\n",
                    )
                });
        }
        // Conflicts found only by the post-run snapshot still get listed, under their note.
        let mut acc = out.acc;
        let failed = acc.failed_files();
        super::conflicts::merge(&mut acc.conflicts, &found);
        if c.outcome == Outcome::EngineError && c.cause.is_none() {
            c.cause = Some(crate::rclone::errors::unrecognised(""));
        }
        let preview = opts.dry_run.then(|| {
            let excluded =
                |p: &str, dir: bool| excluded(p, dir) || skip.iter().any(|s| !dir && s == p);
            let (local_files, _) = preflight::count_files(&sctx.vault, &excluded);
            let overwritten = acc
                .downloads
                .names
                .iter()
                .filter(|n| sctx.vault.join(n).exists())
                .count() as u64;
            let unchanged = local_files.saturating_sub(acc.uploads.copies + overwritten);
            Preview {
                uploads: acc.uploads.clone(),
                downloads: acc.downloads.clone(),
                unchanged,
                local_files,
                both_sides_non_empty: local_files > 0
                    && (acc.downloads.copies > 0 || unchanged > 0 || overwritten > 0),
            }
        });
        // Names the local folder cannot hold apart, from bisync's own listing of the remote
        // (design D10): only after a real run, whose listing is current.
        if term == Termination::Exited(0) && !opts.dry_run {
            let workdir = sctx.workdir.clone();
            hazards.extend(
                tokio::task::spawn_blocking(move || super::listing::remote_collisions(&workdir))
                    .await
                    .unwrap_or_default(),
            );
        }
        let mut summary = self.summary(
            id,
            kind,
            started_at,
            duration_ms,
            c,
            &acc,
            hazards,
            log_file,
        );
        summary.preview = preview.clone();
        summary.vault = job.vault().map(String::from);
        let _ = self.runlog.append(summary.clone());
        BisyncRun {
            summary,
            preview,
            failed,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn summary(
        &self,
        id: String,
        kind: &str,
        started: SystemTime,
        duration_ms: u64,
        c: Classification,
        acc: &Accumulator,
        hazards: Vec<Hazard>,
        log_file: String,
    ) -> RunSummary {
        let _ = UNIX_EPOCH;
        RunSummary {
            id,
            kind: kind.into(),
            started_at: now_rfc3339(started),
            duration_ms,
            outcome: c.outcome,
            cause: c.cause,
            warnings: c.warnings,
            blocked: c.blocked,
            uploads: acc.uploads.copies,
            downloads: acc.downloads.copies,
            bytes: acc.stats.bytes,
            conflicts: acc.real_conflicts(),
            hazards,
            preview: None,
            log_file,
            newly_skipped: vec![],
            vault: None,
        }
    }
}

/// Purge a vault's remote folder (10-minute deadline, cancellable). A folder that is already
/// gone counts as deleted.
async fn purge_remote<E: Engine>(
    engine: &E,
    dctx: &DeleteContext,
    ctx: ExecCtx,
) -> Result<(), MatchedCause> {
    let out = engine
        .run(RunSpec {
            deadline: Some(std::time::Duration::from_secs(600)),
            cancel: Some(ctx.cancel),
            ..RunSpec::new(args::purge(&dctx.remote, dctx.drive))
        })
        .await;
    if out.term() == Termination::Exited(0) {
        return Ok(());
    }
    let cause = crate::rclone::errors::match_lines(out.acc.error_messages())
        .unwrap_or_else(|| crate::rclone::errors::unrecognised(&out.acc.errors.join("\n")));
    if cause.rule_id == "config_not_found" {
        return Ok(());
    }
    Err(cause)
}

/// List one remote folder two levels deep and mark the sub-folders that are Obsidian vaults
/// (they contain `.obsidian/`) (vault-browser spec: vault detection).
async fn list_remote<E: Engine>(
    engine: &E,
    lctx: &ListContext,
    ctx: ExecCtx,
) -> Result<Vec<RemoteEntry>, MatchedCause> {
    let out = engine
        .run(RunSpec {
            capture_stdout: true,
            deadline: Some(std::time::Duration::from_secs(120)),
            cancel: Some(ctx.cancel),
            ..RunSpec::new(args::lsjson_tree(&lctx.remote, 2))
        })
        .await;
    if out.term() != Termination::Exited(0) {
        let excerpt = out.acc.errors.join("\n");
        return Err(crate::rclone::errors::match_lines(out.acc.error_messages())
            .unwrap_or_else(|| crate::rclone::errors::unrecognised(&excerpt)));
    }
    parse_listing(&out.stdout, &lctx.base)
        .ok_or_else(|| crate::rclone::errors::unrecognised("unreadable listing"))
}

/// Turn `lsjson -R --max-depth 2` output into the first level of entries, with vault marks.
pub fn parse_listing(stdout: &str, base: &str) -> Option<Vec<RemoteEntry>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        path: String,
        name: String,
        #[serde(default)]
        size: i64,
        #[serde(default)]
        mod_time: Option<String>,
        is_dir: bool,
    }
    let items: Vec<Item> = serde_json::from_str(stdout.trim()).ok()?;
    let vaults: std::collections::HashSet<&str> = items
        .iter()
        .filter(|i| i.is_dir && i.name == ".obsidian")
        .filter_map(|i| i.path.rsplit_once('/').map(|(parent, _)| parent))
        .collect();
    // Newest real time per first-level folder: its own and its listed children's (design D1).
    let mut newest: std::collections::HashMap<&str, chrono::DateTime<chrono::Utc>> =
        std::collections::HashMap::new();
    for i in &items {
        let Some(t) = real_time(i.mod_time.as_deref()) else {
            continue;
        };
        let top = i.path.split('/').next().unwrap_or(&i.path);
        let e = newest.entry(top).or_insert(t);
        if t > *e {
            *e = t;
        }
    }
    let base = base.trim_matches('/');
    let mut entries: Vec<RemoteEntry> = items
        .iter()
        .filter(|i| !i.path.contains('/'))
        .map(|i| RemoteEntry {
            name: i.name.clone(),
            path: if base.is_empty() {
                i.path.clone()
            } else {
                format!("{base}/{}", i.path)
            },
            is_dir: i.is_dir,
            is_vault: i.is_dir && vaults.contains(i.path.as_str()),
            size: (!i.is_dir && i.size >= 0).then_some(i.size as u64),
            modified: if i.is_dir {
                newest.get(i.path.as_str()).map(|t| t.to_rfc3339())
            } else {
                real_time(i.mod_time.as_deref()).and(i.mod_time.clone())
            },
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Some(entries)
}

/// A listing time, or `None` when missing, unparsable, or rclone's placeholder for backends
/// without folder times (1 January 2000 00:00 UTC or earlier).
fn real_time(t: Option<&str>) -> Option<chrono::DateTime<chrono::Utc>> {
    let t = chrono::DateTime::parse_from_rfc3339(t?)
        .ok()?
        .with_timezone(&chrono::Utc);
    let placeholder = chrono::DateTime::parse_from_rfc3339("2000-01-01T00:00:00Z").ok()?;
    (t > placeholder).then_some(t)
}

/// The run lost its baseline, but the next normal sync may restore it (`--recover`).
fn worth_recovering(s: &RunSummary) -> bool {
    s.outcome == Outcome::NeedsResync && !baseline_missing(s)
}

fn baseline_missing(s: &RunSummary) -> bool {
    s.cause
        .as_ref()
        .is_some_and(|c| c.rule_id == crate::rclone::errors::BASELINE_MISSING)
}

/// A repeated run that did not get to the files: it found no baseline to restore, or the older
/// one it restored differs so much that bisync stopped for safety.
fn cannot_recover(s: &RunSummary) -> bool {
    baseline_missing(s) || s.outcome == Outcome::SafetyStop
}

/// The result of a sync that needed another run (sync-engine spec): the second run's, unless it
/// could not recover; then the first run holds the cause and the log to show.
fn after_recovery(first: RunSummary, second: RunSummary) -> RunSummary {
    let (mut kept, other) = if cannot_recover(&second) {
        (first, second)
    } else {
        (second, first)
    };
    super::conflicts::merge(&mut kept.conflicts, &other.conflicts);
    if kept.outcome == Outcome::Success && !kept.conflicts.is_empty() {
        kept.outcome = Outcome::SuccessWithConflicts;
    }
    kept
}

/// Delete `*.lck` files in the bisync workdir. Must run under the engine lock.
pub fn remove_stale_locks(workdir: &std::path::Path) -> Vec<String> {
    let mut removed = Vec::new();
    if let Ok(rd) = std::fs::read_dir(workdir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".lck") && std::fs::remove_file(e.path()).is_ok() {
                removed.push(name);
            }
        }
    }
    removed
}

/// Map a summary's cause for display, falling back to the outcome label.
pub fn display_cause(s: &RunSummary) -> String {
    s.cause
        .as_ref()
        .map(|c: &MatchedCause| c.cause.clone())
        .unwrap_or_else(|| s.outcome.label().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::events::{fixture, parse};
    use crate::rclone::runner::{CancelHandle, RunOutput};
    use crate::sync::coordinator::{SyncKind, ValidateArgs};
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::Mutex;

    /// Answers each bisync run with the next scripted log, and records the arguments.
    struct Scripted {
        runs: Mutex<VecDeque<(i32, String)>>,
        seen: Mutex<Vec<Vec<String>>>,
        /// Cancels the job when this run (from 1) starts.
        cancel_at: Option<(usize, CancelHandle)>,
    }

    impl Engine for Scripted {
        async fn run(&self, spec: RunSpec) -> RunOutput {
            let n = {
                let mut seen = self.seen.lock().unwrap();
                seen.push(spec.args.clone());
                seen.len()
            };
            let (code, text) = self
                .runs
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected run");
            let mut out = RunOutput {
                termination: Some(Termination::Exited(code)),
                ..Default::default()
            };
            text.lines().for_each(|l| out.acc.push(&parse(l)));
            if let Some((_, h)) = self.cancel_at.as_ref().filter(|(at, _)| *at == n) {
                h.cancel(std::time::Duration::ZERO);
            }
            // Like the real runner, which stops a run as soon as its cancel is seen.
            if spec.cancel.is_some_and(|c| c.borrow().is_some()) {
                out.termination = Some(Termination::Cancelled);
            }
            out
        }
        async fn with_lock<T: Send>(&self, f: impl FnOnce() -> T + Send) -> T {
            f()
        }
        fn engine_error(&self) -> Option<String> {
            None
        }
        fn version(&self) -> Option<String> {
            None
        }
    }

    struct OneVault(SyncContext);
    impl ContextProvider for OneVault {
        fn sync_context(&self, _: &str) -> Result<SyncContext, Rejection> {
            Ok(self.0.clone())
        }
        fn list_context(&self, _: &ListArgs) -> Result<ListContext, Rejection> {
            Err(Rejection::NotConfigured)
        }
        fn validate_context(&self, _: &ValidateArgs) -> Result<validate::ValidateContext, String> {
            Err("n/a".into())
        }
    }

    /// Run `job` against scripted bisync runs: its result, the arguments of each run, and the
    /// outcomes in the run history (oldest first).
    async fn scripted(
        job: Job,
        runs: &[(i32, &str)],
        cancel_at: Option<usize>,
    ) -> (RunSummary, Vec<Vec<String>>, Vec<Outcome>) {
        let d = tempfile::tempdir().unwrap();
        let dir = |n: &str| {
            let p = d.path().join(n);
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let (h, rx) = CancelHandle::new();
        let engine = Arc::new(Scripted {
            runs: Mutex::new(runs.iter().map(|(c, t)| (*c, t.to_string())).collect()),
            seen: Mutex::default(),
            cancel_at: cancel_at.map(|n| (n, h.clone())),
        });
        let runlog = Arc::new(RunLog::new(dir("runs")));
        let exec = EngineExecutor {
            engine: engine.clone(),
            provider: Arc::new(OneVault(SyncContext {
                vault: dir("vault"),
                remote: "p_a:V".into(),
                filters_file: d.path().join("filters.txt"),
                workdir: dir("work"),
                cache_dir: dir("cache"),
                excludes: vec![],
                windows: false,
                max_file: None,
            })),
            runlog: runlog.clone(),
            on_step: Arc::new(|_| {}),
            skips: Default::default(),
        };
        let ctx = ExecCtx {
            cancel: rx,
            progress: Arc::new(|_| {}),
        };
        let JobResult::Run(s) = exec.execute(job, ctx).await else {
            panic!("not a run");
        };
        let mut history: Vec<_> = runlog.list().unwrap();
        history.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        let seen = engine.seen.lock().unwrap().clone();
        (s, seen, history.into_iter().map(|r| r.outcome).collect())
    }

    fn sync() -> Job {
        Job::Sync("v".into(), SyncKind::Periodic)
    }

    fn rule(s: &RunSummary) -> &str {
        s.cause.as_ref().map_or("", |c| c.rule_id.as_str())
    }

    /// The files each run was told to leave out, beside the ones that always are.
    fn left_out(args: &[String]) -> Vec<&str> {
        args.iter()
            .filter(|a| a.starts_with('/') && !Path::new(a.as_str()).exists())
            .filter(|a| args[args.iter().position(|x| x == *a).unwrap() - 1] == "--exclude")
            .map(String::as_str)
            .collect()
    }

    fn has(args: &[String], flag: &str) -> bool {
        args.iter().any(|a| a == flag)
    }

    #[tokio::test]
    async fn a_momentary_problem_is_solved_by_a_second_run() {
        let (fail, ok) = (fixture("filefail.log"), fixture("clean.log"));
        let (s, seen, history) = scripted(sync(), &[(7, &fail), (0, &ok)], None).await;
        assert_eq!(s.outcome, Outcome::Success);
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], seen[1], "same arguments");
        assert!(!has(&seen[1], "--resync") && !has(&seen[1], "--force"));
        assert_eq!(history, [Outcome::NeedsResync, Outcome::Success]);
        assert!(s.newly_skipped.is_empty() && s.hazards.is_empty());
    }

    #[tokio::test]
    async fn a_file_that_keeps_failing_is_left_out() {
        let (fail, ok) = (fixture("filefail.log"), fixture("clean.log"));
        let runs = [(7, fail.as_str()), (7, &fail), (0, &ok)];
        let (s, seen, _) = scripted(sync(), &runs, None).await;
        assert_eq!(s.outcome, Outcome::Success, "{s:?}");
        assert_eq!(seen.len(), 3);
        assert!(left_out(&seen[1]).is_empty());
        assert_eq!(left_out(&seen[2]), ["/Daily/locked.md"]);
        assert_eq!(s.newly_skipped, ["Daily/locked.md"]);
        assert_eq!(s.hazards[0].path, "Daily/locked.md");
        assert_eq!(s.hazards[0].kind, HazardKind::NotSynced);
    }

    #[tokio::test]
    async fn a_refused_name_is_left_out_at_once() {
        let (fail, ok) = (fixture("dropbox-name.log"), fixture("clean.log"));
        let (s, seen, _) = scripted(sync(), &[(7, &fail), (0, &ok)], None).await;
        assert_eq!((s.outcome, seen.len()), (Outcome::Success, 2));
        assert_eq!(left_out(&seen[1]), ["/Daily/~$report.docx"]);
    }

    #[tokio::test]
    async fn runs_are_limited() {
        let fail = fixture("filefail.log");
        let (s, seen, _) = scripted(sync(), &[(7, fail.as_str()); MAX_RUNS], None).await;
        assert_eq!((s.outcome, rule(&s)), (Outcome::NeedsResync, "file_failed"));
        assert_eq!(seen.len(), MAX_RUNS);
    }

    #[tokio::test]
    async fn without_a_way_back_the_first_cause_is_reported() {
        let fail = fixture("filefail.log");
        // No backup of the baseline, or one so old that bisync stops for safety.
        for second in ["needsresync.log", "toomany.log"] {
            let runs = [(7, fail.as_str()), (7, &fixture(second))];
            let (s, seen, _) = scripted(sync(), &runs, None).await;
            assert_eq!(seen.len(), 2, "{second}");
            assert_eq!((s.outcome, rule(&s)), (Outcome::NeedsResync, "file_failed"));
            assert!(s.cause.unwrap().cause.contains("Daily/locked.md"));
        }
    }

    #[tokio::test]
    async fn one_run_when_repeating_cannot_help() {
        let (fail, missing) = (fixture("filefail.log"), fixture("needsresync.log"));
        for (job, log) in [(sync(), &missing), (Job::ForceDeletions("v".into()), &fail)] {
            let (s, seen, _) = scripted(job.clone(), &[(7, log)], None).await;
            assert_eq!(s.outcome, Outcome::NeedsResync, "{job:?}");
            assert_eq!(seen.len(), 1, "{job:?}");
        }
    }

    #[tokio::test]
    async fn a_resync_leaves_out_files_too_and_ends_with_a_plain_sync() {
        let (fail, ok) = (fixture("filefail.log"), fixture("clean.log"));
        let runs = [(7, fail.as_str()), (7, &fail), (0, &ok), (0, &ok)];
        let (s, seen, _) = scripted(Job::Resync("v".into()), &runs, None).await;
        assert_eq!((s.outcome, s.kind.as_str()), (Outcome::Success, "resync"));
        let resyncs: Vec<_> = seen.iter().map(|a| has(a, "--resync")).collect();
        assert_eq!(resyncs, [true, true, true, false]);
        for a in &seen[2..] {
            assert_eq!(left_out(a), ["/Daily/locked.md"]);
        }
    }

    #[tokio::test]
    async fn a_cancelled_recovery_does_not_need_a_resync() {
        let fail = fixture("filefail.log");
        let (s, seen, _) = scripted(sync(), &[(7, &fail), (7, &fail)], Some(2)).await;
        assert_eq!((s.outcome, seen.len()), (Outcome::Cancelled, 2));
        // Cancelled in the first run: no recovery at all.
        let (s, seen, _) = scripted(sync(), &[(7, &fail)], Some(1)).await;
        assert_eq!((s.outcome, seen.len()), (Outcome::Cancelled, 1));
    }

    #[test]
    fn conflicts_of_both_runs_are_kept() {
        let run = |outcome, cause, conflict: &str| RunSummary {
            id: conflict.into(),
            kind: "periodic".into(),
            started_at: String::new(),
            duration_ms: 0,
            outcome,
            cause,
            warnings: vec![],
            blocked: None,
            uploads: 0,
            downloads: 0,
            bytes: 0,
            conflicts: if conflict.is_empty() {
                vec![]
            } else {
                vec![super::super::accumulator::Conflict {
                    path: format!("{conflict}.md"),
                    copies: vec![format!("{conflict}.conflict1.md")],
                }]
            },
            hazards: vec![],
            preview: None,
            log_file: String::new(),
            newly_skipped: vec![],
            vault: None,
        };
        let failed = |c| {
            let cause = crate::rclone::errors::file_failed("x.md", "");
            run(Outcome::NeedsResync, Some(cause), c)
        };
        let paths = |s: &RunSummary| -> Vec<String> {
            s.conflicts.iter().map(|c| c.path.clone()).collect()
        };
        let s = after_recovery(failed("a"), run(Outcome::Success, None, ""));
        assert_eq!(s.outcome, Outcome::SuccessWithConflicts);
        assert_eq!(paths(&s), ["a.md"]);
        let s = after_recovery(failed("a"), failed("b"));
        assert_eq!((s.outcome, paths(&s).len()), (Outcome::NeedsResync, 2));
    }

    #[test]
    fn listing_marks_vaults_and_sorts_folders_first() {
        let out = r#"[
          {"Path":"Notes","Name":"Notes","Size":-1,"IsDir":true},
          {"Path":"Notes/.obsidian","Name":".obsidian","Size":-1,"IsDir":true},
          {"Path":"Notes/a.md","Name":"a.md","Size":3,"IsDir":false},
          {"Path":"archive","Name":"archive","Size":-1,"IsDir":true},
          {"Path":"big.zip","Name":"big.zip","Size":42,"ModTime":"2026-01-01T00:00:00Z","IsDir":false}
        ]"#;
        let e = parse_listing(out, "/Obsidian/").unwrap();
        let names: Vec<_> = e.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["archive", "Notes", "big.zip"]);
        assert!(e[1].is_vault && !e[0].is_vault);
        assert_eq!(e[1].path, "Obsidian/Notes");
        assert_eq!(e[2].size, Some(42));
        assert_eq!(e[0].size, None);
        assert!(parse_listing("not json", "").is_none());
    }

    #[test]
    fn only_folders_inside_the_vault_folder_are_deletable() {
        assert!(deletable_remote_path("Obsidian", "Obsidian/Lavoro"));
        assert!(deletable_remote_path("/Obsidian/", "Obsidian/Sub/Lavoro"));
        assert!(!deletable_remote_path("Obsidian", "Obsidian"));
        assert!(!deletable_remote_path("Obsidian", ""));
        assert!(!deletable_remote_path("Obsidian", "Other/Lavoro"));
        assert!(!deletable_remote_path("Obsidian", "ObsidianX/Lavoro"));
        assert!(!deletable_remote_path("Obsidian", "Obsidian/../Lavoro"));
        // Drive service account: the root is a folder ID, the path is relative to it.
        assert!(deletable_remote_path("", "Lavoro"));
        assert!(!deletable_remote_path("", ""));
        assert_eq!(
            args::purge("p_a:Obsidian/L", true)[..3],
            ["purge", "p_a:Obsidian/L", "--drive-use-trash=true"]
        );
        assert!(!args::purge("p_a:Obsidian/L", false)
            .iter()
            .any(|a| a.contains("trash")));
    }

    #[test]
    fn folder_times_come_from_contents_and_placeholders_are_unknown() {
        let out = r#"[
          {"Path":"Lavoro","Name":"Lavoro","Size":-1,"ModTime":"2000-01-01T00:00:00Z","IsDir":true},
          {"Path":"Lavoro/.obsidian","Name":".obsidian","Size":-1,"ModTime":"2000-01-01T00:00:00Z","IsDir":true},
          {"Path":"Lavoro/Inbox.md","Name":"Inbox.md","Size":3,"ModTime":"2026-11-28T10:00:00Z","IsDir":false},
          {"Path":"Lavoro/Old.md","Name":"Old.md","Size":3,"ModTime":"2026-01-02T10:00:00Z","IsDir":false},
          {"Path":"Vuota","Name":"Vuota","Size":-1,"ModTime":"2000-01-01T00:00:00Z","IsDir":true},
          {"Path":"Drive","Name":"Drive","Size":-1,"ModTime":"2026-12-01T09:00:00Z","IsDir":true},
          {"Path":"Drive/a.md","Name":"a.md","Size":1,"ModTime":"2026-05-01T09:00:00Z","IsDir":false},
          {"Path":"x.md","Name":"x.md","Size":1,"ModTime":"2026-03-03T03:03:03Z","IsDir":false}
        ]"#;
        let e = parse_listing(out, "").unwrap();
        let get = |n: &str| e.iter().find(|x| x.name == n).unwrap().modified.clone();
        let day = |m: Option<String>| m.map(|s| s[..10].to_string());
        assert_eq!(day(get("Lavoro")).as_deref(), Some("2026-11-28"));
        assert_eq!(get("Vuota"), None);
        assert_eq!(day(get("Drive")).as_deref(), Some("2026-12-01"));
        assert_eq!(get("x.md").as_deref(), Some("2026-03-03T03:03:03Z"));
    }
}
