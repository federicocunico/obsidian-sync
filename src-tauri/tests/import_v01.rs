//! v0.1 import with the real bundled rclone (obsidian-manager-multicloud task 2.2): a vault
//! that v0.1 had initialized keeps syncing after the import without a resync, because the
//! listings, the filters file and its `.md5` sidecar are carried over under matching names.
//! Run with `cargo test --features integration`.
#![cfg(feature = "integration")]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use om_lib::app_state::AppCore;
use om_lib::config::import::{import_v01, ImportOutcome};
use om_lib::config::store::{self, AppPaths, Loaded};
use om_lib::config::{self, filters, RemoteTarget, State};
use om_lib::rclone::runner::{CancelHandle, RcloneRunner};
use om_lib::sync::classify::{Outcome, RunSummary};
use om_lib::sync::coordinator::{ExecCtx, Executor, Job, JobResult, SyncKind};
use om_lib::sync::engine::{EngineExecutor, SyncContext};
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

fn paths(root: &Path, id: &str) -> AppPaths {
    AppPaths {
        config_dir: root.join("config").join(id),
        data_dir: root.join("data").join(id),
        log_dir: root.join("logs").join(id),
    }
}

/// Provider for the v0.1 layout: one global filters file and workdir.
struct OldLayout(SyncContext);
impl om_lib::sync::engine::ContextProvider for OldLayout {
    fn sync_context(&self, _: &str) -> Result<SyncContext, om_lib::sync::coordinator::Rejection> {
        Ok(self.0.clone())
    }
    fn list_context(
        &self,
        _: &om_lib::sync::coordinator::ListArgs,
    ) -> Result<om_lib::sync::engine::ListContext, om_lib::sync::coordinator::Rejection> {
        Err(om_lib::sync::coordinator::Rejection::NotConfigured)
    }
    fn validate_context(
        &self,
        _: &om_lib::sync::coordinator::ValidateArgs,
    ) -> Result<om_lib::accounts::validate::ValidateContext, String> {
        Err("n/a".into())
    }
}

fn exec_ctx() -> ExecCtx {
    let (_h, rx) = CancelHandle::new();
    std::mem::forget(_h);
    ExecCtx {
        cancel: rx,
        progress: Arc::new(|_| {}),
    }
}

async fn run<E: Executor>(exec: &E, job: Job) -> RunSummary {
    match exec.execute(job, exec_ctx()).await {
        JobResult::Run(s) => s,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn imported_vault_syncs_without_resync() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let old = paths(root, config::import::OLD_IDENTIFIER);
    let new = paths(root, "io.github.federicocunico.obsidian-manager");
    old.ensure().unwrap();
    std::fs::create_dir_all(old.bisync_workdir()).unwrap();
    let vault = root.join("Vault");
    let remote_root = root.join("cloud");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(remote_root.join("Obsidian/Vault")).unwrap();
    std::fs::write(vault.join("note.md"), "v0.1").unwrap();

    // v0.1 installation: the account is an alias onto a local "cloud" folder.
    std::fs::write(
        old.rclone_conf(),
        format!(
            "[p_acc]\ntype = alias\nremote = {}\n",
            remote_root.to_string_lossy()
        ),
    )
    .unwrap();
    let vault_path = vault.to_string_lossy().to_string();
    let v1_config = serde_json::json!({
        "schema_version": 1,
        "vault": {
            "path": vault_path,
            "profile_id": "acc",
            "remote_target": {"folder_id": null, "path": "Obsidian/Vault"}
        },
        "sync": {"interval_min": 7, "extra_excludes": ["*.tmp"]},
        "profiles": [{
            "id": "acc", "label": "My Dropbox", "kind": "dropbox_oauth",
            "target": {"folder_id": null, "path": "Obsidian/Vault"},
            "validated_at": "2026-11-01T10:00:00Z"
        }]
    });
    std::fs::write(old.config_json(), v1_config.to_string()).unwrap();
    let filters_txt = filters::render(1, &["*.tmp".to_string()]).unwrap();
    std::fs::write(old.filters_txt(), &filters_txt).unwrap();

    // v0.1 initial resync, with its global workdir and filters file.
    let old_ctx = SyncContext {
        vault: vault.clone(),
        remote: "p_acc:Obsidian/Vault".into(),
        filters_file: old.filters_txt(),
        workdir: old.bisync_workdir(),
        cache_dir: old.cache_dir(),
        excludes: filters::DEFAULT_EXCLUDES
            .iter()
            .map(|s| s.to_string())
            .chain(["*.tmp".to_string()])
            .collect(),
        windows: cfg!(windows),
        max_file: None,
    };
    let old_exec = EngineExecutor {
        engine: Arc::new(RcloneRunner::new(bundled(), old.rclone_conf())),
        provider: Arc::new(OldLayout(old_ctx)),
        runlog: Arc::new(RunLog::new(old.runs_dir())),
        on_step: Arc::new(|_| {}),
        skips: Default::default(),
    };
    let s = run(&old_exec, Job::Resync("v".into())).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert!(
        om_lib::config::import::md5_path(&old.filters_txt()).exists(),
        "bisync writes the filters .md5 sidecar"
    );
    let old_fp = config::baseline_fingerprint(
        &vault_path,
        "acc",
        &RemoteTarget {
            folder_id: None,
            path: "Obsidian/Vault".into(),
        },
        &filters_txt,
    );
    store::write_json(
        &old.state_json(),
        &State {
            initialized: true,
            baseline_fingerprint: Some(old_fp),
            ..State::default()
        },
    )
    .unwrap();

    // Import into the new identifier.
    let out = import_v01(&old, &new);
    assert_eq!(
        out,
        ImportOutcome::Imported {
            vault: Some("Vault".into())
        }
    );
    let Loaded::Ok(cfg) = store::load_config(&new).unwrap() else {
        panic!("imported config not readable");
    };
    let v = cfg.vaults[0].clone();
    assert_eq!(v.interval_min, 7);
    assert_eq!(v.extra_excludes, vec!["*.tmp".to_string()]);
    assert_eq!(cfg.accounts[0].root.path, "Obsidian");
    let state = store::load_vault_state(&new, &v.id).unwrap();
    let fp = AppCore::fingerprint_of(&cfg, &v.id);
    assert!(
        state.is_initialized_for(fp.as_deref()),
        "the imported vault keeps its baseline"
    );

    // The next sync uses the per-vault layout and needs no resync.
    std::fs::write(vault.join("after-import.md"), "new").unwrap();
    let runner = Arc::new(RcloneRunner::new(bundled(), new.rclone_conf()));
    let core = Arc::new(AppCore::new(new.clone(), cfg, runner.clone()));
    let exec = EngineExecutor {
        engine: runner,
        provider: core,
        runlog: Arc::new(RunLog::new(new.runs_dir())),
        on_step: Arc::new(|_| {}),
        skips: Default::default(),
    };
    let s = run(&exec, Job::Sync(v.id.clone(), SyncKind::Manual)).await;
    assert_eq!(s.outcome, Outcome::Success, "{s:?}");
    assert_eq!(
        std::fs::read_to_string(remote_root.join("Obsidian/Vault/after-import.md")).unwrap(),
        "new"
    );
    // The old installation is untouched.
    assert!(old.config_json().exists() && old.filters_txt().exists());
}
