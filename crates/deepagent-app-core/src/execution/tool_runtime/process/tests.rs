use super::*;
use crate::runtime_service::{RuntimeService, UnavailableDownloader};
use deepagent_builtins::{CommandOutcome, SystemExecutor};

fn broker(path: &Path) -> Arc<crate::RuntimeBroker> {
    Arc::new(crate::RuntimeBroker::new(Arc::new(RuntimeService::new(
        &[path.join("runtimes")],
        Arc::new(UnavailableDownloader),
    ))))
}

struct NoNative;
#[async_trait]
impl CommandExecutor for NoNative {
    async fn run(&self, _: &str, _: &str) -> Result<CommandOutcome> {
        panic!("must not fall back to shell")
    }
}

#[tokio::test]
async fn restrictions_and_unsupported_backends_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let root = WorkspaceRoot::new(dir.path());
    let broker = broker(dir.path());
    assert!(tools(
        root.clone().with_access(FsAccess::ReadOnly),
        broker.clone(),
        Arc::new(SystemExecutor),
        None,
        None
    )
    .is_empty());
    let mut registry = ToolRegistry::new();
    for tool in tools(root, broker, Arc::new(NoNative), None, None) {
        registry.register(tool).unwrap();
    }
    assert!(registry.get("wedecode_unpack").is_none());
    let name = "run_process";
    let mut input = json!({"program":"node","args":["--version"]});
    assert!(registry
        .invoke(name, input.clone(), &PermissionSet::developer(), false)
        .await
        .is_err());
    input["environment"] = json!({"PATH":"."});
    assert!(registry.validate_invocation(name, input).is_err());
    let exe = std::env::current_exe().unwrap();
    let path = dir.path().join("test.exe");
    std::fs::write(&path, b"fixture").unwrap();
    for (args, expected) in [
        (json!({"program":path,"args":[]}), "unsupported_policy"),
        (json!({"program":exe,"args":[]}), "workspace"),
        (
            json!({"program":path,"args":[],"output_paths":["../outside"]}),
            "traversal",
        ),
        (
            json!({"program":path,"args":[],"input_paths":["no-such-file"]}),
            "no-such-file",
        ),
    ] {
        let out = registry
            .invoke(name, args, &PermissionSet::developer(), true)
            .await
            .unwrap();
        assert!(
            !out.ok && out.value.to_string().contains(expected),
            "{out:?}"
        );
    }
}

fn plugins(dir: &Path) -> Arc<crate::PluginService> {
    Arc::new(crate::PluginService::new(
        crate::PluginRoots {
            session: vec![],
            builtin: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/desktop/src-tauri/resources/plugins"),
            workspace: None,
            personal: dir.join("personal"),
        },
        dir.join("state"),
    ))
}

fn registry(
    root: &Path,
    executor: Arc<dyn CommandExecutor>,
    plugins: &Arc<crate::PluginService>,
) -> ToolRegistry {
    plugins.set_enabled("wedecode@builtin", true).unwrap();
    let snapshot = plugins.configured_projection().unwrap();
    let mut registry = ToolRegistry::new();
    for tool in tools(
        WorkspaceRoot::new(root),
        broker(root),
        executor,
        Some(plugins),
        Some(&snapshot),
    ) {
        registry.register(tool).unwrap();
    }
    gate_plugin_tools(&mut registry, Some(plugins)).unwrap();
    registry
}

#[test]
fn model_manifest_advertises_only_enabled_plugin_tools() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = plugins(dir.path());
    for enabled in [true, false] {
        plugins.set_enabled("wedecode@builtin", enabled).unwrap();
        let projection = plugins.configured_projection().unwrap();
        let mut registry = ToolRegistry::new();
        for tool in tools(
            WorkspaceRoot::new(dir.path()),
            broker(dir.path()),
            Arc::new(NoNative),
            Some(&plugins),
            Some(&projection),
        ) {
            registry.register(tool).unwrap();
        }
        gate_plugin_tools(&mut registry, Some(&plugins)).unwrap();
        let manifest = prepare_tool_manifest(
            &mut registry,
            deepagent_builtins::ToolSearchMode::Enabled,
            Arc::default(),
            0,
            &PermissionSet::developer(),
        )
        .unwrap();
        let visible = |name: &str| {
            manifest
                .tools
                .iter()
                .any(|schema| schema.function.name == name)
        };
        assert!(visible("run_process"));
        assert_eq!(visible("wedecode_unpack"), enabled);
    }
}

#[tokio::test]
async fn plugin_checks_identity_enablement_and_output_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = plugins(dir.path());
    let registry = registry(dir.path(), Arc::new(NoNative), &plugins);
    let name = "wedecode_unpack";
    let args = json!({"input_path":"test.wxapkg","output_dir":"already"});
    let mut snapshot = plugins.configured_projection().unwrap();
    for entry in &mut snapshot.contributions {
        entry.origin = "personal".into();
    }
    assert!(!wedecode::declared(&snapshot));
    std::fs::write(dir.path().join("test.wxapkg"), b"fixture").unwrap();
    std::fs::create_dir(dir.path().join("already")).unwrap();
    let conflict = registry
        .invoke(name, args.clone(), &PermissionSet::developer(), true)
        .await
        .unwrap();
    assert!(!conflict.ok);
    assert!(conflict.value["execution"].get("next_action").is_none());
    let outside = tempfile::tempdir().unwrap();
    let outside_args =
        json!({"input_path":outside.path().join("external.wxapkg"),"output_dir":"out"});
    let tool = &registry.get(name).unwrap().tool;
    let constraint = tool.approval_constraint(&outside_args).unwrap().unwrap();
    assert!(constraint.prompt.is_some());
    let denied = registry
        .invoke(name, outside_args, &PermissionSet::developer(), true)
        .await
        .unwrap();
    assert!(!denied.ok && denied.value.to_string().contains("explicit approval"));
    assert!(denied.value["execution"].get("next_action").is_none());
    assert_eq!(
        denied.value["execution"]["phases"],
        json!(["plan", "recover"])
    );
    plugins.set_enabled("wedecode@builtin", false).unwrap();
    assert!(registry
        .invoke(name, args, &PermissionSet::developer(), true)
        .await
        .is_err());
}

#[cfg(windows)]
fn plain_fixture() -> Vec<u8> {
    let files = [
        (
            "app-config.json",
            r#"{"pages":["pages/index/index"],"window":{"navigationBarTitleText":"DAS test"}}"#,
        ),
        ("app-service.js", "App({onLaunch:function(){}});"),
        (
            "pages/index/index.wxml",
            r#"<view class="title">DAS Wedecode test</view>"#,
        ),
        ("pages/index/index.wxss", ".title{color:red}"),
        ("pages/index/index.js", "Page({data:{}});"),
        (
            "pages/index/index.json",
            r#"{"navigationBarTitleText":"Test"}"#,
        ),
    ];
    let mut bytes = vec![0xbe, 0, 0, 0, 0];
    let index_size = 4 + files.iter().map(|(name, _)| 12 + name.len()).sum::<usize>();
    let body_size = files
        .iter()
        .map(|(_, content)| content.len())
        .sum::<usize>();
    let number = |n: usize| (n as u32).to_be_bytes();
    bytes.extend(number(index_size));
    bytes.extend(number(body_size));
    bytes.push(0xed);
    bytes.extend(number(files.len()));
    let mut offset = 14 + index_size;
    for (name, content) in files {
        bytes.extend(number(name.len()));
        bytes.extend(name.as_bytes());
        bytes.extend(number(offset));
        bytes.extend(number(content.len()));
        offset += content.len();
    }
    for (_, content) in files {
        bytes.extend(content.as_bytes());
    }
    bytes
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires packaged MXC helper, local Node >=20.19"]
async fn live_mxc_process_and_wedecode() {
    use crate::sandbox_backend::{
        PlatformSandboxBackend, SandboxBackendCommandExecutor, SandboxBackendKind,
    };
    let repo = physical(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let root = tempfile::Builder::new()
        .prefix("P0 中文 ")
        .tempdir_in(repo.join("target"))
        .unwrap();
    let backend = PlatformSandboxBackend::new(
        SandboxBackendKind::WindowsMxc,
        Some(repo.join("apps/desktop/src-tauri/resources/sandbox/deepagent-command-runner.exe")),
    );
    let executor = SandboxBackendCommandExecutor::new(
        Arc::new(backend),
        root.path(),
        crate::settings::SandboxMode::WorkspaceWrite,
    );
    let state = tempfile::tempdir().unwrap();
    let plugins = plugins(state.path());
    let registry = registry(root.path(), Arc::new(executor), &plugins);
    let probe = registry
        .invoke(
            "run_process",
            json!({"intent":"check_runtime","program":"node","args":[]}),
            &PermissionSet::developer(),
            true,
        )
        .await
        .unwrap();
    assert!(probe.ok && probe.value["available"] == true, "{probe:?}");
    assert_eq!(
        probe.value["execution"]["phases"],
        json!(["plan", "execute", "verify"])
    );
    let literal = "x\"; $env:PATH & '中文' \\";
    let args = json!({"program":"node","args":["-e","process.stdout.write(JSON.stringify(process.argv.slice(1)))",literal,""]});
    let result = registry
        .invoke("run_process", args, &PermissionSet::developer(), true)
        .await
        .unwrap();
    assert!(result.ok, "{result:?}");
    assert_eq!(
        serde_json::from_str::<Value>(result.value["stdout"].as_str().unwrap()).unwrap(),
        json!([literal, ""])
    );
    if std::env::var_os("DAS_TEST_EXTRA_SDKS").is_some() {
        for (program, argv) in [
            (
                "python",
                json!(["-c", "import json; print(json.dumps(123))"]),
            ),
            ("npm", json!(["--version"])),
            ("java", json!(["--version"])),
        ] {
            let result = registry
                .invoke(
                    "run_process",
                    json!({"program":program,"args":argv}),
                    &PermissionSet::developer(),
                    true,
                )
                .await
                .unwrap();
            assert!(
                result.ok && result.value["version"].is_string(),
                "{program}: {result:?}"
            );
            if program == "python" {
                assert_eq!(result.value["stdout"].as_str().unwrap().trim(), "123");
            }
        }
    }
    let fixture = plain_fixture();
    assert_eq!(fixture.len(), 422);
    let input = state.path().join("source.wxapkg");
    std::fs::write(&input, &fixture).unwrap();
    let args = json!({"input_path":input,"output_dir":"out"});
    let constraint = registry
        .get("wedecode_unpack")
        .unwrap()
        .tool
        .approval_constraint(&args)
        .unwrap()
        .unwrap();
    let result = registry
        .invoke_with_context(
            "wedecode_unpack",
            args,
            &PermissionSet::developer(),
            true,
            ToolExecutionContext::default().with_approval_binding(Some(constraint.binding)),
        )
        .await
        .unwrap();
    assert!(result.ok, "{result:?}");
    assert_eq!(std::fs::read(input).unwrap(), fixture);
    assert_eq!(result.value["files"], 6);
    assert_eq!(
        result.value["execution"]["phases"],
        json!(["plan", "execute", "verify"])
    );
    let mut offset = 18;
    for _ in 0..6 {
        let number = |i: usize| u32::from_be_bytes(fixture[i..i + 4].try_into().unwrap()) as usize;
        let len = number(offset);
        let name = std::str::from_utf8(&fixture[offset + 4..offset + 4 + len]).unwrap();
        offset += 4 + len;
        let start = number(offset);
        let size = number(offset + 4);
        offset += 8;
        let path = WorkspaceRoot::new(root.path().join("out"))
            .resolve(name)
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), fixture[start..start + size]);
    }
}

// The executor can publish a late output, but it must see exactly one action.
#[derive(Default)]
struct RecordingExecutor {
    calls: std::sync::Mutex<Vec<PathBuf>>,
    reject_first: Option<&'static str>,
}

#[async_trait]
impl CommandExecutor for RecordingExecutor {
    async fn run(&self, _: &str, _: &str) -> Result<CommandOutcome> {
        panic!("strategy cannot fall back to shell")
    }

    async fn run_program(
        &self,
        program: &deepagent_builtins::bash_tool::NativeProgram,
        cwd: &str,
        _: ToolExecutionContext,
        _: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(program.executable.clone());
        let error = self.reject_first.filter(|_| calls.len() == 1);
        if program.args == ["late"] {
            let file = Path::new(cwd).join("result");
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                std::fs::write(file, b"done").unwrap();
            });
        }
        Ok(deepagent_builtins::bash_tool::CapturedCommand::plain(
            CommandOutcome {
                exit_code: Some(if error.is_some() { 1 } else { 0 }),
                stdout: if program.args == ["--version"] {
                    "v24.21.0".into()
                } else {
                    String::new()
                },
                stderr: error.unwrap_or_default().into(),
            },
        ))
    }
}

#[tokio::test]
async fn verification_rechecks_late_outputs_without_replaying_processes() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("fixture.exe");
    std::fs::write(&program, b"fixture").unwrap();
    let executor = Arc::new(RecordingExecutor::default());
    let tool = Processes {
        root: WorkspaceRoot::new(dir.path()),
        broker: broker(dir.path()),
        executor: executor.clone(),
    };
    let args = |mode: &str| json!({"program":program,"args":[mode],"output_paths":["result"]});
    let missing = tool.invoke(args("missing")).await.unwrap();
    assert!(!missing.ok);
    assert_eq!(missing.value["execution"]["backend"], "direct");
    assert_eq!(
        missing.value["execution"]["cwd"],
        serde_json::json!(dir.path().to_string_lossy().to_string())
    );
    assert_eq!(
        missing.value["execution"]["environment_policy"],
        "inherited"
    );
    assert!(missing.value["execution"].get("next_action").is_none());
    assert_eq!(missing.value["execution"]["failed_phase"], "verify");
    assert_eq!(
        missing.value["execution"]["repairs"],
        json!(["recheck_outputs"])
    );
    assert_eq!(executor.calls.lock().unwrap().len(), 1);
    let late = tool.invoke(args("late")).await.unwrap();
    assert!(late.ok, "{late:?}");
    assert_eq!(
        late.value["execution"]["phases"],
        json!(["plan", "execute", "verify", "recover", "verify"])
    );
    assert_eq!(executor.calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn cancelled_or_expired_tasks_never_launch_or_repair() {
    let dir = tempfile::tempdir().unwrap();
    let executor = Arc::new(RecordingExecutor::default());
    let tool = Processes {
        root: WorkspaceRoot::new(dir.path()),
        broker: broker(dir.path()),
        executor: executor.clone(),
    };
    let cancelled = ToolExecutionContext::new(Arc::new(std::sync::atomic::AtomicBool::new(true)));
    let expired = ToolExecutionContext::default().with_timeout(std::time::Duration::ZERO);
    for (ctx, cause) in [(cancelled, "cancelled"), (expired, "timeout")] {
        let out = tool
            .invoke_with_context(json!({"program":"node","args":[]}), ctx)
            .await
            .unwrap();
        assert!(!out.ok);
        assert_eq!(out.value["execution"]["cause"], cause);
        assert!(out.value["execution"].get("next_action").is_none());
        assert_eq!(out.value["execution"]["repairs"], json!([]));
    }
    assert!(executor.calls.lock().unwrap().is_empty());
    assert!(parse(json!({"intent":"check_runtime","program":"node","args":["-e","0"]})).is_err());
}

#[tokio::test]
#[ignore = "requires a local Node installation"]
async fn installed_managed_runtime_is_only_used_for_recoverable_probe_failure() {
    use crate::runtime_service::{default_registry, Platform};
    let dir = tempfile::tempdir().unwrap();
    let root = WorkspaceRoot::new(dir.path());
    let broker = broker(dir.path());
    let local = broker.resolve_program("node", &root, false, false).unwrap();
    assert_eq!(local.source, "local");
    let node = default_registry()
        .into_iter()
        .find(|entry| entry.id == "node-24")
        .unwrap();
    let artifact = &node.artifacts[&Platform::current()];
    let managed = dir
        .path()
        .join("runtimes")
        .join(&artifact.dest_subdir)
        .join(artifact.probe.as_ref().unwrap_or(&node.probe));
    std::fs::create_dir_all(managed.parent().unwrap()).unwrap();
    std::fs::copy(&local.program.executable, &managed).unwrap();
    for (error, program, recover) in [
        ("runtime unavailable", "node", true),
        ("UnauthorizedAccessException", "node", false),
        (
            "runtime unavailable",
            local.program.executable.to_str().unwrap(),
            false,
        ),
    ] {
        let executor = Arc::new(RecordingExecutor {
            reject_first: Some(error),
            ..Default::default()
        });
        let tool = Processes {
            root: root.clone(),
            broker: broker.clone(),
            executor: executor.clone(),
        };
        let out = tool
            .invoke(json!({"program":program,"args":["fixture.js"]}))
            .await
            .unwrap();
        assert_eq!(out.ok, recover, "{out:?}");
        let calls = executor.calls.lock().unwrap();
        if recover {
            assert_eq!(out.value["source"], "managed");
            assert_eq!(
                out.value["execution"]["repairs"],
                json!(["probe_managed_runtime"])
            );
            assert_eq!(
                *calls,
                vec![
                    local.program.executable.clone(),
                    physical(&managed).unwrap(),
                    physical(&managed).unwrap()
                ]
            );
        } else {
            assert_eq!(calls.len(), 1);
            assert_eq!(out.value["execution"]["repairs"], json!([]));
        }
    }
}
