//! Host authorization/ownership regression tests. Default tests do not inspect
//! native windows. P2 native input tests use owned fixtures, or separately
//! opted-in newly created system applications without opening user documents.
#![cfg(windows)]
mod computer_control_all_apps;
mod computer_control_desktop;
use async_trait::async_trait;
use deepagent_app_core::{
    approval_bridge::{ApprovalScope, ChannelApprovalGate, PendingApprovals},
    computer_control::{resource, ComputerControlService, PLUGIN_ID},
    plugin_loader::PluginRoots,
    settings::{ApprovalPolicy, PermissionPreset},
    McpService, MemorySecretStore, PluginService, RuntimeService, SettingsService,
};
use deepagent_core::{CoreError, Result};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::{document_store::DocumentStore, Database};
use deepagent_runtime::{ApprovalDecision, ApprovalGate, ApprovalRequest};
use deepagent_tools::{Permission, ToolExecutionContext};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

struct Fixture {
    root: tempfile::TempDir,
    db: Arc<Database>,
    settings: Arc<SettingsService>,
    plugins: Arc<PluginService>,
    runtime: Arc<RuntimeService>,
    mcp: Arc<McpService>,
    service: Arc<ComputerControlService>,
    target: PathBuf,
}

struct LocalArchive(Option<PathBuf>);
#[async_trait]
impl deepagent_app_core::runtime_service::Downloader for LocalArchive {
    async fn download(
        &self,
        _: &str,
        dest: &Path,
        _: &tokio_util::sync::CancellationToken,
        progress: &deepagent_app_core::runtime_service::ProgressFn,
    ) -> Result<()> {
        let archive = self
            .0
            .as_ref()
            .ok_or_else(|| CoreError::other("test has no selected Driver archive"))?;
        std::fs::copy(archive, dest).map_err(|e| CoreError::other(e.to_string()))?;
        let len = std::fs::metadata(dest).unwrap().len();
        progress(len, Some(len));
        Ok(())
    }
}

impl Fixture {
    fn new(archive: Option<PathBuf>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let builtin = root.path().join("builtin");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src-tauri/resources/plugins/computer-control");
        for relative in [
            ".codex-plugin/plugin.json",
            "assets/icon.svg",
            "skills/computer-control/SKILL.md",
            "LICENSE-CUA",
            "THIRD_PARTY_NOTICES.md",
        ] {
            let dest = builtin.join("computer-control").join(relative);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(source.join(relative), dest).unwrap();
        }
        let db = Arc::new(Database::open(root.path().join("app.sqlite")).unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::default()),
            Arc::new(MemorySecretStore::new()),
        ));
        let plugins = Arc::new(PluginService::new(
            PluginRoots {
                session: Vec::new(),
                builtin,
                workspace: None,
                personal: root.path().join("personal"),
            },
            root.path(),
        ));
        let runtime = Arc::new(RuntimeService::with_registry(
            &[root.path().join("runtimes")],
            Arc::new(LocalArchive(archive)),
            vec![resource::entry()],
        ));
        let mcp = Arc::new(McpService::new(db.clone()));
        let service = ComputerControlService::new(
            settings.clone(),
            plugins.clone(),
            runtime.clone(),
            mcp.clone(),
            root.path().join("control"),
        );
        let target = root.path().join("fixture-editor.exe");
        std::fs::copy(
            PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32/notepad.exe"),
            &target,
        )
        .unwrap();
        Self {
            root,
            db,
            settings,
            plugins,
            runtime,
            mcp,
            service,
            target,
        }
    }
    async fn permit(
        &self,
        control: bool,
    ) -> Result<deepagent_app_core::computer_control::ComputerStatus> {
        self.settings
            .set_active_permission_preset(PermissionPreset::AutoReview)?;
        self.service.refresh().await?;
        self.service
            .authorize(
                self.target.display().to_string(),
                control,
                &CountingGate::allow(),
            )
            .await
    }
}
struct CountingGate {
    calls: AtomicUsize,
    approved: bool,
}
impl CountingGate {
    fn allow() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            approved: true,
        }
    }
}
#[async_trait]
impl ApprovalGate for CountingGate {
    async fn request(&self, request: ApprovalRequest) -> ApprovalDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(request.tool, "computer_control_authorize");
        assert!(
            request.arguments["all_applications"] == true
                || request.arguments["sha256"]
                    .as_str()
                    .is_some_and(|hash| hash.len() == 64)
        );
        ApprovalDecision::from_approved(self.approved)
    }
}

#[tokio::test]
async fn permissions_grants_and_trusted_origin_are_independent() {
    let f = Fixture::new(None);
    let gate = CountingGate::allow();
    f.service.refresh().await.unwrap();
    assert!(f.service.status().plugin_enabled);
    assert!(f.service.status().grant.is_none());
    assert!(f
        .service
        .authorize(f.target.display().to_string(), true, &gate)
        .await
        .is_err());
    assert_eq!(
        gate.calls.load(Ordering::SeqCst),
        0,
        "AlwaysAsk cannot reach resource approval"
    );
    // Desktop grants require explicit input control approval for this target.
    let grant = f.permit(true).await.unwrap().grant.unwrap();
    assert!(grant.control);
    assert!(!grant.all_applications);
    assert_eq!(
        PathBuf::from(&grant.executable),
        f.target.canonicalize().unwrap()
    );
    assert_eq!(f.settings.computer_grant().unwrap(), Some(grant));
    assert!(
        f.service
            .tool_for_run("s", "r", ApprovalPolicy::AutoReview, true, false)
            .is_none(),
        "no verified Driver cannot publish a tool"
    );
    assert_eq!(
        ApprovalScope::offered("computer_control_authorize", None),
        vec![ApprovalScope::SingleCall]
    );
    assert_eq!(
        ApprovalScope::offered("computer", None),
        vec![ApprovalScope::SingleCall]
    );
    f.service.revoke().await.unwrap();
    assert!(f.settings.computer_grant().unwrap().is_none());
    let manifest = f
        .root
        .path()
        .join("builtin/computer-control/.codex-plugin/plugin.json");
    let mut altered = std::fs::read_to_string(&manifest).unwrap();
    altered.push(' ');
    std::fs::write(manifest, altered).unwrap();
    assert!(
        f.service.refresh().await.is_err(),
        "a familiar plugin id cannot substitute for the bundled provider identity"
    );
}

#[tokio::test]
async fn pending_authorization_is_cancelled_by_stop_and_cannot_be_widened() {
    let f = Fixture::new(None);
    f.settings
        .set_active_permission_preset(PermissionPreset::FullAccess)
        .unwrap();
    f.service.refresh().await.unwrap();
    let pending = PendingApprovals::new();
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let gate = ChannelApprovalGate::new(
        pending.clone(),
        Arc::new(move |request| {
            send.send(request).unwrap();
        }),
    );
    let service = f.service.clone();
    let target = f.target.display().to_string();
    let authorization = tokio::spawn(async move { service.authorize(target, true, &gate).await });
    let request = receive.recv().await.unwrap();
    assert_eq!(request.scopes, vec!["single_call"]);
    assert!(pending
        .resolve_scoped(&request.call_id, true, Some("tool_session"))
        .is_err());
    f.service.revoke().await.unwrap();
    let _ = pending.resolve_approved(&request.call_id, true);
    assert!(authorization.await.unwrap().is_err());
    assert!(f.settings.computer_grant().unwrap().is_none());
}

#[tokio::test]
#[ignore = "requires the verified official Driver archive; no windows are opened"]
async fn scroll_limits_reject_out_of_contract_amount_before_driver_startup() {
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.permit(true).await.unwrap();
    let tool = f
        .service
        .tool_for_run(
            "p2",
            "scroll-contract",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    // Reviewed 0.69.0 platform-windows/src/tools/scroll.rs declares maximum=50.
    assert_eq!(
        tool.descriptor().parameters["properties"]["amount"]["maximum"],
        50
    );
    for amount in [0, 51, 100] {
        assert!(tool.validate_input(json!({"action":"scroll","pid":1,"window_id":1,"direction":"down","amount":amount,"x":1,"y":1})).is_err(),"reject amount {amount} before dispatch");
    }
    for amount in [1, 50] {
        assert!(tool.validate_input(json!({"action":"scroll","pid":1,"window_id":1,"direction":"down","amount":amount,"x":1,"y":1})).is_ok());
    }
    assert!(f.service.status().active_runs.is_empty());
    assert!(!f.root.path().join("control").exists());
}

#[tokio::test]
#[ignore = "requires DEEPAGENT_CUA_TEST_ARCHIVE pointing to the pinned DeepAgent Windows x64 release ZIP"]
async fn real_driver_is_private_run_bound_revocable_and_released() {
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE")
            .expect("select the pinned Driver release ZIP"),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    let status = f.permit(false).await.unwrap();
    assert!(status.driver_verified);
    assert!(f
        .service
        .tool_for_run("s", "ask", ApprovalPolicy::AlwaysAsk, true, false)
        .is_none());
    assert!(f
        .service
        .tool_for_run("s", "remote", ApprovalPolicy::FullAccess, false, false)
        .is_none());
    let before = Instant::now();
    let tool = f
        .service
        .tool_for_run("s", "run-one", ApprovalPolicy::AutoReview, true, false)
        .unwrap();
    assert!(before.elapsed() < Duration::from_millis(100));
    assert!(tool
        .descriptor()
        .required_permissions
        .contains(Permission::ComputerObserve));
    assert!(!tool
        .descriptor()
        .required_permissions
        .contains(Permission::Network));
    assert!(!tool
        .descriptor()
        .required_permissions
        .contains(Permission::ComputerControl));
    assert!(
        tool.invoke(json!({"action":"observe","pid":std::process::id(),"window_id":1}))
            .await
            .is_err(),
        "foreign PID must be rejected before native observation"
    );
    // This rejected target retires the lease. A new run gets a distinct instance.
    let tool = f
        .service
        .tool_for_run("s", "run-two", ApprovalPolicy::AutoReview, true, false)
        .unwrap();
    let result = tool.invoke(json!({"action":"windows"})).await.unwrap();
    assert!(result.ok, "{}", result.value);
    assert_eq!(
        result.value["windows"],
        json!([]),
        "the temporary editor is never launched"
    );
    assert!(f
        .service
        .status()
        .active_runs
        .contains(&"run-two".to_owned()));
    assert!(
        f.mcp.ready_registry().all_tools().is_empty(),
        "private computer tools must never leak into the global MCP ready snapshot"
    );
    let other = f
        .service
        .tool_for_run(
            "other-session",
            "other-run",
            ApprovalPolicy::AutoReview,
            true,
            false,
        )
        .unwrap();
    assert!(other.invoke(json!({"action":"windows"})).await.unwrap().ok);
    assert_eq!(f.service.status().active_runs.len(), 2);
    assert!(other.invoke(json!({"action":"end"})).await.unwrap().ok);
    assert_eq!(f.service.status().active_runs, vec!["run-two".to_owned()]);
    assert!(tool.invoke(json!({"action":"windows"})).await.unwrap().ok);
    let persisted = DocumentStore::new(&f.db)
        .get("settings", "computer_control_v1")
        .unwrap()
        .unwrap();
    assert!(
        !persisted.body.contains("window_id")
            && !persisted.body.contains("pid")
            && !persisted.body.contains("manifest")
    );
    f.plugins.set_enabled(PLUGIN_ID, false).unwrap();
    assert!(tool.invoke(json!({"action":"windows"})).await.is_err());
    f.service.stop_all().await.unwrap();
    assert!(f.service.status().active_runs.is_empty());
    assert_eq!(
        std::fs::read_dir(f.root.path().join("control"))
            .unwrap()
            .count(),
        0,
        "private instance state must be removed"
    );
    f.plugins.set_enabled(PLUGIN_ID, true).unwrap();
    f.service.refresh().await.unwrap();
    f.permit(true).await.unwrap();
    let tool = f
        .service
        .tool_for_run("s", "run-three", ApprovalPolicy::FullAccess, true, false)
        .unwrap();
    assert!(tool
        .invoke(json!({"action":"click","pid":1,"window_id":1,"delivery_mode":"foreground"}))
        .await
        .is_err());
    let context = ToolExecutionContext::default();
    context.cancellation_token().cancel();
    assert!(tool
        .invoke_with_context(json!({"action":"windows"}), context)
        .await
        .is_err());
    f.service.revoke().await.unwrap();
    assert!(f.settings.computer_grant().unwrap().is_none());
    let binary = f.runtime.installed_executable(resource::ID).unwrap();
    std::fs::write(binary, "corrupt").unwrap();
    assert!(f.service.refresh().await.is_err());
    assert!(!f.service.status().driver_verified);
}
