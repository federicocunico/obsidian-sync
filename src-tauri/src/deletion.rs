//! Deleting a vault (vault-deletion spec, design D2): gates, then freeze → remote → local →
//! library, stopping at the first failure. The steps go through [`DeleteOps`] so the pipeline
//! is unit-tested with fakes; `AppCore` provides the real ones.

use serde::{Deserialize, Serialize};

use crate::config::Vault;
use crate::library;
use crate::sync::engine::deletable_remote_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Remove from the library only; no file is deleted.
    Library,
    /// Also move the local folder to the system trash.
    Local,
    /// Also move the remote folder to the provider's trash.
    Everywhere,
}

impl Scope {
    pub fn deletes_files(self) -> bool {
        self != Scope::Library
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "snake_case")]
pub enum Step {
    Done,
    /// Not part of the chosen scope.
    Skipped,
    Failed(String),
    /// Not attempted because an earlier step failed.
    NotRun,
}

/// What happened to each part (the dialog's step list).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteReport {
    pub remote: Step,
    pub local: Step,
    pub library: Step,
}

impl DeleteReport {
    pub fn complete(&self) -> bool {
        self.library == Step::Done
    }
}

/// Whether Obsidian has a vault open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsidianGate {
    NotRunning,
    RunningVaultClosed,
    RunningVaultOpen,
    /// Obsidian runs but its registry cannot be read: treated as open (fail closed).
    RunningUnknown,
}

#[allow(async_fn_in_trait)]
pub trait DeleteOps {
    fn obsidian(&self, local_path: &str) -> ObsidianGate;
    fn account_root(&self, account_id: &str) -> Option<String>;
    /// Freeze the vault; `false` when that is impossible.
    async fn retire(&self, vault_id: &str) -> bool;
    /// The user cancelled while `retire` was waiting.
    fn cancelled(&self, vault_id: &str) -> bool;
    fn unretire(&self, vault_id: &str);
    async fn delete_remote(&self, vault_id: &str) -> Result<(), String>;
    fn trash_local(&self, path: &str) -> Result<(), String>;
    fn local_exists(&self, path: &str) -> bool;
    async fn remove_from_library(&self, vault_id: &str) -> Result<(), String>;
    fn mark_incomplete(&self, vault_id: &str);
    /// Best effort, only while Obsidian is closed.
    fn unregister(&self, local_path: &str);
}

/// Check everything that must hold before anything is touched. `Err` = refused, nothing done.
pub fn gates(
    ops: &impl DeleteOps,
    vault: &Vault,
    scope: Scope,
    confirm_name: &str,
) -> Result<(), String> {
    if !scope.deletes_files() {
        return Ok(());
    }
    if confirm_name.trim() != vault.name {
        return Err("Type the vault's exact name to confirm".into());
    }
    match ops.obsidian(&vault.local_path) {
        ObsidianGate::NotRunning | ObsidianGate::RunningVaultClosed => {}
        ObsidianGate::RunningVaultOpen | ObsidianGate::RunningUnknown => {
            return Err(format!("Close {} in Obsidian first", vault.name));
        }
    }
    if let Some(r) = library::protected_reason(
        std::path::Path::new(&vault.local_path),
        library::home_dir().as_deref(),
    ) {
        return Err(r);
    }
    if scope == Scope::Everywhere {
        let root = ops
            .account_root(&vault.account_id)
            .ok_or("The vault's account is missing")?;
        if !deletable_remote_path(&root, &vault.remote_path) {
            return Err("The remote folder is not inside the account's vault folder".into());
        }
    }
    Ok(())
}

/// Run the deletion. `Err` = refused or cancelled before anything was deleted; `Ok(report)`
/// otherwise, possibly partial (the vault then stays in the library, paused).
pub async fn run(
    ops: &impl DeleteOps,
    vault: &Vault,
    scope: Scope,
    confirm_name: &str,
) -> Result<DeleteReport, String> {
    gates(ops, vault, scope, confirm_name)?;
    if !ops.retire(&vault.id).await {
        return Err("This vault cannot be deleted right now".into());
    }
    if ops.cancelled(&vault.id) {
        ops.unretire(&vault.id);
        return Err("Deletion cancelled; nothing was deleted".into());
    }
    let mut report = DeleteReport {
        remote: Step::Skipped,
        local: Step::Skipped,
        library: Step::NotRun,
    };
    if scope == Scope::Everywhere {
        match ops.delete_remote(&vault.id).await {
            Ok(()) => report.remote = Step::Done,
            Err(e) => {
                report.remote = Step::Failed(e);
                report.local = Step::NotRun;
                ops.mark_incomplete(&vault.id);
                return Ok(report);
            }
        }
    }
    if scope.deletes_files() {
        // A folder that is already gone counts as deleted.
        if ops.local_exists(&vault.local_path) {
            if let Err(e) = ops.trash_local(&vault.local_path) {
                report.local = Step::Failed(e);
                ops.mark_incomplete(&vault.id);
                return Ok(report);
            }
        }
        report.local = Step::Done;
    }
    if let Err(e) = ops.remove_from_library(&vault.id).await {
        report.library = Step::Failed(e);
        ops.mark_incomplete(&vault.id);
        return Ok(report);
    }
    report.library = Step::Done;
    if scope.deletes_files() && ops.obsidian(&vault.local_path) == ObsidianGate::NotRunning {
        ops.unregister(&vault.local_path);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        gate: Option<ObsidianGate>,
        remote_err: Option<String>,
        local_err: Option<String>,
        cancelled: bool,
        log: RefCell<Vec<String>>,
    }

    impl Fake {
        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }
        fn push(&self, s: &str) {
            self.log.borrow_mut().push(s.into());
        }
    }

    impl DeleteOps for Fake {
        fn obsidian(&self, _: &str) -> ObsidianGate {
            self.gate.unwrap_or(ObsidianGate::NotRunning)
        }
        fn account_root(&self, _: &str) -> Option<String> {
            Some("Obsidian".into())
        }
        async fn retire(&self, _: &str) -> bool {
            self.push("retire");
            true
        }
        fn cancelled(&self, _: &str) -> bool {
            self.cancelled
        }
        fn unretire(&self, _: &str) {
            self.push("unretire");
        }
        async fn delete_remote(&self, _: &str) -> Result<(), String> {
            self.push("remote");
            self.remote_err.clone().map_or(Ok(()), Err)
        }
        fn trash_local(&self, _: &str) -> Result<(), String> {
            self.push("local");
            self.local_err.clone().map_or(Ok(()), Err)
        }
        fn local_exists(&self, _: &str) -> bool {
            true
        }
        async fn remove_from_library(&self, _: &str) -> Result<(), String> {
            self.push("library");
            Ok(())
        }
        fn mark_incomplete(&self, _: &str) {
            self.push("paused");
        }
        fn unregister(&self, _: &str) {
            self.push("unregister");
        }
    }

    fn vault() -> Vault {
        let local = if cfg!(windows) {
            r"C:\Users\me\Documents\Obsidian\Lavoro"
        } else {
            "/Users/me/Documents/Obsidian/Lavoro"
        };
        serde_json::from_value(serde_json::json!({
            "id": "l", "name": "Lavoro", "account_id": "a",
            "remote_path": "Obsidian/Lavoro", "local_path": local
        }))
        .unwrap()
    }

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn each_scope_runs_its_steps_in_order() {
        let f = Fake::default();
        let r = block_on(run(&f, &vault(), Scope::Everywhere, " Lavoro ")).unwrap();
        assert!(r.complete());
        assert_eq!(
            (r.remote.clone(), r.local.clone()),
            (Step::Done, Step::Done)
        );
        assert_eq!(
            f.log(),
            ["retire", "remote", "local", "library", "unregister"]
        );

        let f = Fake::default();
        let r = block_on(run(&f, &vault(), Scope::Local, "Lavoro")).unwrap();
        assert_eq!(r.remote, Step::Skipped);
        assert_eq!(f.log(), ["retire", "local", "library", "unregister"]);

        let f = Fake::default();
        let r = block_on(run(&f, &vault(), Scope::Library, "")).unwrap();
        assert_eq!(
            (r.remote, r.local, r.library),
            (Step::Skipped, Step::Skipped, Step::Done)
        );
        assert_eq!(
            f.log(),
            ["retire", "library"],
            "library only deletes no file"
        );
    }

    #[test]
    fn wrong_name_and_open_vault_are_refused_before_anything_runs() {
        let f = Fake::default();
        assert!(block_on(run(&f, &vault(), Scope::Everywhere, "lavoro")).is_err());
        for g in [ObsidianGate::RunningVaultOpen, ObsidianGate::RunningUnknown] {
            let f = Fake {
                gate: Some(g),
                ..Default::default()
            };
            let e = block_on(run(&f, &vault(), Scope::Local, "Lavoro")).unwrap_err();
            assert_eq!(e, "Close Lavoro in Obsidian first");
            assert!(f.log().is_empty());
        }
        // Library only needs no gate.
        let f = Fake {
            gate: Some(ObsidianGate::RunningVaultOpen),
            ..Default::default()
        };
        assert!(block_on(run(&f, &vault(), Scope::Library, "")).is_ok());
    }

    #[test]
    fn remote_failure_keeps_local_files_and_the_library_entry() {
        let f = Fake {
            remote_err: Some("Network unreachable".into()),
            ..Default::default()
        };
        let r = block_on(run(&f, &vault(), Scope::Everywhere, "Lavoro")).unwrap();
        assert!(!r.complete());
        assert_eq!(r.remote, Step::Failed("Network unreachable".into()));
        assert_eq!((r.local, r.library), (Step::NotRun, Step::NotRun));
        assert_eq!(f.log(), ["retire", "remote", "paused"]);
    }

    #[test]
    fn local_failure_pauses_and_keeps_the_entry() {
        let f = Fake {
            local_err: Some("no Recycle Bin".into()),
            ..Default::default()
        };
        let r = block_on(run(&f, &vault(), Scope::Everywhere, "Lavoro")).unwrap();
        assert_eq!(r.remote, Step::Done);
        assert_eq!(r.local, Step::Failed("no Recycle Bin".into()));
        assert_eq!(f.log(), ["retire", "remote", "local", "paused"]);
    }

    #[test]
    fn cancel_while_waiting_deletes_nothing() {
        let f = Fake {
            cancelled: true,
            ..Default::default()
        };
        assert!(block_on(run(&f, &vault(), Scope::Everywhere, "Lavoro")).is_err());
        assert_eq!(f.log(), ["retire", "unretire"]);
    }

    #[test]
    fn obsidian_running_keeps_the_registry_entry() {
        let f = Fake {
            gate: Some(ObsidianGate::RunningVaultClosed),
            ..Default::default()
        };
        block_on(run(&f, &vault(), Scope::Local, "Lavoro")).unwrap();
        assert!(!f.log().contains(&"unregister".to_string()));
    }
}
