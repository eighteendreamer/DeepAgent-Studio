//! Boundary cases before enabling the typed route in production chat assembly.
use super::*;
use futures::FutureExt;

#[tokio::test]
#[ignore = "P3 browser boundaries: verified release and disposable loopback browser only"]
async fn redirect_cancel_and_disconnect_never_expand_browser_scope() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let foreign = fixture::Server::start(None);
    let allowed = fixture::Server::start(Some(foreign.url("/foreign")));
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    let browser = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap())
        .join("Microsoft/Edge/Application/msedge.exe");
    f.service
        .authorize_browser(
            browser.display().to_string(),
            vec![allowed.origin.clone()],
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tools = std::sync::Mutex::new(Vec::<Arc<dyn Tool>>::new());
    let checked = std::panic::AssertUnwindSafe(async {
        let tool = f
            .service
            .browser_tool_for_run("scope-test", "redirect", ApprovalPolicy::AutoReview, true)
            .unwrap();
        tools.lock().unwrap().push(tool.clone());
        let _navigated = tool
            .invoke(json!({"action":"navigate","url":allowed.url("/redirect")}))
            .await
            .unwrap();
        let result = tool.invoke(json!({"action":"observe"})).await;
        if let Ok(output) = result {
            assert!(
                !output.ok,
                "redirect out of authorized scope must refuse observation"
            );
            assert!(!serde_json::to_string(&output)
                .unwrap()
                .contains("P3_FOREIGN_"));
        }
        let cancellation = ToolExecutionContext::default();
        cancellation.cancellation_token().cancel();
        assert!(tool
            .invoke_with_context(json!({"action":"observe"}), cancellation)
            .await
            .is_err());
        assert_eq!(
            std::fs::read_dir(f.root.path().join("control"))
                .unwrap()
                .count(),
            0
        );
        let tool = f
            .service
            .browser_tool_for_run("scope-test", "disconnect", ApprovalPolicy::AutoReview, true)
            .unwrap();
        tools.lock().unwrap().push(tool.clone());
        assert!(
            tool.invoke(json!({"action":"navigate","url":allowed.url("/page")}))
                .await
                .unwrap()
                .ok
        );
        let owned = processes::owned(f.root.path());
        let drivers = owned
            .iter()
            .filter(|process| process.name == "cua-driver.exe")
            .collect::<Vec<_>>();
        assert_eq!(drivers.len(), 1);
        let browser_processes = fixture::browser_children(drivers[0].pid);
        assert_eq!(browser_processes.len(), 1);
        drivers[0].crash();
        let failed = tool.invoke(json!({"action":"observe"})).await;
        assert!(
            failed.is_err() || !failed.unwrap().ok,
            "lost Driver must never silently launch a replacement or select another browser"
        );
        f.service.stop_all().await.unwrap();
        assert!(browser_processes.iter().all(fixture::OwnedProcess::exited));
        assert!(owned.iter().all(|process| !process.running()));
        assert_eq!(
            std::fs::read_dir(f.root.path().join("control"))
                .unwrap()
                .count(),
            0
        );
    })
    .catch_unwind()
    .await;
    f.service.stop_all().await.unwrap();
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}
