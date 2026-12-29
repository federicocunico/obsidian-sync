//! Local-to-local bisync integration tests with the real bundled rclone (task 5.5).
//! Run with `cargo test --features integration`.
#![cfg(feature = "integration")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use om_lib::config::filters;
use om_lib::rclone::args::{self, BisyncOpts, BisyncPaths};
use om_lib::rclone::runner::{CancelHandle, Engine, RcloneRunner, RunSpec};
use om_lib::sync::classify::{Outcome, Termination};
use om_lib::sync::coordinator::{
    ExecCtx, Executor, Job, JobResult, ListArgs, Rejection, SyncKind, ValidateArgs,
};
use om_lib::sync::engine::{ContextProvider, EngineExecutor, ListContext, SyncContext};
use om_lib::sync::runs::RunLog;

fn bundled() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
    let tag = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "linux"
    };
    std::fs::read_dir(&dir)
        .expect("src-tauri/binaries exists (run scripts/fetch-rclone.mjs)")
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("rclone-") && n.contains(tag)
        })
        .expect("bundled rclone for this host (run scripts/fetch-rclone.mjs)")
}

struct Local(SyncContext);
impl ContextProvider for Local {
    fn sync_context(&self, _vault: &str) -> Result<SyncContext, Rejection> {
        Ok(self.0.clone())
    }
    fn list_context(&self, _: &ListArgs) -> Result<ListContext, Rejection> {
        Err(Rejection::NotConfigured)
    }
    fn validate_context(
        &self,
        _: &ValidateArgs,
    ) -> Result<om_lib::accounts::validate::ValidateContext, String> {
        Err("n/a".into())
    }
}

struct Rig {
    _tmp: tempfile::TempDir,
    p1: PathBuf,
    p2: PathBuf,
    ctx: SyncContext,
    engine: Arc<RcloneRunner>,
    exec: EngineExecutor<RcloneRunner, Local>,
}

fn rig() -> Rig {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (p1, p2) = (root.join("vault"), root.join("remote"));
    for d in [
        &p1,
        &p2,
        &root.join("work"),
        &root.join("cache"),
        &root.join("runs"),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    let conf = root.join("rclone.conf");
    std::fs::write(&conf, "").unwrap();
    let filters_file = root.join("filters.txt");
    std::fs::write(&filters_file, filters::render(1, &[]).unwrap()).unwrap();
    let ctx = SyncContext {
        vault: p1.clone(),
        remote: p2.to_string_lossy().into(),
        filters_file,
        workdir: root.join("work"),
        cache_dir: root.join("cache"),
        excludes: filters::DEFAULT_EXCLUDES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        windows: cfg!(windows),
        max_file: None,
    };
    let engine = Arc::new(RcloneRunner::new(bundled(), conf));
    let exec = EngineExecutor {
        engine: engine.clone(),
        provider: Arc::new(Local(ctx.clone())),
        runlog: Arc::new(RunLog::new(root.join("runs"))),
        on_step: Arc::new(|_| {}),
        skips: Default::default(),
    };
    Rig {
        _tmp: tmp,
        p1,
        p2,
        ctx,
        engine,
        exec,
    }
}

fn ctx() -> (ExecCtx, CancelHandle) {
    let (h, rx) = CancelHandle::new();
    (
        ExecCtx {
            cancel: rx,
            progress: Arc::new(|_| {}),
        },
        h,
    )
}

async fn run(r: &Rig, job: Job) -> om_lib::sync::classify::RunSummary {
    match r.exec.execute(job, ctx().0).await {
        JobResult::Run(s) | JobResult::Preview(s, _) => s,
        other => panic!("unexpected {other:?}"),
    }
}

fn write(p: &Path, rel: &str, body: &str) {
    let f = p.join(rel);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, body).unwrap();
}

fn read(p: &Path, rel: &str) -> String {
    std::fs::read_to_string(p.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn files(p: &Path) -> Vec<String> {
    let mut v: Vec<String> = walkdir::WalkDir::new(p)
        .min_depth(1)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            e.path()
                .strip_prefix(p)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    v.sort();
    v
}

/// Keeps a file unreadable for other processes until dropped: no read permission on Unix, a lock
/// on its content on Windows. Not an exclusive open: rclone reads such a file anyway when it runs
/// as administrator, as on GitHub's runners.
struct Locked {
    #[cfg(windows)]
    _file: std::fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Locked {
    #[cfg(windows)]
    #[allow(clippy::incompatible_msrv)] // `File::lock` is newer than the app's Rust: tests only.
    fn new(path: PathBuf) -> Self {
        let _file = std::fs::File::open(path).unwrap();
        _file.lock().unwrap();
        Locked { _file }
    }
    #[cfg(unix)]
    fn new(path: PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        Locked { path }
    }
}

#[cfg(unix)]
impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o644));
    }
}

/// bisync compares modtimes; make edits unambiguous.
async fn tick() {
    tokio::time::sleep(Duration::from_millis(1100)).await;
}

async fn baseline(r: &Rig) {
    write(&r.p1, "a.md", "a0");
    write(&r.p1, "b.md", "b0");
    let s = run(r, Job::Resync("v".into())).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
}

#[tokio::test]
async fn clean_two_way_sync_and_excludes() {
    let r = rig();
    baseline(&r).await;
    tick().await;
    write(&r.p1, "a.md", "a1 local");
    write(&r.p2, "b.md", "b1 remote");
    write(&r.p1, "new/local.md", "L");
    write(&r.p2, "new/remote.md", "R");
    write(&r.p1, ".obsidian/workspace.json", "{\"local\":1}");
    write(&r.p1, "img/.DS_Store", "junk");
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(read(&r.p2, "a.md"), "a1 local");
    assert_eq!(read(&r.p1, "b.md"), "b1 remote");
    assert_eq!(read(&r.p2, "new/local.md"), "L");
    assert_eq!(read(&r.p1, "new/remote.md"), "R");
    assert!(
        !r.p2.join(".obsidian/workspace.json").exists(),
        "workspace.json must not upload"
    );
    assert!(!r.p2.join("img/.DS_Store").exists());
    assert_eq!((s.uploads, s.downloads), (2, 2), "{s:?}");
}

#[tokio::test]
async fn file_over_provider_limit_is_reported_not_failing() {
    // Limit lowered to 1000 bytes for the test (task 3.4).
    let mut r = rig();
    let ctx = SyncContext {
        max_file: Some((1000, "TestCloud".into())),
        ..r.ctx.clone()
    };
    r.exec = EngineExecutor {
        engine: r.engine.clone(),
        provider: Arc::new(Local(ctx)),
        runlog: r.exec.runlog.clone(),
        on_step: Arc::new(|_| {}),
        skips: Default::default(),
    };
    baseline(&r).await;
    tick().await;
    write(&r.p1, "small.md", "ok");
    write(&r.p1, "video/big.mp4", &"x".repeat(2000));
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(read(&r.p2, "small.md"), "ok");
    assert!(
        !r.p2.join("video/big.mp4").exists(),
        "over the limit: not uploaded"
    );
    assert!(
        r.p1.join("video/big.mp4").exists(),
        "and never deleted locally"
    );
    let h = s
        .hazards
        .iter()
        .find(|h| h.path == "video/big.mp4")
        .unwrap_or_else(|| panic!("reported: {:?}", s.hazards));
    assert!(h.hint.contains("TestCloud"), "{}", h.hint);
    // Following syncs stay clean and keep reporting it.
    tick().await;
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert!(s.hazards.iter().any(|h| h.path == "video/big.mp4"));
    assert!(r.p1.join("video/big.mp4").exists());
}

#[tokio::test]
async fn both_sides_edit_keeps_both_versions() {
    let r = rig();
    baseline(&r).await;
    tick().await;
    write(&r.p1, "Daily/2026-11-29.md", "");
    run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    tick().await;
    write(&r.p1, "Daily/2026-11-29.md", "edit on machine B");
    write(&r.p2, "Daily/2026-11-29.md", "edit on machine A");
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::SuccessWithConflicts, "{s:?}");
    assert_eq!(s.conflicts[0].path, "Daily/2026-11-29.md");
    for side in [&r.p1, &r.p2] {
        let f = files(side);
        assert!(
            f.contains(&"Daily/2026-11-29.conflict1.md".to_string()),
            "{f:?}"
        );
        assert!(
            f.contains(&"Daily/2026-11-29.conflict2.md".to_string()),
            "{f:?}"
        );
        let mut bodies = vec![
            read(side, "Daily/2026-11-29.conflict1.md"),
            read(side, "Daily/2026-11-29.conflict2.md"),
        ];
        bodies.sort();
        assert_eq!(
            bodies,
            vec!["edit on machine A", "edit on machine B"],
            "no edit lost"
        );
    }
}

#[tokio::test]
async fn emptied_vault_is_a_safety_stop() {
    let r = rig();
    for i in 0..20 {
        write(&r.p1, &format!("n{i}.md"), "x");
    }
    assert_eq!(
        run(&r, Job::Resync("v".into())).await.outcome,
        Outcome::Success
    );
    let before = files(&r.p2);
    for f in files(&r.p1) {
        std::fs::remove_file(r.p1.join(f)).unwrap();
    }
    let s = run(&r, Job::Sync("v".into(), SyncKind::Periodic)).await;
    assert_eq!(s.outcome, Outcome::SafetyStop, "{s:?}");
    assert_eq!(s.blocked.as_ref().unwrap().side, "local");
    assert_eq!(files(&r.p2), before, "remote untouched");
    // More than half deleted (not all): also a safety stop, via --max-delete.
    for i in 0..20 {
        write(&r.p1, &format!("n{i}.md"), "x");
    }
    assert_eq!(
        run(&r, Job::Resync("v".into())).await.outcome,
        Outcome::Success
    );
    for i in 0..15 {
        std::fs::remove_file(r.p1.join(format!("n{i}.md"))).unwrap();
    }
    let s = run(&r, Job::Sync("v".into(), SyncKind::Periodic)).await;
    assert_eq!(s.outcome, Outcome::SafetyStop);
    assert_eq!(s.blocked.unwrap().count, 15);
    assert_eq!(files(&r.p2).len(), 20);
    // Explicit "Confirm deletions" (--force) applies them.
    let s = run(&r, Job::ForceDeletions("v".into())).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(files(&r.p2).len(), 5);
}

#[tokio::test]
async fn deleted_listings_need_resync_and_resync_prefers_newer() {
    let r = rig();
    baseline(&r).await;
    for e in std::fs::read_dir(&r.ctx.workdir).unwrap().flatten() {
        if e.file_name().to_string_lossy().contains(".lst") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::NeedsResync, "{s:?}");
    // Guided resync: preview first, then newer-wins resync.
    write(&r.p2, "a.md", "older remote");
    tick().await;
    write(&r.p1, "a.md", "newer local");
    tick().await;
    write(&r.p2, "b.md", "newer remote");
    match r
        .exec
        .execute(
            Job::Preview {
                vault: "v".into(),
                resync: true,
            },
            ctx().0,
        )
        .await
    {
        JobResult::Preview(s, p) => {
            assert_eq!(s.outcome, Outcome::Success);
            assert!(p.both_sides_non_empty);
            assert_eq!((p.uploads.copies, p.downloads.copies), (1, 1), "{p:?}");
        }
        o => panic!("{o:?}"),
    }
    assert_eq!(
        read(&r.p2, "a.md"),
        "older remote",
        "preview changes nothing"
    );
    assert_eq!(
        run(&r, Job::Resync("v".into())).await.outcome,
        Outcome::Success
    );
    assert_eq!(read(&r.p2, "a.md"), "newer local");
    assert_eq!(read(&r.p1, "b.md"), "newer remote");
    assert_eq!(
        run(&r, Job::Sync("v".into(), SyncKind::Manual))
            .await
            .outcome,
        Outcome::Success
    );
}

fn not_synced(s: &om_lib::sync::classify::RunSummary) -> Vec<&str> {
    use om_lib::sync::preflight::HazardKind;
    (s.hazards.iter())
        .filter(|h| h.kind == HazardKind::NotSynced)
        .map(|h| h.path.as_str())
        .collect()
}

/// One unreadable note: the others keep syncing, in both directions, and it follows by itself
/// once it can be read. Right after the first resync, when rclone alone has no backup yet.
#[tokio::test]
async fn unreadable_file_never_stops_the_vault() {
    let r = rig();
    for i in 0..4 {
        write(&r.p1, &format!("n{i}.md"), "n");
    }
    baseline(&r).await;
    tick().await;
    write(&r.p1, "Daily/locked [1].md", "text");
    write(&r.p1, "a.md", "a1");
    write(&r.p2, "remote.md", "r");
    std::fs::remove_file(r.p1.join("b.md")).unwrap();
    let lock = Locked::new(r.p1.join("Daily/locked [1].md"));
    let sync = || Job::Sync("v".into(), SyncKind::Periodic);
    let s = run(&r, sync()).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(not_synced(&s), ["Daily/locked [1].md"]);
    assert_eq!(s.newly_skipped, ["Daily/locked [1].md"]);
    assert_eq!(read(&r.p2, "a.md"), "a1");
    assert_eq!(read(&r.p1, "remote.md"), "r");
    assert!(!r.p2.join("b.md").exists(), "deletions are synced too");

    // Still locked: a single run, and the note edited again does not become a conflict.
    let before = r.exec.runlog.list().unwrap().len();
    tick().await;
    write(&r.p1, "a.md", "a2 longer");
    let s = run(&r, sync()).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(not_synced(&s), ["Daily/locked [1].md"]);
    assert!(s.newly_skipped.is_empty());
    assert_eq!(read(&r.p2, "a.md"), "a2 longer");
    assert_eq!(r.exec.runlog.list().unwrap().len(), before + 1);

    drop(lock);
    let s = run(&r, sync()).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert!(not_synced(&s).is_empty());
    assert_eq!(read(&r.p2, "Daily/locked [1].md"), "text");
    assert_eq!(files(&r.p1), files(&r.p2));
}

/// A note that was already synced and cannot be read after an edit: never deleted on either
/// side, and both versions are kept when it comes back.
#[tokio::test]
async fn skipped_note_is_never_deleted_or_overwritten() {
    let r = rig();
    baseline(&r).await;
    for i in 0..4 {
        write(&r.p1, &format!("n{i}.md"), "n");
    }
    let sync = || Job::Sync("v".into(), SyncKind::Periodic);
    assert_eq!(run(&r, sync()).await.outcome, Outcome::Success);
    tick().await;
    write(&r.p1, "a.md", "edited here");
    let lock = Locked::new(r.p1.join("a.md"));
    let s = run(&r, sync()).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(not_synced(&s), ["a.md"]);
    assert_eq!(read(&r.p2, "a.md"), "a0");
    assert!(r.p1.join("a.md").exists());
    drop(lock);
    let s = run(&r, sync()).await;
    assert!(s.outcome.is_success(), "{s:?}");
    let all: Vec<String> = (files(&r.p2).iter())
        .filter(|f| f.starts_with('a'))
        .map(|f| read(&r.p2, f))
        .collect();
    assert!(all.iter().any(|t| t == "edited here"), "{all:?}");
    assert!(all.iter().any(|t| t == "a0"), "{all:?}");
    assert_eq!(files(&r.p1), files(&r.p2));
}

/// Office lock files are left out of vaults whose baseline and filters predate this, without a
/// resync and without deleting those that were already synced.
#[tokio::test]
async fn office_lock_files_are_left_out_of_existing_vaults() {
    let r = rig();
    write(&r.p1, "docs/~$old.docx", "lock");
    write(&r.p1, "docs/old.docx", "doc");
    // The arguments of earlier versions: no exclusion beside the filters file.
    let old: Vec<String> = {
        let mut a = plain_args(&r);
        let i = a.iter().position(|x| x == "--exclude").unwrap();
        a.drain(i..i + 2);
        a
    };
    let resync = [old.clone(), vec!["--resync".into()]].concat();
    for argv in [resync, old] {
        let out = r.engine.run(RunSpec::new(argv)).await;
        assert_eq!(out.term(), Termination::Exited(0));
    }
    assert!(r.p2.join("docs/~$old.docx").exists());
    write(&r.p1, "docs/~$new.docx", "lock");
    write(&r.p1, "docs/new.docx", "doc");
    let s = run(&r, Job::Sync("v".into(), SyncKind::Periodic)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert!(r.p2.join("docs/new.docx").exists());
    assert!(!r.p2.join("docs/~$new.docx").exists());
    assert!(r.p1.join("docs/~$old.docx").exists() && r.p2.join("docs/~$old.docx").exists());
}

#[tokio::test]
async fn file_locked_for_a_moment_is_synced_by_the_recovery_run() {
    let r = rig();
    baseline(&r).await;
    write(&r.p1, "busy.md", "text");
    let lock = Locked::new(r.p1.join("busy.md"));
    // Release the file as soon as the first run has given up on its baseline.
    let work = r.ctx.workdir.clone();
    let release = std::thread::spawn(move || {
        let failed = || {
            std::fs::read_dir(&work)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".lst-err"))
        };
        let start = std::time::Instant::now();
        while !failed() && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(lock);
    });
    let s = run(&r, Job::Sync("v".into(), SyncKind::Periodic)).await;
    release.join().unwrap();
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(read(&r.p2, "busy.md"), "text");
    assert_eq!(files(&r.p1), files(&r.p2));
}

fn plain_args(r: &Rig) -> Vec<String> {
    args::bisync(
        &r.ctx.vault.to_string_lossy(),
        &r.ctx.remote,
        &BisyncPaths {
            workdir: &r.ctx.workdir,
            cache_dir: &r.ctx.cache_dir,
            filters_file: &r.ctx.filters_file,
            skip: &[],
        },
        BisyncOpts::default(),
    )
}

fn throttled(r: &Rig) -> Vec<String> {
    let mut argv = plain_args(r);
    // Throttle so the transfer is still running when it is interrupted. On APFS the local
    // backend copies server-side (clonefile), which is instant and ignores --bwlimit.
    argv.extend([
        "--bwlimit".into(),
        "256K".into(),
        "--disable".into(),
        "Copy".into(),
    ]);
    argv
}

const BIG: u64 = 12 * 1024 * 1024;

/// Start a throttled transfer of a 12 MiB file and cancel it after 3 s with `grace`.
async fn interrupt(r: &Rig, grace: Duration) {
    std::fs::write(r.p1.join("big.bin"), vec![7u8; BIG as usize]).unwrap();
    let argv = throttled(r);
    let (h, rx) = CancelHandle::new();
    let eng = r.engine.clone();
    let log = r.ctx.workdir.parent().unwrap().join("interrupt.log");
    let job = tokio::spawn(async move {
        eng.run(RunSpec {
            cancel: Some(rx),
            log_path: Some(log),
            ..RunSpec::new(argv)
        })
        .await
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    h.cancel(grace);
    let t = std::time::Instant::now();
    let out = job.await.unwrap();
    eprintln!("terminated after {:?}", t.elapsed());
    let log =
        std::fs::read_to_string(r.ctx.workdir.parent().unwrap().join("interrupt.log")).unwrap();
    eprintln!(
        "{}",
        log.lines().rev().take(6).collect::<Vec<_>>().join("\n")
    );
    assert_eq!(out.term(), Termination::Cancelled);
    let copied = std::fs::metadata(r.p2.join("big.bin"))
        .map(|m| m.len())
        .unwrap_or(0);
    assert_ne!(copied, BIG, "transfer was interrupted");
}

/// Quit/cancel path: SIGINT on Unix, CTRL_BREAK on Windows, lets bisync shut down gracefully,
/// releasing its own lock (no stale-lock cleanup needed before the next run).
#[tokio::test]
async fn graceful_cancel_mid_transfer_recovers_without_resync() {
    let r = rig();
    baseline(&r).await;
    tick().await;
    interrupt(&r, om_lib::sync::coordinator::CANCEL_GRACE).await;
    let locks: Vec<_> = std::fs::read_dir(&r.ctx.workdir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".lck"))
        .collect();
    assert!(locks.is_empty(), "bisync left its lock: {locks:?}");
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(std::fs::metadata(r.p2.join("big.bin")).unwrap().len(), BIG);
}

/// Crash / Windows TerminateProcess path: a hard kill leaves bisync's lock behind. The
/// launcher removes its own stale locks before the next run, which then recovers via
/// `--recover` without a resync.
#[tokio::test]
async fn hard_kill_mid_transfer_recovers_without_resync() {
    let r = rig();
    baseline(&r).await;
    tick().await;
    interrupt(&r, Duration::ZERO).await;
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert!(s.outcome.is_success(), "{s:?}");
    assert_eq!(std::fs::metadata(r.p2.join("big.bin")).unwrap().len(), BIG);
    assert_eq!(
        run(&r, Job::Sync("v".into(), SyncKind::Manual))
            .await
            .outcome,
        Outcome::Success
    );
}

#[tokio::test]
async fn missing_vault_is_config_error_without_running_rclone() {
    let r = rig();
    baseline(&r).await;
    std::fs::remove_dir_all(&r.p1).unwrap();
    let s = run(&r, Job::Sync("v".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::ConfigError);
    assert_eq!(files(&r.p2).len(), 2, "remote untouched");
}
