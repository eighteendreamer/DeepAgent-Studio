//! One strategy per approved invocation. Only a probe or a read-only
//! verification can be repeated. The user command is always dispatched once.
use super::*;
use deepagent_tools::recovery::{access_denied, RecoveryAction};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, Debug)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Plan,
    Execute,
    Verify,
    Recover,
}

pub(super) struct Strategy {
    intent: &'static str,
    context: ToolExecutionContext,
    started: Instant,
    phases: Vec<Phase>,
    repairs: Vec<&'static str>,
}

impl Strategy {
    pub(super) fn new(intent: &'static str, context: ToolExecutionContext) -> Self {
        Self {
            intent,
            context,
            started: Instant::now(),
            phases: vec![Phase::Plan],
            repairs: Vec::new(),
        }
    }

    pub(super) fn remaining(&self) -> Result<ToolExecutionContext> {
        if self.context.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        let left = self
            .context
            .timeout()
            .saturating_sub(self.started.elapsed());
        if left.is_zero() {
            return Err(CoreError::other("operation timed out"));
        }
        Ok(self.context.clone().with_timeout(left))
    }

    pub(super) fn execute(&mut self) -> Result<ToolExecutionContext> {
        let ctx = self.remaining()?;
        if self.phases.last() != Some(&Phase::Plan) {
            return Err(CoreError::other("execution already dispatched"));
        }
        self.phases.push(Phase::Execute);
        Ok(ctx)
    }

    pub(super) fn verify(&mut self) {
        debug_assert_eq!(self.phases.last(), Some(&Phase::Execute));
        self.phases.push(Phase::Verify);
    }

    fn repair(&mut self, action: &'static str, resume: Phase) -> Result<()> {
        self.remaining()?;
        if self.phases.last() != Some(&resume) || self.repairs.contains(&action) {
            return Err(CoreError::other("recovery budget exhausted"));
        }
        self.repairs.push(action);
        self.phases.extend([Phase::Recover, resume]);
        Ok(())
    }

    /// Allow a late publisher a short grace period, within the original deadline.
    pub(super) async fn recheck(&mut self) -> Result<()> {
        let ctx = self.remaining()?;
        let delay = Duration::from_millis(120);
        if ctx.timeout() <= delay {
            return Err(CoreError::other("output verification timed out"));
        }
        self.repair("recheck_outputs", Phase::Verify)?;
        tokio::select! {
            _ = ctx.cancelled() => Err(CoreError::other("cancelled")),
            _ = tokio::time::sleep(delay) => self.remaining().map(|_| ()),
        }
    }

    pub(super) fn finish(mut self, outcome: Result<ToolOutput>, code: &str) -> ToolOutput {
        let mut out = outcome.unwrap_or_else(|error| failure(code, error));
        let mut receipt = json!({"intent":self.intent,"repairs":self.repairs});
        if !out.ok {
            let code = out.value["code"].as_str().unwrap_or_default();
            let detail = out.value["error"]
                .as_str()
                .or_else(|| out.value["stderr"].as_str())
                .unwrap_or_default();
            let (cause, action) = classify(code, detail, self.context.is_cancelled());
            receipt["failed_phase"] = json!(self.phases.last());
            receipt["cause"] = cause.into();
            receipt["next_action"] = json!(action);
            self.phases.push(Phase::Recover);
        }
        receipt["phases"] = json!(self.phases);
        out.value["execution"] = receipt;
        out
    }
}

fn classify<'a>(code: &'a str, detail: &str, cancelled: bool) -> (&'a str, RecoveryAction) {
    use RecoveryAction::*;
    let text = detail.to_ascii_lowercase();
    if cancelled || code == "cancelled" || text.contains("cancelled") {
        ("cancelled", Stop)
    } else if code == "timeout" || text.contains("timed out") {
        ("timeout", Stop)
    } else if code == "access_denied"
        || access_denied(&text)
        || [
            "explicit approval",
            "escapes the workspace",
            "sensitive",
            "unsupported_policy",
            "traversal",
            "cannot follow a link",
        ]
        .iter()
        .any(|s| text.contains(s))
    {
        ("access_denied", RespectBoundary)
    } else if matches!(code, "resolution_failed" | "preflight_failed")
        || text.contains("runtime_missing")
        || text.contains("no compatible")
    {
        (code, CheckRuntime)
    } else if matches!(code, "output_mismatch" | "output_missing") {
        (code, CheckOutputs)
    } else if code == "output_exists" {
        (code, ChooseNewOutput)
    } else if code == "input_missing"
        || text.contains("cwd must")
        || text.contains("wxapkg file")
        || text.contains("plain, non-empty")
    {
        (code, CheckInputs)
    } else if text.contains("plugin disabled")
        || text.contains("integrity check")
        || text.contains("dependencies missing")
    {
        ("plugin_unavailable", CheckPlugin)
    } else {
        (code, InspectFailure)
    }
}

impl Processes {
    /// Plan against the configured broker and the actual backend. A failed local
    /// version probe may select an already installed managed SDK once. Never
    /// substitute an explicit executable, change backend or retry a user command.
    pub(super) async fn plan_runtime(
        &self,
        strategy: &mut Strategy,
        name: &str,
        plugin: bool,
        cwd: &Path,
        env: &BTreeMap<String, String>,
    ) -> std::result::Result<ResolvedProgram, ToolOutput> {
        let mut resolved = self
            .resolve(name.to_owned(), plugin, false)
            .await
            .map_err(|e| failure("resolution_failed", e))?;
        resolved.environment.extend(env.clone());
        if resolved.version.is_none() {
            return Ok(resolved);
        }
        let ctx = strategy
            .remaining()
            .map_err(|e| failure("preflight_failed", e))?;
        let version = match self
            .probe(&resolved, cwd, &ctx)
            .await
            .map_err(|e| failure("preflight_failed", e))?
        {
            Probe::Ready(version) => version,
            Probe::Unavailable(first) => {
                if resolved.source != "local" || Path::new(name).is_absolute() || ctx.is_cancelled()
                {
                    return Err(failure("preflight_failed", first));
                }
                strategy
                    .repair("probe_managed_runtime", Phase::Plan)
                    .map_err(|e| failure("preflight_failed", e))?;
                let mut alternate =
                    self.resolve(name.to_owned(), plugin, true)
                        .await
                        .map_err(|e| {
                            failure(
                                "preflight_failed",
                                format!("{first}. Managed runtime unavailable: {e}"),
                            )
                        })?;
                if alternate.source != "managed"
                    || alternate.program.executable == resolved.program.executable
                {
                    return Err(failure("preflight_failed", first));
                }
                alternate.environment.extend(env.clone());
                let ctx = strategy
                    .remaining()
                    .map_err(|e| failure("preflight_failed", e))?;
                let version = match self.probe(&alternate, cwd, &ctx).await.map_err(|e| {
                    failure(
                        "preflight_failed",
                        format!("{first}. Managed probe failed: {e}"),
                    )
                })? {
                    Probe::Ready(version) => version,
                    Probe::Unavailable(e) => {
                        return Err(failure(
                            "preflight_failed",
                            format!("{first}. Managed probe failed: {e}"),
                        ))
                    }
                };
                resolved = alternate;
                version
            }
        };
        resolved.version = Some(version);
        Ok(resolved)
    }
}
