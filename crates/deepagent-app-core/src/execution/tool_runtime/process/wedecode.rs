use super::*;
use crate::plugin::contributions::PluginContribution;
use std::io::{Read, Write};

const ID: &str = "wedecode@builtin";
const PAYLOAD_SHA256: &str = "4e49f7be969400c132114c2983c3e583776ba522a3f81f10706e49a055014173";

pub(super) fn declared(snapshot: &PluginRuntimeProjection) -> bool {
    snapshot.contributions.iter().any(|entry| {
        entry.plugin_id == ID
            && entry.origin == "builtin"
            && matches!(&entry.declaration,PluginContribution::HostTool{id,binding}
            if id=="wedecode_unpack" && binding=="wedecode.unpack")
    })
}

pub(super) struct Unpack(pub(super) Processes, pub(super) Arc<crate::PluginService>);

fn io(error: std::io::Error) -> CoreError {
    CoreError::other(error.to_string())
}

fn count_files(dir: &Path) -> Result<usize> {
    let mut dirs = vec![dir.to_owned()];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        let meta = std::fs::symlink_metadata(&dir).map_err(io)?;
        if !meta.is_dir() || crate::plugin_storage::is_link(&meta) {
            return Err(CoreError::invalid("invalid output directory"));
        }
        for item in std::fs::read_dir(&dir).map_err(io)? {
            let path = item.map_err(io)?.path();
            let meta = std::fs::symlink_metadata(&path).map_err(io)?;
            if crate::plugin_storage::is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
                return Err(CoreError::invalid("unexpected output entry"));
            }
            if meta.is_dir() {
                dirs.push(path)
            } else {
                count += 1;
            }
        }
    }
    Ok(count)
}

struct Task {
    _guard: tempfile::TempDir,
    runtime: PathBuf,
    work: PathBuf,
    input: PathBuf,
    expected: usize,
}

fn prepare(
    mut file: std::fs::File,
    parent: &Path,
    plugin: &Path,
    context: &ToolExecutionContext,
) -> Result<Task> {
    let mut header = [0u8; 18];
    file.read_exact(&mut header).map_err(io)?;
    let expected = u32::from_be_bytes(header[14..18].try_into().unwrap()) as usize;
    if header[0] != 0xbe || header[13] != 0xed || expected == 0 {
        return Err(CoreError::invalid("expected a plain, non-empty wxapkg"));
    }
    let guard = tempfile::Builder::new()
        .prefix(".wedecode-")
        .tempdir_in(parent)
        .map_err(io)?;
    let stage = physical(guard.path())?;
    let input = stage.join("input.wxapkg");
    let mut copy = std::fs::File::create_new(&input).map_err(io)?;
    copy.write_all(&header).map_err(io)?;
    std::io::copy(&mut file, &mut copy).map_err(io)?;
    drop(copy);
    // Do not map all of PLUGIN_DATA (often in denied AppData) or a user
    // package tree. Only the pinned, dependency-complete distribution is used.
    if crate::runtime_service::sha256_file(&plugin.join("runtime.zip"))? != PAYLOAD_SHA256 {
        return Err(CoreError::invalid(
            "wedecode runtime.zip integrity check failed",
        ));
    }
    crate::runtime_payload::prepare_runtime_payload_with_cancel(
        plugin,
        &stage,
        &deepagent_runtime::CancellationTree::from_legacy_flag(context.cancel_flag()),
    )?;
    let runtime = stage.join("runtime");
    if !runtime.join("dist/decompilation-cli.js").is_file()
        || !runtime.join("node_modules").is_dir()
    {
        return Err(CoreError::invalid(
            "wedecode entrypoint or dependencies missing",
        ));
    }
    Ok(Task {
        _guard: guard,
        work: stage.join("workspace"),
        runtime,
        input,
        expected,
    })
}

impl Unpack {
    // An approved import is a single file copy. No additional directory or
    // AppData permissions are ever passed to the child.
    fn external_import(
        &self,
        args: &Value,
    ) -> Result<Option<deepagent_tools::ToolApprovalConstraint>> {
        let input = args["input_path"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("missing input_path"))?;
        let path = Path::new(input);
        if self.0.root.access() != FsAccess::Workspace
            || !path.is_absolute()
            || path.starts_with(self.0.root.path())
        {
            return Ok(None);
        }
        if input.contains(['\n', '\r', '\0'])
            || deepagent_builtins::is_sensitive_path(input)
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("wxapkg"))
        {
            return Err(CoreError::invalid("invalid external .wxapkg input"));
        }
        #[cfg(windows)]
        if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
            || input[2..].contains(':')
        {
            return Err(CoreError::invalid(
                "only a local drive file can be imported",
            ));
        }
        Ok(Some(deepagent_tools::ToolApprovalConstraint {
            binding: format!("wedecode-import:{}:{args}", self.0.root.path().display()),
            prompt: Some(format!(
                "允许 Wedecode 只读导入工作区外的文件「{input}」并在项目内解包？仅本次有效。"
            )),
            revoked: Default::default(),
        }))
    }

    async fn execute(&self, args: Value, strategy: &mut Strategy) -> Result<ToolOutput> {
        let ctx = strategy.remaining()?;
        if !self.1.is_plugin_enabled(ID)? {
            return Err(CoreError::invalid("plugin disabled"));
        }
        let input = args["input_path"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("input_path required"))?;
        let output = args["output_dir"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("output_dir required"))?;
        let root = &self.0.root;
        let external = self.external_import(&args)?;
        let reader = if let Some(grant) = &external {
            if ctx.approval_binding() != Some(grant.binding.as_str()) {
                return Err(CoreError::invalid(
                    "external import requires explicit approval",
                ));
            }
            root.clone().with_access(FsAccess::ReadAnywhere)
        } else {
            root.clone()
        };
        let source = reader.resolve_read(input)?;
        if !source.is_file()
            || !source
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("wxapkg"))
        {
            return Err(CoreError::invalid("expected an accessible .wxapkg file"));
        }
        let dest = root.resolve(output)?;
        if root.access() == FsAccess::ReadOnly {
            return Ok(failure("access_denied", "read-only workspace"));
        }
        if dest.try_exists().map_err(io)? {
            return Ok(failure(
                "output_exists",
                "use a new output directory in the workspace",
            ));
        }
        let parent = dest
            .parent()
            .ok_or_else(|| CoreError::invalid("missing output parent"))?
            .to_owned();
        let mut node = match self
            .0
            .plan_runtime(strategy, "node", true, root.path(), &BTreeMap::new())
            .await
        {
            Ok(node) => node,
            Err(output) => return Ok(output),
        };
        let version = node
            .version
            .take()
            .ok_or_else(|| CoreError::invalid("unverified Node runtime"))?;
        let major = version
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or_else(|| CoreError::invalid("unrecognized Node version"))?;
        let minor = version
            .split('.')
            .nth(1)
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or_default();
        if (major, minor) < (20, 19) {
            return Err(CoreError::invalid("Node >=20.19 required"));
        }
        let plugin = self.1.roots().builtin.join("wedecode");
        let control = ctx.clone();
        let task = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&parent).map_err(io)?;
            let file = if external.is_some() {
                reader.open_read_exact(&source)
            } else {
                reader.open_read(&source)
            }
            .map_err(io)?;
            prepare(file, &parent, &plugin, &control)
        })
        .await
        .map_err(|e| CoreError::other(e.to_string()))??;
        if !self.1.is_plugin_enabled(ID)? {
            return Err(CoreError::invalid("plugin disabled"));
        }
        let restored = task.work.join("restored");
        for key in ["TEMP", "TMP", "TMPDIR"] {
            node.environment
                .insert(key.into(), task.work.display().to_string());
        }
        node.environment
            .insert("NODE_OPTIONS".into(), String::new());
        node.environment.insert("NODE_PATH".into(), String::new());
        node.program.args = vec![
            if major >= 23 {
                "--permission"
            } else {
                "--experimental-permission"
            }
            .into(),
            format!("--allow-fs-read={}", task.runtime.display()),
            format!("--allow-fs-read={}", task.input.display()),
            format!("--allow-fs-read={}", task.work.display()),
            format!("--allow-fs-write={}", task.work.display()),
            task.runtime
                .join("dist/decompilation-cli.js")
                .display()
                .to_string(),
            task.input.display().to_string(),
            restored.display().to_string(),
            String::new(),
            "--unpack-only".into(),
        ];
        let captured = self
            .0
            .launch(&node, &task.work, strategy.execute()?)
            .await?;
        strategy.verify();
        if captured.cancelled || ctx.is_cancelled() {
            return Ok(failure("cancelled", "cancelled"));
        }
        if captured.timed_out || captured.outcome.exit_code == Some(124) {
            return Ok(failure("timeout", "wedecode timed out"));
        }
        if captured.outcome.exit_code != Some(0) {
            return Ok(failure(
                "unpack_failed",
                captured
                    .outcome
                    .stderr
                    .chars()
                    .take(1000)
                    .collect::<String>(),
            ));
        }
        let mut count = if restored.try_exists().map_err(io)? {
            count_files(&restored)?
        } else {
            0
        };
        if count < task.expected {
            strategy.recheck().await?;
            count = if restored.try_exists().map_err(io)? {
                count_files(&restored)?
            } else {
                0
            };
        }
        if count != task.expected {
            return Ok(failure(
                "output_mismatch",
                format!("expected {} files, found {count}", task.expected),
            ));
        }
        strategy.remaining()?;
        if !self.1.is_plugin_enabled(ID)? {
            return Err(CoreError::invalid("plugin disabled"));
        }
        if root.resolve(output)? != dest || dest.try_exists().map_err(io)? {
            return Ok(failure("output_exists", "output no longer available"));
        }
        std::fs::rename(restored, &dest).map_err(io)?;
        Ok(ToolOutput::success(
            json!({"output_dir":dest,"files":count,"node":node.program.executable,"version":version,"mode":"unpack_only"}),
        ))
    }
}

#[async_trait]
impl Tool for Unpack {
    fn approval_constraint(
        &self,
        args: &Value,
    ) -> Result<Option<deepagent_tools::ToolApprovalConstraint>> {
        self.external_import(args)
    }
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "wedecode_unpack".into(),
            description: "Use built-in Wedecode to unpack an authorized unencrypted WeChat mini-program .wxapkg into a new project directory. Preserves the input and verifies the file count. A local absolute input outside the workspace requires separate one-file approval in workspace mode. 微信小程序解包，优先使用此工具。".into(),
            parameters: json!({"type":"object","additionalProperties":false,"required":["input_path","output_dir"],
                "properties":{"input_path":{"type":"string"},"output_dir":{"type":"string"},"mode":{"type":"string","enum":["unpack_only"]}}}),
            risk: RiskLevel::High,
            required_permissions: permissions(),
        }
    }
    fn provenance(&self) -> ToolProvenance {
        ToolProvenance::PluginTool {
            plugin: PluginToolOwner {
                plugin_id: ID.into(),
                origin: "builtin".into(),
            },
        }
    }
    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }
    async fn invoke_with_context(
        &self,
        args: Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let mut strategy = Strategy::new("wedecode_unpack", ctx);
        let result = self.execute(args, &mut strategy).await;
        Ok(strategy.finish(result, "wedecode_failed"))
    }
}
