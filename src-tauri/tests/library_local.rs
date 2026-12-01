//! Vault library against a local test remote with the real bundled rclone: per-vault executor
//! (task 3.3), remote listing (5.1) and dropped files (5.3). The account is an rclone `alias`
//! onto a temporary "cloud" folder, and `AppCore` provides the real per-vault contexts.
//! Run with `cargo test --features integration`.
#![cfg(feature = "integration")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ogl_lib::accounts::profiles;
use ogl_lib::app_state::AppCore;
use ogl_lib::config::store::AppPaths;
use ogl_lib::config::{filters, Config, Profile, ProfileKind, RemoteTarget, Vault};
use ogl_lib::library;
use ogl_lib::rclone::runner::{CancelHandle, RcloneRunner};
use ogl_lib::sync::classify::{Outcome, RunSummary};
use ogl_lib::sync::coordinator::{
    ExecCtx, Executor, Job, JobResult, ListArgs, RemoteEntry, SyncKind,
};
use ogl_lib::sync::engine::EngineExecutor;
use ogl_lib::sync::runs::RunLog;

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
    cloud: PathBuf,
    a: PathBuf,
    b: PathBuf,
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
        extra_excludes: vec![],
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
            filters::render(&v.extra_excludes).unwrap(),
        )
        .unwrap();
    }
    let runner = Arc::new(RcloneRunner::new(bundled(), paths.rclone_conf()));
    let core = Arc::new(AppCore::new(paths.clone(), cfg, runner.clone()));
    let exec = EngineExecutor {
        engine: runner,
        provider: core,
        runlog: Arc::new(RunLog::new(paths.runs_dir())),
        on_step: Arc::new(|_| {}),
    };
    Rig {
        _tmp: tmp,
        cloud,
        a,
        b,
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
