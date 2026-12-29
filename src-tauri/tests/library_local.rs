//! Vault library against a local test remote with the real bundled rclone: per-vault executor
//! (task 3.3), remote listing (5.1) and dropped files (5.3). The account is an rclone `alias`
//! onto a temporary "cloud" folder, and `AppCore` provides the real per-vault contexts.
//! Run with `cargo test --features integration`.
#![cfg(feature = "integration")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use om_lib::accounts::profiles;
use om_lib::app_state::AppCore;
use om_lib::config::store::AppPaths;
use om_lib::config::{filters, Config, Profile, ProfileKind, RemoteTarget, Vault};
use om_lib::library;
use om_lib::rclone::runner::{CancelHandle, RcloneRunner};
use om_lib::sync::classify::{Outcome, RunSummary};
use om_lib::sync::coordinator::{
    ExecCtx, Executor, Job, JobResult, ListArgs, RemoteEntry, SyncKind,
};
use om_lib::sync::engine::EngineExecutor;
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

struct Rig {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    cloud: PathBuf,
    a: PathBuf,
    b: PathBuf,
    core: Arc<AppCore>,
    exec: EngineExecutor<RcloneRunner, AppCore>,
}

fn vault(id: &str, local: &Path) -> Vault {
    Vault {
        id: id.into(),
        name: id.into(),
        account_id: "acc".into(),
        remote_path: format!("Obsidian/{id}"),
        local_path: local.to_string_lossy().into(),
        interval_min: 5,
        closed_interval_min: 5,
        extra_excludes: vec![],
        added_at: None,
        group_id: None,
        defaults_version: 2,
    }
}

fn rig() -> Rig {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let paths = AppPaths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
        log_dir: root.join("logs"),
    };
    paths.ensure().unwrap();
    let cloud = root.join("cloud");
    let (a, b) = (root.join("A"), root.join("B"));
    // The vault folders exist remotely (opened or created through the vault browser).
    for d in [&cloud.join("Obsidian/A"), &cloud.join("Obsidian/B"), &a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(
        paths.rclone_conf(),
        format!(
            "[p_acc]\ntype = alias\nremote = {}\n",
            cloud.to_string_lossy()
        ),
    )
    .unwrap();
    let cfg = Config {
        accounts: vec![Profile {
            id: "acc".into(),
            label: "Test".into(),
            kind: ProfileKind::DropboxOauth,
            client_email: None,
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            root: RemoteTarget {
                folder_id: None,
                path: "Obsidian".into(),
            },
            drive_id: None,
            app_client: false,
            validated_at: Some("t".into()),
        }],
        vaults: vec![vault("A", &a), vault("B", &b)],
        ..Config::default()
    };
    for v in &cfg.vaults {
        std::fs::write(
            paths.vault_filters(&v.id),
            filters::render(v.defaults_version, &v.extra_excludes).unwrap(),
        )
        .unwrap();
    }
    let runner = Arc::new(RcloneRunner::new(bundled(), paths.rclone_conf()));
    let mut core = AppCore::new(paths.clone(), cfg, runner.clone());
    core.test_remote_root = Some(cloud.clone());
    let core = Arc::new(core);
    let exec = EngineExecutor {
        engine: runner,
        provider: core.clone(),
        runlog: Arc::new(RunLog::new(paths.runs_dir())),
        on_step: Arc::new(|_| {}),
        skips: Default::default(),
    };
    Rig {
        _tmp: tmp,
        root,
        cloud,
        a,
        b,
        core,
        exec,
    }
}

fn ctx() -> ExecCtx {
    let (h, rx) = CancelHandle::new();
    std::mem::forget(h);
    ExecCtx {
        cancel: rx,
        progress: Arc::new(|_| {}),
    }
}

async fn run(r: &Rig, job: Job) -> RunSummary {
    match r.exec.execute(job, ctx()).await {
        JobResult::Run(s) | JobResult::Preview(s, _) => s,
        other => panic!("unexpected {other:?}"),
    }
}

async fn list(r: &Rig, path: &str) -> Vec<RemoteEntry> {
    match r
        .exec
        .execute(
            Job::List(ListArgs {
                account_id: "acc".into(),
                path: path.into(),
            }),
            ctx(),
        )
        .await
    {
        JobResult::Listing(Ok(e)) => e,
        other => panic!("unexpected {other:?}"),
    }
}

fn write(p: &Path, rel: &str, body: &str) {
    let f = p.join(rel);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, body).unwrap();
}

async fn tick() {
    tokio::time::sleep(Duration::from_millis(1100)).await;
}

fn ok(s: &RunSummary) {
    assert!(s.outcome.is_success(), "{s:?}");
}

#[tokio::test]
async fn two_vaults_on_one_remote_are_independent() {
    let r = rig();
    for (dir, n) in [(&r.a, "a"), (&r.b, "b")] {
        for i in 0..6 {
            write(dir, &format!("{n}{i}.md"), "x");
        }
    }
    ok(&run(&r, Job::Resync("A".into())).await);
    ok(&run(&r, Job::Resync("B".into())).await);
    assert!(r.cloud.join("Obsidian/A/a0.md").exists());
    assert!(r.cloud.join("Obsidian/B/b0.md").exists());
    assert!(!r.cloud.join("Obsidian/A/b0.md").exists());

    // A resync of A leaves B's next run without resync.
    tick().await;
    ok(&run(&r, Job::Resync("A".into())).await);
    write(&r.b, "b-new.md", "new");
    let s = run(&r, Job::Sync("B".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert!(r.cloud.join("Obsidian/B/b-new.md").exists());

    // Emptying A is a safety stop for A only.
    tick().await;
    for i in 0..6 {
        std::fs::remove_file(r.a.join(format!("a{i}.md"))).unwrap();
    }
    let s = run(&r, Job::Sync("A".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::SafetyStop, "{s:?}");
    assert!(r.cloud.join("Obsidian/A/a0.md").exists(), "nothing deleted");
    write(&r.b, "b-after.md", "z");
    let s = run(&r, Job::Sync("B".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
}

#[tokio::test]
async fn listing_detects_vaults_and_paths() {
    let r = rig();
    write(&r.cloud, "Obsidian/Lavoro/.obsidian/app.json", "{}");
    write(&r.cloud, "Obsidian/Lavoro/note.md", "n");
    write(&r.cloud, "Obsidian/Archivio/a.pdf", "pdf-a");
    write(&r.cloud, "Obsidian/Archivio/b.pdf", "pdf-bb");
    write(&r.cloud, "Obsidian/readme.txt", "hello");
    write(&r.cloud, "Other/secret.txt", "s");

    let root = list(&r, "Obsidian").await;
    let names: Vec<_> = root.iter().map(|e| e.name.as_str()).collect();
    // A and B are the (still empty) folders of the library vaults.
    assert_eq!(names, ["A", "Archivio", "B", "Lavoro", "readme.txt"]);
    let lav = root.iter().find(|e| e.name == "Lavoro").unwrap();
    assert!(lav.is_vault && lav.is_dir);
    assert_eq!(lav.path, "Obsidian/Lavoro");
    let arc = root.iter().find(|e| e.name == "Archivio").unwrap();
    assert!(!arc.is_vault);
    let readme = root.iter().find(|e| e.name == "readme.txt").unwrap();
    assert_eq!(readme.size, Some(5));
    assert!(readme.modified.is_some());

    // Breadcrumb: a sub-folder lists with paths relative to the account base.
    let sub = list(&r, "Obsidian/Archivio").await;
    let paths: Vec<_> = sub.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        ["Obsidian/Archivio/a.pdf", "Obsidian/Archivio/b.pdf"]
    );
    assert_eq!(sub[1].size, Some(6));

    // The root guard refuses anything outside the account's vault folder.
    assert!(profiles::is_under("Obsidian", "Obsidian/Archivio"));
    assert!(!profiles::is_under("Obsidian", "Other"));
    assert!(!profiles::is_under("Obsidian", "Obsidian2/x"));
}

#[tokio::test]
async fn dropped_50mb_file_is_uploaded_by_the_next_sync() {
    let r = rig();
    write(&r.a, "a.md", "a");
    ok(&run(&r, Job::Resync("A".into())).await);
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("video.mp4");
    std::fs::write(&big, vec![42u8; 50 * 1024 * 1024]).unwrap();
    write(&r.a, "video.mp4", "already here");
    let mut last = (0, 0);
    let out =
        library::copy_into(&big, &r.a, ProfileKind::DropboxOauth, |d, t| last = (d, t)).unwrap();
    assert_eq!(out, r.a.join("video (2).mp4"));
    assert_eq!(last, (50 * 1024 * 1024, 50 * 1024 * 1024));
    let s = run(&r, Job::Sync("A".into(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(
        std::fs::metadata(r.cloud.join("Obsidian/A/video (2).mp4"))
            .unwrap()
            .len(),
        50 * 1024 * 1024
    );
    assert_eq!(
        std::fs::read_to_string(r.cloud.join("Obsidian/A/video.mp4")).unwrap(),
        "already here"
    );
}

// ---- vault actions (task 5.2) ----

fn input(r: &Rig, remote: &str, name: &str, create: bool) -> library::AddVaultInput {
    library::AddVaultInput {
        account_id: "acc".into(),
        remote_path: remote.into(),
        name: name.into(),
        local_path: r.root.join("local").join(name).to_string_lossy().into(),
        create,
    }
}

#[tokio::test]
async fn open_existing_remote_vault() {
    let r = rig();
    write(&r.cloud, "Obsidian/Lavoro/.obsidian/app.json", "{}");
    write(&r.cloud, "Obsidian/Lavoro/Daily/today.md", "hello");
    let v = r
        .core
        .add_vault(input(&r, "Obsidian/Lavoro", "Lavoro", false))
        .await
        .unwrap();
    assert!(r.core.config().vault(&v.id).is_some());
    let p = run(
        &r,
        Job::Preview {
            vault: v.id.clone(),
            resync: true,
        },
    )
    .await;
    assert!(p.outcome.is_success(), "{p:?}");
    ok(&run(&r, Job::Resync(v.id.clone())).await);
    let local = PathBuf::from(&v.local_path);
    assert_eq!(
        std::fs::read_to_string(local.join("Daily/today.md")).unwrap(),
        "hello"
    );
    assert!(local.join(".obsidian/app.json").exists());
}

#[tokio::test]
async fn new_vault_creates_remote_and_local_obsidian_folder() {
    let r = rig();
    let v = r
        .core
        .add_vault(input(&r, "Obsidian/Diario", "Diario", true))
        .await
        .unwrap();
    assert!(r.cloud.join("Obsidian/Diario/.obsidian").is_dir());
    let local = PathBuf::from(&v.local_path);
    assert!(local.join(".obsidian").is_dir());
    ok(&run(&r, Job::Resync(v.id.clone())).await);
    write(&local, "first.md", "1");
    ok(&run(&r, Job::Sync(v.id.clone(), SyncKind::Manual)).await);
    assert!(r.cloud.join("Obsidian/Diario/first.md").exists());
}

#[tokio::test]
async fn create_vault_here_keeps_existing_files() {
    let r = rig();
    write(&r.cloud, "Obsidian/Archivio/a.pdf", "A");
    write(&r.cloud, "Obsidian/Archivio/b.pdf", "B");
    let v = r
        .core
        .add_vault(input(&r, "Obsidian/Archivio", "Archivio", true))
        .await
        .unwrap();
    ok(&run(&r, Job::Resync(v.id.clone())).await);
    let local = PathBuf::from(&v.local_path);
    assert_eq!(std::fs::read_to_string(local.join("a.pdf")).unwrap(), "A");
    assert_eq!(std::fs::read_to_string(local.join("b.pdf")).unwrap(), "B");
    assert!(r.cloud.join("Obsidian/Archivio/a.pdf").exists());
    assert!(r.cloud.join("Obsidian/Archivio/.obsidian").is_dir());
    // Now listed as a vault.
    let root = list(&r, "Obsidian").await;
    assert!(root.iter().any(|e| e.name == "Archivio" && e.is_vault));
}

#[tokio::test]
async fn writes_outside_the_root_are_refused() {
    let r = rig();
    let e = r
        .core
        .add_vault(input(&r, "Other/X", "X", true))
        .await
        .unwrap_err();
    assert!(e.contains("inside the account's vault folder"), "{e}");
    assert!(
        !r.cloud.join("Other").exists(),
        "nothing created outside the root"
    );
    assert!(!r.root.join("local/X").exists());
}

#[tokio::test]
async fn remove_deletes_no_file() {
    let r = rig();
    write(&r.a, "keep.md", "k");
    ok(&run(&r, Job::Resync("A".into())).await);
    let paths = r.core.paths.clone();
    assert!(paths.vault_workdir("A").is_dir());
    r.core.remove_vault("A").await.unwrap();
    assert!(r.core.config().vault("A").is_none());
    assert!(!paths.vault_dir("A").exists() && !paths.vault_filters("A").exists());
    assert_eq!(std::fs::read_to_string(r.a.join("keep.md")).unwrap(), "k");
    assert_eq!(
        std::fs::read_to_string(r.cloud.join("Obsidian/A/keep.md")).unwrap(),
        "k"
    );
    // B is untouched and still syncs.
    write(&r.b, "b.md", "b");
    ok(&run(&r, Job::Resync("B".into())).await);
}

async fn delete_remote(r: &Rig, vault: &str) -> JobResult {
    r.exec.execute(Job::DeleteRemote(vault.into()), ctx()).await
}

#[tokio::test]
async fn delete_remote_purges_only_the_vault_folder() {
    let r = rig();
    write(&r.cloud.join("Obsidian/A"), "note.md", "x");
    write(&r.cloud.join("Obsidian/A"), ".obsidian/app.json", "{}");
    assert_eq!(delete_remote(&r, "A").await, JobResult::Deleted(Ok(())));
    assert!(!r.cloud.join("Obsidian/A").exists());
    assert!(
        r.cloud.join("Obsidian/B").exists(),
        "other vaults untouched"
    );
    // Already gone: still a success.
    assert_eq!(delete_remote(&r, "A").await, JobResult::Deleted(Ok(())));
}

#[tokio::test]
async fn delete_remote_refuses_paths_outside_the_vault_folder() {
    let r = rig();
    let mut cfg = r.core.config();
    cfg.vaults[1].remote_path = "Obsidian".into();
    *r.core.config.write().unwrap() = cfg;
    assert_eq!(
        delete_remote(&r, "B").await,
        JobResult::Rejected(om_lib::sync::coordinator::Rejection::NotConfigured)
    );
    assert!(r.cloud.join("Obsidian/A").exists());
}
