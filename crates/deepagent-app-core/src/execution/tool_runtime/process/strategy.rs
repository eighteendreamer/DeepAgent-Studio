//! One strategy per approved invocation. Only a probe or a read-only
//! verification can be repeated. The user command is always dispatched once.
use super::*;
use deepagent_tools::execution::{ExecutionPlan, Phase};
use std::time::{Duration, Instant};

pub(super) struct Strategy {
    plan: ExecutionPlan,
    context: ToolExecutionContext,
    started: Instant,
}

impl Strategy {
    pub(super) fn new(intent: &'static str, context: ToolExecutionContext) -> Self {
        Self {
            plan: ExecutionPlan::new(intent),
            context,
            started: Instant::now(),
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
        self.plan.execute()?;
        Ok(ctx)
    }

    pub(super) fn verify(&mut self) {
        self.plan.verify();
    }

    fn repair(&mut self, action: &'static str, resume: Phase) -> Result<()> {
        self.remaining()?;
        self.plan.repair(action, resume)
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

    pub(super) fn finish(self, outcome: Result<ToolOutput>, code: &str) -> ToolOutput {
        let mut out = outcome.unwrap_or_else(|error| failure(code, error));
        let receipt = self.plan.finish(&out, self.context.is_cancelled());
        out.value["execution"] = json!(receipt);
        out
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
