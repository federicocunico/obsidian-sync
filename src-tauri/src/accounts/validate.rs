//! Five-step account validation pipeline (design D8).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Config,
    Connect,
    Target,
    Quota,
    WriteProbe,
}

impl Step {
    pub const ALL: [Step; 5] = [
        Step::Config,
        Step::Connect,
        Step::Target,
        Step::Quota,
        Step::WriteProbe,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Step::Config => "Configuration check",
            Step::Connect => "Connectivity and authentication",
            Step::Target => "Target folder access",
            Step::Quota => "Storage quota",
            Step::WriteProbe => "Write probe",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Passed,
    Warning,
    NotReported,
    Failed,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepResult {
    pub step: Step,
    pub status: StepStatus,
    pub duration_ms: u64,
    #[serde(default)]
    pub cause: Option<String>,
    #[serde(default)]
    pub fixes: Vec<String>,
    #[serde(default)]
    pub excerpt: Option<String>,
    /// Extra information (quota numbers, warnings, leftover probe file).
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub free: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub profile_id: String,
    pub steps: Vec<StepResult>,
    pub passed: bool,
    #[serde(default)]
    pub quota: Option<Quota>,
    /// Step 3 found a missing path target that can be created after confirmation.
    #[serde(default)]
    pub can_create_folder: bool,
    #[serde(default)]
    pub diag_file: Option<String>,
    #[serde(default)]
    pub validated_at: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Pipeline
// ---------------------------------------------------------------------------------------------

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::watch;

use crate::config::{Profile, ProfileKind};
use crate::rclone::args;
use crate::rclone::errors::{self, MatchedCause};
use crate::rclone::runner::{Engine, RunOutput, RunSpec};
use crate::sync::classify::{Outcome, RunSummary};
use crate::sync::runs::RunLog;

pub const STEP_BUDGET: Duration = Duration::from_secs(60);
pub const LOW_SPACE_BYTES: u64 = 100 * 1024 * 1024;
const PROBE_SIZE: usize = 1024;

/// Inputs resolved from the configuration for one (profile, target) pair.
#[derive(Debug, Clone)]
pub struct ValidateContext {
    pub profile: Profile,
    /// `p_<id>:` (with `root_folder_id` applied by the section).
    pub remote_root: String,
    /// `p_<id>:<path>`
    pub target: String,
    /// Path targets can be created on confirmation; folder-ID targets cannot.
    pub is_path_target: bool,
    pub sa_key: Option<PathBuf>,
    pub section_exists: bool,
    pub has_token: bool,
    /// Local vault, for the "vault may not fit" warning.
    pub vault: Option<PathBuf>,
}

struct Diag {
    path: PathBuf,
    text: String,
}

impl Diag {
    fn entry(&mut self, step: Step, out: Option<&RunOutput>, r: &StepResult) {
        use std::fmt::Write;
        let ts = chrono::Utc::now().to_rfc3339();
        let _ = writeln!(
            self.text,
            "[{ts}] step {} — {}",
            step_no(step),
            step.title()
        );
        if let Some(o) = out {
            let _ = writeln!(self.text, "  command:  {}", o.command);
            let _ = writeln!(
                self.text,
                "  exit:     {}",
                o.exit_code()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| format!("{:?}", o.term()))
            );
            let lines = o.acc.diagnostic_lines();
            for l in lines.iter().rev().take(20).rev() {
                let _ = writeln!(self.text, "  output:   {l}");
            }
        }
        let _ = writeln!(self.text, "  duration: {} ms", r.duration_ms);
        let _ = writeln!(self.text, "  status:   {:?}", r.status);
        if let Some(c) = &r.cause {
            let _ = writeln!(self.text, "  cause:    {c}");
        }
        for f in &r.fixes {
            let _ = writeln!(self.text, "  fix:      {f}");
        }
        if let Some(d) = &r.detail {
            let _ = writeln!(self.text, "  detail:   {d}");
        }
        // Redaction is applied to everything written, as a second line of defence.
        let _ = std::fs::write(&self.path, crate::rclone::redact::line(&self.text));
    }
}

fn step_no(s: Step) -> usize {
    Step::ALL.iter().position(|x| *x == s).unwrap() + 1
}

fn result(step: Step, status: StepStatus, started: Instant) -> StepResult {
    StepResult {
        step,
        status,
        duration_ms: started.elapsed().as_millis() as u64,
        cause: None,
        fixes: vec![],
        excerpt: None,
        detail: None,
    }
}

fn fail_from(step: Step, started: Instant, m: MatchedCause) -> StepResult {
    StepResult {
        cause: Some(m.cause),
        fixes: m.fixes,
        excerpt: Some(m.excerpt),
        ..result(step, StepStatus::Failed, started)
    }
}

fn map_failure(out: &RunOutput) -> MatchedCause {
    let lines = out.acc.diagnostic_lines();
    if out.deadline_hit {
        return MatchedCause {
            rule_id: "step_timeout".into(),
            outcome: Outcome::TransientError,
            cause: "The provider did not answer within 60 seconds".into(),
            fixes: vec!["Check your internet connection and retry".into()],
            excerpt: lines.last().copied().unwrap_or("").to_string(),
        };
    }
    errors::match_lines(lines.iter().copied()).unwrap_or_else(|| {
        let n = lines.len();
        errors::unrecognised(&lines[n.saturating_sub(3)..].join("\n"))
    })
}

fn ok(out: &RunOutput) -> bool {
    out.exit_code() == Some(0)
}

/// Run the pipeline. Steps stop at the first failure; later steps are reported as not run.
pub async fn run<E: Engine>(
    engine: &E,
    runlog: &RunLog,
    ctx: ValidateContext,
    create_missing: bool,
    on_step: Arc<dyn Fn(StepResult) + Send + Sync>,
    cancel: watch::Receiver<Option<Duration>>,
) -> ValidationReport {
    let id = uuid::Uuid::new_v4().to_string();
    let (diag_file, diag_path) = runlog.new_log_file("validation", &id);
    let mut diag = Diag {
        path: diag_path,
        text: String::new(),
    };
    let started_all = SystemTime::now();
    let t_all = Instant::now();
    let mut report = ValidationReport {
        profile_id: ctx.profile.id.clone(),
        diag_file: Some(diag_file.clone()),
        ..Default::default()
    };
    let mut failed: Option<MatchedCause> = None;
    let mut quota: Option<Quota> = None;

    let spec = |argv: Vec<String>| RunSpec {
        capture_stdout: true,
        deadline: Some(STEP_BUDGET),
        cancel: Some(cancel.clone()),
        ..RunSpec::new(argv)
    };

    for step in Step::ALL {
        if failed.is_some() {
            let r = result(step, StepStatus::NotRun, Instant::now());
            diag.entry(step, None, &r);
            on_step(r.clone());
            report.steps.push(r);
            continue;
        }
        on_step(result(step, StepStatus::Running, Instant::now()));
        let t = Instant::now();
        let (r, out): (StepResult, Option<RunOutput>) = match step {
            Step::Config => (config_check(&ctx, t), None),
            Step::Connect => {
                let out = engine.run(spec(args::about(&ctx.remote_root))).await;
                if ok(&out) {
                    quota = parse_about(&out.stdout);
                    (result(step, StepStatus::Passed, t), Some(out))
                } else if about_unsupported(&out) {
                    let out2 = engine.run(spec(args::lsjson(&ctx.target, false))).await;
                    let r = if ok(&out2) || is_not_found(&out2) {
                        // Authenticated; a missing folder is step 3's business.
                        result(step, StepStatus::Passed, t)
                    } else {
                        fail_from(step, t, map_failure(&out2))
                    };
                    (r, Some(out2))
                } else {
                    (fail_from(step, t, map_failure(&out)), Some(out))
                }
            }
            Step::Target => {
                let mut out = engine.run(spec(args::lsjson(&ctx.target, true))).await;
                if !ok(&out) && is_not_found(&out) && ctx.is_path_target && create_missing {
                    let mk = engine.run(spec(args::mkdir(&ctx.target))).await;
                    diag.entry(
                        step,
                        Some(&mk),
                        &StepResult {
                            detail: Some("Create folder (confirmed by the user)".into()),
                            ..result(
                                step,
                                if ok(&mk) {
                                    StepStatus::Passed
                                } else {
                                    StepStatus::Failed
                                },
                                t,
                            )
                        },
                    );
                    out = engine.run(spec(args::lsjson(&ctx.target, true))).await;
                }
                let r = if ok(&out) {
                    result(step, StepStatus::Passed, t)
                } else if is_not_found(&out) {
                    let mut m = map_failure(&out);
                    if ctx.profile.kind == ProfileKind::DriveServiceAccount {
                        m.cause = format!(
                            "Folder not found or not shared with {}",
                            ctx.profile
                                .client_email
                                .as_deref()
                                .unwrap_or("the Service Account")
                        );
                        m.fixes = vec![
                            "Share the folder (or Shared Drive) with the Service Account email as Editor/Content manager".into(),
                            "Check the folder ID or URL".into(),
                        ];
                    } else if ctx.is_path_target {
                        report.can_create_folder = true;
                        m.cause = "Folder not found".into();
                        m.fixes = vec!["Create folder".into(), "Check the folder path".into()];
                    }
                    fail_from(step, t, m)
                } else {
                    fail_from(step, t, map_failure(&out))
                };
                (r, Some(out))
            }
            Step::Quota => (quota_step(&ctx, quota, t).await, None),
            Step::WriteProbe => {
                let (r, out) = write_probe(engine, &ctx, &spec, t).await;
                (r, Some(out))
            }
        };
        if r.status == StepStatus::Failed {
            failed = Some(MatchedCause {
                rule_id: format!("step_{}", step_no(step)),
                outcome: out
                    .as_ref()
                    .map(|o| map_failure(o).outcome)
                    .unwrap_or(Outcome::ConfigError),
                cause: r.cause.clone().unwrap_or_default(),
                fixes: r.fixes.clone(),
                excerpt: r.excerpt.clone().unwrap_or_default(),
            });
        }
        diag.entry(step, out.as_ref(), &r);
        on_step(r.clone());
        report.steps.push(r);
    }
    report.quota = quota;
    report.passed = failed.is_none();
    if report.passed {
        report.validated_at = Some(chrono::Utc::now().to_rfc3339());
    }
    let summary = RunSummary {
        id,
        kind: "validation".into(),
        started_at: chrono::DateTime::<chrono::Utc>::from(started_all).to_rfc3339(),
        duration_ms: t_all.elapsed().as_millis() as u64,
        outcome: match &failed {
            None => Outcome::Success,
            Some(m) => m.outcome,
        },
        cause: failed,
        warnings: vec![],
        blocked: None,
        uploads: 0,
        downloads: 0,
        bytes: 0,
        conflicts: vec![],
        hazards: vec![],
        preview: None,
        log_file: diag_file,
        newly_skipped: vec![],
        vault: None,
    };
    let _ = runlog.append(summary);
    report
}

fn config_check(ctx: &ValidateContext, t: Instant) -> StepResult {
    let fail = |cause: String, fix: &str| StepResult {
        cause: Some(cause),
        fixes: vec![fix.into()],
        ..result(Step::Config, StepStatus::Failed, t)
    };
    if ctx.profile.kind == ProfileKind::DriveServiceAccount {
        let Some(key) = &ctx.sa_key else {
            return fail(
                "The Service Account key is missing".into(),
                "Add the account again with its JSON key",
            );
        };
        if let Err(e) = super::profiles::check_sa_key_file(key) {
            return fail(
                e,
                "Add the account again with a valid Service Account JSON key",
            );
        }
        if ctx.profile.client_email.as_deref().unwrap_or("").is_empty() {
            return fail(
                "The Service Account email is missing".into(),
                "Add the account again with its JSON key",
            );
        }
    }
    if !ctx.section_exists {
        return fail(
            "The account configuration is missing".into(),
            "Open Settings and add or re-select the account",
        );
    }
    if ctx.profile.kind.is_oauth() && !ctx.has_token {
        return fail("The account is not logged in".into(), "Log in again");
    }
    result(Step::Config, StepStatus::Passed, t)
}

fn about_unsupported(out: &RunOutput) -> bool {
    out.acc
        .diagnostic_lines()
        .iter()
        .any(|l| l.contains("doesn't support about") || l.contains("about not supported"))
}

fn is_not_found(out: &RunOutput) -> bool {
    out.acc.diagnostic_lines().iter().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("directory not found") || l.contains("not found") || l.contains("error 404")
    })
}

pub fn parse_about(stdout: &str) -> Option<Quota> {
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).ok()?;
    let get = |k: &str| v.get(k).and_then(|x| x.as_u64());
    Some(Quota {
        total: get("total"),
        used: get("used"),
        free: get("free"),
    })
}

fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", U[i])
}

async fn quota_step(ctx: &ValidateContext, q: Option<Quota>, t: Instant) -> StepResult {
    let reported = q.filter(|q| q.total.unwrap_or(0) > 0 || q.free.unwrap_or(0) > 0);
    let Some(q) = reported else {
        return StepResult {
            detail: Some("Not reported by provider".into()),
            ..result(Step::Quota, StepStatus::NotReported, t)
        };
    };
    let mut detail = format!(
        "Total {}, used {}, free {}",
        q.total.map(human).unwrap_or_else(|| "?".into()),
        q.used.map(human).unwrap_or_else(|| "?".into()),
        q.free.map(human).unwrap_or_else(|| "?".into())
    );
    let mut status = StepStatus::Passed;
    if let Some(free) = q.free {
        let vault_size = match &ctx.vault {
            Some(v) => {
                let v = v.clone();
                tokio::task::spawn_blocking(move || {
                    crate::sync::preflight::count_files(&v, &|_, _| false).1
                })
                .await
                .unwrap_or(0)
            }
            None => 0,
        };
        if free < LOW_SPACE_BYTES || free < vault_size {
            status = StepStatus::Warning;
            detail.push_str(&format!(
                ". Warning: the vault ({}) may not fit in the remaining space",
                human(vault_size)
            ));
        }
    }
    StepResult {
        detail: Some(detail),
        ..result(Step::Quota, status, t)
    }
}

async fn write_probe<E: Engine>(
    engine: &E,
    ctx: &ValidateContext,
    spec: &(dyn Fn(Vec<String>) -> RunSpec + Sync),
    t: Instant,
) -> (StepResult, RunOutput) {
    let name = format!(".ogl-probe-{}.tmp", uuid::Uuid::new_v4());
    let dst = if ctx.target.ends_with(':') {
        format!("{}{name}", ctx.target)
    } else {
        format!("{}/{name}", ctx.target)
    };
    let dir = std::env::temp_dir().join(format!("ogl-probe-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let src = dir.join(&name);
    if let Err(e) = std::fs::write(&src, vec![b'o'; PROBE_SIZE]) {
        let r = StepResult {
            cause: Some(format!("Could not create the local probe file: {e}")),
            fixes: vec!["Check free disk space and retry".into()],
            ..result(Step::WriteProbe, StepStatus::Failed, t)
        };
        return (r, RunOutput::default());
    }
    let up = engine.run(spec(args::copyto(&src, &dst))).await;
    let _ = std::fs::remove_file(&src);
    if !ok(&up) {
        let m = map_failure(&up);
        return (fail_from(Step::WriteProbe, t, m), up);
    }
    let check = engine.run(spec(args::lsjson_file(&dst))).await;
    let size_ok = ok(&check)
        && serde_json::from_str::<serde_json::Value>(check.stdout.trim())
            .ok()
            .and_then(|v| v.as_array().and_then(|a| a.first().cloned()))
            .and_then(|e| e.get("Size").and_then(|s| s.as_u64()))
            == Some(PROBE_SIZE as u64);
    let del = engine.run(spec(args::deletefile(&dst))).await;
    if !size_ok {
        let r = StepResult {
            cause: Some("The probe file was uploaded but could not be verified".into()),
            fixes: vec!["Retry; if it persists, check the provider's status page".into()],
            excerpt: check.acc.diagnostic_lines().last().map(|s| s.to_string()),
            ..result(Step::WriteProbe, StepStatus::Failed, t)
        };
        return (r, check);
    }
    if !ok(&del) {
        let r = StepResult {
            detail: Some(format!(
                "Warning: the probe file \"{name}\" could not be deleted; remove it from the remote folder"
            )),
            excerpt: del.acc.diagnostic_lines().last().map(|s| s.to_string()),
            ..result(Step::WriteProbe, StepStatus::Warning, t)
        };
        return (r, del);
    }
    (result(Step::WriteProbe, StepStatus::Passed, t), del)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::events::{fixture, parse};
    use crate::rclone::runner::{test_binary, RcloneRunner};
    use crate::sync::classify::Termination;
    use std::sync::Mutex;

    fn profile(kind: ProfileKind) -> Profile {
        Profile {
            id: "t".into(),
            label: "Test".into(),
            kind,
            client_email: Some("sa@proj.iam.gserviceaccount.com".into()),
            shared_drive_id: None,
            custom_client: false,
            identity: None,
            root: Default::default(),
            drive_id: None,
            app_client: false,
            validated_at: None,
        }
    }

    fn local_ctx(root: &std::path::Path, target: &str) -> ValidateContext {
        ValidateContext {
            profile: profile(ProfileKind::DropboxOauth),
            remote_root: format!("p_t:{}", root.display()),
            target: format!("p_t:{}", root.join(target).display()),
            is_path_target: true,
            sa_key: None,
            section_exists: true,
            has_token: true,
            vault: None,
        }
    }

    fn real_runner(dir: &std::path::Path) -> Option<RcloneRunner> {
        let bin = test_binary()?;
        let cfg = dir.join("rclone.conf");
        std::fs::write(&cfg, "[p_t]\ntype = local\n").unwrap();
        Some(RcloneRunner::new(bin, cfg))
    }

    type StepSink = Arc<dyn Fn(StepResult) + Send + Sync>;

    fn collect() -> (StepSink, Arc<Mutex<Vec<StepResult>>>) {
        let v = Arc::new(Mutex::new(vec![]));
        let v2 = v.clone();
        (Arc::new(move |r| v2.lock().unwrap().push(r)), v)
    }

    fn statuses(r: &ValidationReport) -> Vec<StepStatus> {
        r.steps.iter().map(|s| s.status).collect()
    }

    #[tokio::test]
    async fn local_remote_all_pass() {
        let d = tempfile::tempdir().unwrap();
        let Some(eng) = real_runner(d.path()) else {
            return;
        };
        let remote = d.path().join("remote");
        std::fs::create_dir_all(remote.join("Vault")).unwrap();
        let log = RunLog::new(d.path().join("runs"));
        let (on, events) = collect();
        let (_tx, rx) = watch::channel(None);
        let rep = run(&eng, &log, local_ctx(&remote, "Vault"), false, on, rx).await;
        assert!(rep.passed, "{rep:#?}");
        assert_eq!(statuses(&rep)[..3], [StepStatus::Passed; 3]);
        assert_eq!(rep.steps[4].status, StepStatus::Passed);
        assert!(rep.steps.iter().all(|s| s.duration_ms < 60_000));
        assert!(rep.validated_at.is_some());
        // Probe file cleaned up.
        assert_eq!(std::fs::read_dir(remote.join("Vault")).unwrap().count(), 0);
        // Streaming: a Running event precedes each finished step.
        let ev = events.lock().unwrap();
        assert_eq!(
            ev.iter()
                .filter(|e| e.status == StepStatus::Running)
                .count(),
            5
        );
        // Diagnostics log written and listed.
        let diag = log.read(rep.diag_file.as_deref().unwrap()).unwrap();
        assert!(diag.contains("step 5 — Write probe"));
        assert!(diag.contains("command:  rclone"));
        assert_eq!(log.list().unwrap()[0].kind, "validation");
    }

    #[tokio::test]
    async fn missing_folder_stops_at_step_3_and_can_be_created() {
        let d = tempfile::tempdir().unwrap();
        let Some(eng) = real_runner(d.path()) else {
            return;
        };
        let remote = d.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap();
        let log = RunLog::new(d.path().join("runs"));
        let (on, _) = collect();
        let (_tx, rx) = watch::channel(None);
        let rep = run(
            &eng,
            &log,
            local_ctx(&remote, "Obsidian/MyVault"),
            false,
            on.clone(),
            rx.clone(),
        )
        .await;
        assert!(!rep.passed);
        assert_eq!(
            statuses(&rep),
            vec![
                StepStatus::Passed,
                StepStatus::Passed,
                StepStatus::Failed,
                StepStatus::NotRun,
                StepStatus::NotRun
            ]
        );
        assert_eq!(rep.steps[2].cause.as_deref(), Some("Folder not found"));
        assert!(rep.can_create_folder);
        // After explicit confirmation, the folder is created and validation continues.
        let rep = run(
            &eng,
            &log,
            local_ctx(&remote, "Obsidian/MyVault"),
            true,
            on,
            rx,
        )
        .await;
        assert!(rep.passed, "{rep:#?}");
        assert!(remote.join("Obsidian/MyVault").is_dir());
    }

    #[tokio::test]
    async fn sa_folder_not_shared_names_client_email() {
        let d = tempfile::tempdir().unwrap();
        let Some(eng) = real_runner(d.path()) else {
            return;
        };
        let remote = d.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap();
        let key = d.path().join("key.json");
        std::fs::write(&key, r#"{"type":"service_account","client_email":"sa@proj.iam.gserviceaccount.com","private_key":"-----BEGIN PRIVATE KEY-----\nx\n-----END PRIVATE KEY-----\n"}"#).unwrap();
        let mut ctx = local_ctx(&remote, "nope");
        ctx.profile = profile(ProfileKind::DriveServiceAccount);
        ctx.sa_key = Some(key);
        ctx.is_path_target = false;
        let log = RunLog::new(d.path().join("runs"));
        let (on, _) = collect();
        let (_tx, rx) = watch::channel(None);
        let rep = run(&eng, &log, ctx, false, on, rx).await;
        assert_eq!(
            rep.steps[2].cause.as_deref(),
            Some("Folder not found or not shared with sa@proj.iam.gserviceaccount.com")
        );
        assert!(!rep.can_create_folder);
    }

    /// Wraps the real runner and fails selected commands with scripted output.
    struct Scripted {
        inner: RcloneRunner,
        fail: Mutex<Vec<(&'static str, &'static str)>>,
    }

    impl Engine for Scripted {
        async fn run(&self, spec: RunSpec) -> RunOutput {
            let cmd = spec.args[0].clone();
            let hit = {
                let f = self.fail.lock().unwrap();
                f.iter().find(|(c, _)| *c == cmd).map(|(_, fx)| *fx)
            };
            if let Some(fx) = hit {
                let mut out = RunOutput {
                    termination: Some(Termination::Exited(1)),
                    command: format!("rclone {}", spec.args.join(" ")),
                    ..Default::default()
                };
                for l in fixture(fx).lines() {
                    out.acc.push(&parse(l));
                }
                return out;
            }
            self.inner.run(spec).await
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

    async fn scripted(
        fail: Vec<(&'static str, &'static str)>,
        kind: ProfileKind,
    ) -> Option<(ValidationReport, tempfile::TempDir)> {
        let d = tempfile::tempdir().unwrap();
        let inner = real_runner(d.path())?;
        let eng = Scripted {
            inner,
            fail: Mutex::new(fail),
        };
        let remote = d.path().join("remote");
        std::fs::create_dir_all(remote.join("V")).unwrap();
        let mut ctx = local_ctx(&remote, "V");
        if kind == ProfileKind::DriveServiceAccount {
            let key = d.path().join("key.json");
            std::fs::write(&key, r#"{"type":"service_account","client_email":"sa@proj.iam.gserviceaccount.com","private_key":"-----BEGIN PRIVATE KEY-----\nx\n-----END PRIVATE KEY-----\n"}"#).unwrap();
            ctx.profile = profile(kind);
            ctx.sa_key = Some(key);
        }
        let log = RunLog::new(d.path().join("runs"));
        let (on, _) = collect();
        let (_tx, rx) = watch::channel(None);
        Some((run(&eng, &log, ctx, false, on, rx).await, d))
    }

    #[tokio::test]
    async fn probe_cleanup_failure_is_a_warning() {
        let Some((rep, d)) = scripted(
            vec![("deletefile", "notfound.log")],
            ProfileKind::DropboxOauth,
        )
        .await
        else {
            return;
        };
        assert!(rep.passed);
        assert_eq!(rep.steps[4].status, StepStatus::Warning);
        let detail = rep.steps[4].detail.clone().unwrap();
        assert!(
            detail.contains(".ogl-probe-") && detail.contains("could not be deleted"),
            "{detail}"
        );
        // The leftover really is there (we skipped the delete).
        let left: Vec<_> = std::fs::read_dir(d.path().join("remote/V"))
            .unwrap()
            .collect();
        assert_eq!(left.len(), 1);
    }

    #[tokio::test]
    async fn sa_without_quota_fails_write_probe() {
        let Some((rep, d)) = scripted(
            vec![("copyto", "synthetic-sa-quota.log")],
            ProfileKind::DriveServiceAccount,
        )
        .await
        else {
            return;
        };
        assert!(!rep.passed);
        let s = &rep.steps[4];
        assert_eq!(s.status, StepStatus::Failed);
        assert_eq!(
            s.cause.as_deref(),
            Some("This Service Account has no storage quota and cannot save files in My Drive")
        );
        assert_eq!(
            s.fixes,
            vec!["Use a Shared Drive", "Use Google Drive user login instead"]
        );
        assert!(s
            .excerpt
            .as_deref()
            .unwrap()
            .contains("storageQuotaExceeded"));
        // No secret in the diagnostics log.
        let diag = RunLog::new(d.path().join("runs"))
            .read(rep.diag_file.as_deref().unwrap())
            .unwrap();
        assert!(!diag.contains("BEGIN PRIVATE KEY"));
    }

    #[tokio::test]
    async fn provider_errors_map_at_connect_step() {
        for (fx, cause) in [
            ("drvauth.log", "The account is no longer authorized"),
            ("off.log", "Network unreachable"),
            ("synthetic-dropbox-space.log", "Storage quota exceeded"),
        ] {
            let Some((rep, _d)) = scripted(vec![("about", fx)], ProfileKind::DropboxOauth).await
            else {
                return;
            };
            assert_eq!(rep.steps[1].status, StepStatus::Failed, "{fx}");
            assert_eq!(rep.steps[1].cause.as_deref(), Some(cause), "{fx}");
            assert!(rep.steps[1]
                .excerpt
                .as_deref()
                .is_some_and(|e| !e.is_empty()));
            assert!(!rep.steps[1].fixes.is_empty());
            assert_eq!(rep.steps[2].status, StepStatus::NotRun);
        }
        let Some((rep, _d)) = scripted(vec![("about", "off.log")], ProfileKind::DropboxOauth).await
        else {
            return;
        };
        assert_eq!(
            rep.steps[1].fixes,
            vec!["Check your internet connection and retry"]
        );
    }

    #[test]
    fn quota_parsing_and_not_reported() {
        let q = parse_about("{\n\t\"total\": 100,\n\t\"used\": 10,\n\t\"free\": 90\n}").unwrap();
        assert_eq!(
            q,
            Quota {
                total: Some(100),
                used: Some(10),
                free: Some(90)
            }
        );
        let q = parse_about("{}").unwrap();
        assert_eq!(q.total, None);
    }

    #[tokio::test]
    async fn quota_warning_when_vault_does_not_fit() {
        let d = tempfile::tempdir().unwrap();
        let vault = d.path().join("v");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("big"), vec![0u8; 300_000]).unwrap();
        let mut ctx = local_ctx(d.path(), "x");
        ctx.vault = Some(vault);
        let mb = 1024 * 1024;
        let r = quota_step(
            &ctx,
            Some(Quota {
                total: Some(1000 * mb),
                used: Some(700 * mb),
                free: Some(300 * mb),
            }),
            Instant::now(),
        )
        .await;
        assert_eq!(r.status, StepStatus::Passed);
        let r = quota_step(
            &ctx,
            Some(Quota {
                total: Some(1000),
                used: Some(900),
                free: Some(100),
            }),
            Instant::now(),
        )
        .await;
        assert_eq!(r.status, StepStatus::Warning);
        assert!(r.detail.unwrap().contains("may not fit"));
        let r = quota_step(&ctx, Some(Quota::default()), Instant::now()).await;
        assert_eq!(r.status, StepStatus::NotReported);
        assert_eq!(r.detail.as_deref(), Some("Not reported by provider"));
    }
}
