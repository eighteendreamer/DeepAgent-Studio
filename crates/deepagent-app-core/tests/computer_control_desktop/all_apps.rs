//! All-app grants exercise only owned fixture windows, never user applications.
use super::*;

#[tokio::test]
#[ignore = "all-app native acceptance: verified ZIP and two owned synthetic editors only"]
async fn one_grant_controls_two_different_executables_and_releases_each_driver() {
    let first = NativeFixture::launch();
    // The legacy application grant rejects browser/terminal product identities.
    // A global grant must not inherit that name-based application restriction.
    let second = NativeFixture::launch_source(
        "legacy",
        &include_str!("../support/computer_desktop_fixture.cs").replace(
            "Native acceptance fixture",
            "Browser terminal control host fixture",
        ),
        &[],
    );
    assert_ne!(first.executable, second.executable);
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
    f.service
        .authorize_all_applications(true, &CountingGate::allow())
        .await
        .unwrap();
    let tool = f
        .service
        .tool_for_run("all-apps", "run", ApprovalPolicy::AutoReview, true, false)
        .unwrap();
    let checked = std::panic::AssertUnwindSafe(async {
        let windows = call(&*tool, json!({"action":"windows"})).await;
        for native in [&first, &second] {
            assert!(windows.value["windows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["pid"] == native.child.id()));
        }
        assert!(
            processes::owned(&f.root.path().join("runtimes")).is_empty(),
            "window listing must not start a Driver"
        );
        let mut previous = Vec::<processes::Process>::new();
        for (index, native) in [&first, &second, &first].iter().enumerate() {
            let pid = native.child.id();
            let window = native.state().await["windows"][0]["hwnd"].as_u64().unwrap();
            let observed = observe(&*tool, pid, window).await;
            assert!(
                previous.iter().all(|process| !process.running()),
                "switching executables retires the previous Driver"
            );
            previous = processes::owned(&f.root.path().join("runtimes"));
            let instance = std::fs::read_dir(f.root.path().join("control"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            let manifest: Value =
                serde_json::from_slice(&std::fs::read(instance.join("manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(manifest["resources"]["apps"].as_array().unwrap().len(), 1);
            assert_eq!(
                manifest["resources"]["apps"][0]["executable"],
                native
                    .executable
                    .canonicalize()
                    .unwrap()
                    .display()
                    .to_string()
            );
            assert_eq!(manifest["resources"]["desktop"]["display"], false);
            assert!(previous
                .iter()
                .any(|process| process.name == "cua-driver.exe"));
            let text = format!("全应用授权_{index}🙂");
            call(
                &*tool,
                json!({"action":"type","pid":pid,"window_id":window,
                "element_token":token(&observed,"Synthetic editor"),"text":text}),
            )
            .await;
            native
                .until(|state| {
                    state["windows"][0]["text"]
                        .as_str()
                        .is_some_and(|value| value.contains(&text))
                })
                .await;
            assert_eq!(native.state().await["windows"][1]["text"], "seed-1");
            assert_eq!(
                std::fs::read_dir(f.root.path().join("control"))
                    .unwrap()
                    .count(),
                1
            );
        }
        f.service.revoke_desktop().await.unwrap();
        assert!(previous.iter().all(|process| !process.running()));
        assert_eq!(
            std::fs::read_dir(f.root.path().join("control"))
                .unwrap()
                .count(),
            0
        );
        assert!(tool.validate_input(json!({"action":"windows"})).is_err());
        assert!(f.mcp.ready_registry().all_tools().is_empty());
        println!("All-app native acceptance: two distinct executables, three target selections, exact-window Unicode writes, single live Driver, revocation and cleanup passed");
    });
    use futures::FutureExt;
    let checked = checked.catch_unwind().await;
    f.service.stop_all().await.unwrap();
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}
