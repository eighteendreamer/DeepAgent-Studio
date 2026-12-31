//! Typed process tools are scoped to one local main run and its selected executor.
use super::*;
use crate::runtime_service::process::{physical, ResolvedProgram};
use deepagent_builtins::{CommandExecutor, FsAccess, WorkspaceRoot};
use deepagent_tools::Permission;
use serde_json::{json, Value};

#[cfg(test)]
mod tests;
mod wedecode;

#[derive(Clone)]
struct Processes {
    root: WorkspaceRoot,
    broker: Arc<crate::RuntimeBroker>,
    executor: Arc<dyn CommandExecutor>,
}

pub(crate) fn tools(
    root: WorkspaceRoot,
    broker: Arc<crate::RuntimeBroker>,
    executor: Arc<dyn CommandExecutor>,
    plugins: Option<&Arc<crate::PluginService>>,
    projection: Option<&PluginRuntimeProjection>,
) -> Vec<Arc<dyn Tool>> {
    if executor.is_remote() || root.access() == FsAccess::ReadOnly {
        return vec![];
    }
    let processes = Processes {
        root,
        broker,
        executor,
    };
    let mut tools: Vec<Arc<dyn Tool>> = vec![Arc::new(processes.clone())];
    if let (Some(plugins), Some(snapshot)) = (plugins, projection) {
        if wedecode::declared(snapshot) {
            tools.push(Arc::new(wedecode::Unpack(processes, plugins.clone())));
        }
    }
    tools
}

fn failure(code: &str, error: impl std::fmt::Display) -> ToolOutput {
    let mut out = ToolOutput::failure(deepagent_core::redaction::scrub_secret_literals(
        &error.to_string(),
    ));
    out.value["code"] = code.into();
    out
}

fn permissions() -> PermissionSet {
    PermissionSet::from_iter_perms([
        Permission::ReadOnly,
        Permission::ShellSafe,
        Permission::WorkspaceWrite,
    ])
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    environment: BTreeMap<String, String>,
    #[serde(default)]
    input_paths: Vec<String>,
    #[serde(default)]
    output_paths: Vec<String>,
}

fn parse(args: Value) -> Result<Input> {
    let input: Input =
        serde_json::from_value(args).map_err(|e| CoreError::invalid(e.to_string()))?;
    if input.program.is_empty()
        || input.program.contains(['\0', '\n', '\r'])
        || input.args.iter().any(|a| a.contains('\0'))
        || input.environment.iter().any(|(k, v)| {
            !matches!(
                k.as_str(),
                "LANG" | "LC_ALL" | "TZ" | "NO_COLOR" | "CI" | "NODE_ENV"
            ) || v.contains('\0')
        })
    {
        return Err(CoreError::invalid(
            "invalid program, argument or unsupported environment key",
        ));
    }
    Ok(input)
}

impl Processes {
    async fn resolve(&self, name: String, plugin: bool) -> Result<ResolvedProgram> {
        let broker = self.broker.clone();
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || broker.resolve_program(&name, &root, plugin))
            .await
            .map_err(|e| CoreError::other(e.to_string()))?
    }

    async fn launch(
        &self,
        resolved: &ResolvedProgram,
        cwd: &Path,
        context: ToolExecutionContext,
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        if context.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        let env = resolved.environment.clone().into_iter().collect::<Vec<_>>();
        let _git = deepagent_workspace::GitContextMutation::all_workspaces();
        self.executor
            .run_program(&resolved.program, &cwd.to_string_lossy(), context, &env)
            .await
    }

    async fn probe(
        &self,
        resolved: &ResolvedProgram,
        cwd: &Path,
        context: &ToolExecutionContext,
    ) -> Result<String> {
        let mut probe = resolved.clone();
        probe.program.args.push("--version".into());
        let timeout = context.timeout().min(std::time::Duration::from_secs(20));
        let result = self
            .launch(&probe, cwd, context.clone().with_timeout(timeout))
            .await?;
        let out = result.outcome;
        if result.cancelled || context.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        if result.timed_out || out.exit_code == Some(124) {
            return Err(CoreError::other("runtime probe timed out"));
        }
        if out.exit_code != Some(0) {
            return Err(CoreError::other(format!(
                "runtime is not executable on selected backend: {}",
                out.stderr.chars().take(500).collect::<String>()
            )));
        }
        Self::parse_version(&out.stdout, &out.stderr)
    }

    fn parse_version(stdout: &str, stderr: &str) -> Result<String> {
        let text = format!("{stdout} {stderr}");
        let version = text
            .split_whitespace()
            .find(|part| part.chars().any(|c| c.is_ascii_digit()))
            .ok_or_else(|| CoreError::other("invalid runtime probe response"))?;
        Ok(version.trim_matches('"').to_owned())
    }

    async fn execute(&self, input: Input, context: ToolExecutionContext) -> Result<ToolOutput> {
        let cwd = self.root.resolve(input.cwd.as_deref().unwrap_or("."))?;
        if !cwd.is_dir() {
            return Err(CoreError::invalid(
                "cwd must be an existing workspace directory",
            ));
        }
        for path in &input.input_paths {
            let source = self.root.resolve_read(path)?;
            if !source
                .try_exists()
                .map_err(|e| CoreError::invalid(e.to_string()))?
            {
                return Ok(failure("input_missing", path));
            }
        }
        let targets = input
            .output_paths
            .iter()
            .map(|p| self.root.resolve_write(p))
            .collect::<Result<Vec<_>>>()?;
        if context.is_cancelled() {
            return Ok(failure("cancelled", "cancelled"));
        }
        let mut resolved = match self.resolve(input.program, false).await {
            Ok(program) => program,
            Err(error) => return Ok(failure("resolution_failed", error)),
        };
        resolved.environment.extend(input.environment);
        let version_query = input.args == ["--version"];
        let mut version = if resolved.version.is_some() && !version_query {
            match self.probe(&resolved, &cwd, &context).await {
                Ok(version) => Some(version),
                Err(error) => return Ok(failure("preflight_failed", error)),
            }
        } else {
            None
        };
        resolved.program.args.extend(input.args);
        let captured = self.launch(&resolved, &cwd, context.clone()).await?;
        let out = captured.outcome;
        if version_query && out.exit_code == Some(0) {
            version = Self::parse_version(&out.stdout, &out.stderr).ok();
        }
        let missing = targets.iter().filter(|p| !p.exists()).collect::<Vec<_>>();
        let mut result = ToolOutput::success(json!({
            "executable":resolved.program.executable,"source":resolved.source,"version":version,
            "cwd":cwd,"exit_code":out.exit_code,"stdout":out.stdout,"stderr":out.stderr,
            "missing_outputs":missing,"cancelled":captured.cancelled,"timed_out":captured.timed_out
        }));
        result.staged_output = captured.staged_output;
        let error = if captured.cancelled || context.is_cancelled() {
            Some("cancelled")
        } else if captured.timed_out {
            Some("timeout")
        } else if out.exit_code != Some(0) {
            Some("process_failed")
        } else if !missing.is_empty() {
            Some("output_missing")
        } else {
            None
        };
        if let Some(code) = error {
            result.ok = false;
            result.value["code"] = code.into();
        }
        Ok(result)
    }
}

#[async_trait]
impl Tool for Processes {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "run_process".into(),
            description: "Run a local executable with literal argv, no shell. Prefer this for node, npm, python and java, especially if PATH lookup fails. Resolves the SDK and probes it on the selected backend. Paths are workspace-relative or authorized absolute paths. input_paths and output_paths are existence checks relative to workspace, not grants. No shell operators.".into(),
            parameters: json!({"type":"object","additionalProperties":false,"required":["program","args"],"properties":{
                "program":{"type":"string","description":"node, npm, python, java or an authorized absolute native executable"},
                "args":{"type":"array","items":{"type":"string"}},
                "cwd":{"type":"string"},
                "environment":{"type":"object","additionalProperties":false,"properties":{
                    "LANG":{"type":"string"},"LC_ALL":{"type":"string"},"TZ":{"type":"string"},"NO_COLOR":{"type":"string"},"CI":{"type":"string"},"NODE_ENV":{"type":"string"}}},
                "input_paths":{"type":"array","items":{"type":"string"}},
                "output_paths":{"type":"array","items":{"type":"string"}}
            }}),
            risk: RiskLevel::High,
            required_permissions: permissions(),
        }
    }
    fn validate_input(&self, args: Value) -> Result<Value> {
        parse(args.clone())?;
        Ok(args)
    }
    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }
    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        match self.execute(parse(args)?, context).await {
            Ok(out) => Ok(out),
            Err(error) => Ok(failure("launch_or_path_failed", error)),
        }
    }
}
