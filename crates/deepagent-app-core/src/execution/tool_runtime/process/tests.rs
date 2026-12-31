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
    assert!(
        !registry
            .invoke(name, args.clone(), &PermissionSet::developer(), true)
            .await
            .unwrap()
            .ok
    );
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
