//! Evidence is produced by a host-owned verifier, never accepted from UI/model JSON.
//! The runner is injected by the existing run's tool/approval/sandbox boundary.
use super::*;
use deepagent_verification::{
    Command, CommandOutput, CommandRunner, VerificationReport, VerificationStep, Verifier,
};
use deepagent_workspace::git_sdk::ExecutionLease;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationCheck {
    pub name: String,
    pub passed: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationVerification {
    #[serde(default)]
    pub run_id: Option<String>,
    pub revision: String,
    pub baseline: String,
    pub plan_digest: String,
    pub status: String,
    pub checks: Vec<IntegrationCheck>,
}
struct ValidationLease {
    _queue: fs::File,
    _execution: ExecutionLease,
    id: String,
    candidate: IntegrationCandidate,
}

struct CancellableRunner {
    inner: Arc<dyn CommandRunner>,
    cancellation: CancellationToken,
}
#[async_trait::async_trait]
impl CommandRunner for CancellableRunner {
    async fn run(&self, command: &Command) -> Result<CommandOutput> {
        if self.cancellation.is_cancelled() {
            return Err(CoreError::other("integration verification cancelled"));
        }
        self.inner.run(command).await
    }
}

impl GitIntegrationQueue {
    /// Bind an explicit desktop action to the exact reviewed queue head.
    pub fn validation_candidate(&self, id: &str, revision: &str) -> Result<IntegrationCandidate> {
        let _lock = self.lock()?;
        let (_, rows) = self.load()?;
        let index = turn(&rows, id)?;
        if !matches!(rows[index].state.as_str(), "prepared" | "validation_failed") {
            return Err(CoreError::invalid("请先生成候选或恢复中断阶段"));
        }
        let candidate = rows[index]
            .candidate
            .clone()
            .ok_or_else(|| CoreError::invalid("candidate missing"))?;
        if candidate.revision != revision {
            return Err(CoreError::invalid("候选版本已改变，请刷新后重新验证"));
        }
        self.manager().check_integration(&candidate).map_err(sdk)?;
        Ok(candidate)
    }

    /// Callers supply an already authorized runner. No default host executor is
    /// constructed here, and commands cannot choose a cwd outside the candidate.
    pub async fn validate(
        self: Arc<Self>,
        id: String,
        steps: Vec<VerificationStep>,
        runner: Arc<dyn CommandRunner>,
        cancellation: CancellationToken,
    ) -> Result<IntegrationEntry> {
        self.validate_owned(id, steps, runner, cancellation, None)
            .await
    }

    pub(crate) async fn validate_for_run(
        self: Arc<Self>,
        id: String,
        steps: Vec<VerificationStep>,
        runner: Arc<dyn CommandRunner>,
        cancellation: CancellationToken,
        owner: (String, String),
    ) -> Result<IntegrationEntry> {
        self.validate_owned(id, steps, runner, cancellation, Some(owner))
            .await
    }

    async fn validate_owned(
        self: Arc<Self>,
        id: String,
        steps: Vec<VerificationStep>,
        runner: Arc<dyn CommandRunner>,
        cancellation: CancellationToken,
        owner: Option<(String, String)>,
    ) -> Result<IntegrationEntry> {
        if cancellation.is_cancelled() {
            return Err(CoreError::other("integration verification cancelled"));
        }
        let _cancel_on_drop = cancellation.clone().drop_guard();
        // Dropping the caller requests cancellation, but does not abort this
        // owner. Its OS leases survive until the controlled runner has reaped.
        tokio::spawn(async move {
            let queue = self.clone();
            let (lease, steps) =
                tokio::task::spawn_blocking(move || queue.begin_validation(id, steps, owner))
                    .await
                    .map_err(join_error)??;
            let report = if cancellation.is_cancelled() {
                Err(CoreError::other("integration verification cancelled"))
            } else {
                Verifier::new(CancellableRunner {
                    inner: runner,
                    cancellation: cancellation.clone(),
                })
                .run_suite(&steps)
                .await
            };
            tokio::task::spawn_blocking(move || {
                self.finish_validation(lease, report, cancellation.is_cancelled())
            })
            .await
            .map_err(join_error)?
        })
        .await
        .map_err(join_error)?
    }

    fn begin_validation(
        &self,
        id: String,
        mut steps: Vec<VerificationStep>,
        owner: Option<(String, String)>,
    ) -> Result<(ValidationLease, Vec<VerificationStep>)> {
        let queue_lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let index = turn(&rows, &id)?;
        if !matches!(rows[index].state.as_str(), "prepared" | "validation_failed") {
            return Err(CoreError::invalid(
                "prepare or recover the candidate before verification",
            ));
        }
        let candidate = rows[index]
            .candidate
            .clone()
            .ok_or_else(|| CoreError::invalid("candidate missing"))?;
        self.manager().check_integration(&candidate).map_err(sdk)?;
        if owner
            .as_ref()
            .is_some_and(|(_, revision)| revision != &candidate.revision)
        {
            return Err(CoreError::invalid("候选版本已改变，请刷新后重新验证"));
        }
        normalize_steps(&candidate.path, &mut steps)?;
        let digest = serde_json::to_vec(
            &steps
                .iter()
                .map(|s| {
                    (
                        &s.name,
                        &s.command.program,
                        &s.command.args,
                        &s.command.cwd,
                        s.fatal,
                    )
                })
                .collect::<Vec<_>>(),
        )?;
        let lease = self
            .manager()
            .begin_execution(&candidate.name, &candidate.path)
            .map_err(sdk)?;
        rows[index].verification_required = true;
        rows[index].verification = Some(IntegrationVerification {
            run_id: owner.map(|(run_id, _)| run_id),
            revision: candidate.revision.clone(),
            baseline: candidate.baseline.clone(),
            plan_digest: format!("{:x}", Sha256::digest(digest)),
            status: "running".into(),
            checks: Vec::new(),
        });
        rows[index].state = "validating".into();
        rows[index].error = None;
        rows[index].record("validating")?;
        if let Err(error) = self.save(raw.as_deref(), &rows) {
            // Retain metadata if unlock fails; recovery remains explicit.
            let _ = self
                .manager()
                .set_running(&candidate.name, &candidate.path, false);
            return Err(error);
        }
        Ok((
            ValidationLease {
                _queue: queue_lock,
                _execution: lease,
                id,
                candidate,
            },
            steps,
        ))
    }

    fn finish_validation(
        &self,
        lease: ValidationLease,
        report: Result<VerificationReport>,
        cancelled: bool,
    ) -> Result<IntegrationEntry> {
        let (raw, mut rows) = self.load()?;
        let index = turn(&rows, &lease.id)?;
        if rows[index].state != "validating"
            || rows[index].candidate.as_ref().map(|c| &c.revision)
                != Some(&lease.candidate.revision)
        {
            return Err(CoreError::invalid(
                "verification ownership changed; candidate retained",
            ));
        }
        self.manager()
            .set_running(&lease.candidate.name, &lease.candidate.path, false)
            .map_err(sdk)?;
        let unchanged = self.manager().check_integration(&lease.candidate).is_ok();
        let (status, passed) = if cancelled {
            ("cancelled", false)
        } else if !unchanged {
            ("stale", false)
        } else if report
            .as_ref()
            .is_ok_and(|report| report.passed && !report.steps.is_empty())
        {
            ("passed", true)
        } else {
            ("failed", false)
        };
        let evidence = rows[index]
            .verification
            .as_mut()
            .ok_or_else(|| CoreError::invalid("verification evidence missing"))?;
        evidence.status = status.into();
        evidence.checks = report
            .as_ref()
            .map(|report| {
                report
                    .steps
                    .iter()
                    .map(|step| IntegrationCheck {
                        name: step.name.chars().take(100).collect(),
                        passed: step.passed,
                    })
                    .collect()
            })
            .unwrap_or_default();
        rows[index].state = if passed {
            "prepared"
        } else if status == "stale" {
            "stale"
        } else {
            "validation_failed"
        }
        .into();
        rows[index].error = if passed {
            None
        } else {
            Some("组合验证未通过或已失效；成果保留，请查看会话验证记录后重试".into())
        };
        rows[index].record(if passed {
            "validated"
        } else {
            "validation_failed"
        })?;
        self.save(raw.as_deref(), &rows)?;
        Ok(rows[index].clone())
    }
}

fn normalize_steps(root: &Path, steps: &mut [VerificationStep]) -> Result<()> {
    if steps.is_empty() || steps.len() > 16 {
        return Err(CoreError::invalid("verification requires 1..16 checks"));
    }
    let root = root.canonicalize().map_err(io)?;
    for step in steps {
        if step.name.is_empty()
            || step.name.len() > 400
            || step.command.program.is_empty()
            || step.command.program.len() > 512
            || step.command.args.len() > 64
            || std::iter::once(&step.command.program)
                .chain(step.command.args.iter())
                .any(|s| s.len() > 4096 || s.contains('\0'))
        {
            return Err(CoreError::invalid("invalid verification command"));
        }
        let cwd = step
            .command
            .cwd
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| root.clone())
            .canonicalize()
            .map_err(io)?;
        if !cwd.starts_with(&root) {
            return Err(CoreError::invalid("verification cwd escapes candidate"));
        }
        step.command.cwd = Some(cwd.to_string_lossy().into());
    }
    Ok(())
}
fn join_error(error: tokio::task::JoinError) -> CoreError {
    CoreError::other(format!("integration verification worker: {error}"))
}
