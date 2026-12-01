//! Opt-in managed release checks; no native windows or user applications are opened.
use super::*;

#[tokio::test]
#[ignore = "requires the reviewed DeepAgent Driver release ZIP in DEEPAGENT_CUA_TEST_ARCHIVE"]
async fn managed_release_pins_layout_companions_and_authorization_version() {
    use deepagent_core::clock::{Clock, SystemClock};

    let host = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").expect("select reviewed release archive"),
    )));
    host.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    let binary = host.runtime.installed_executable(resource::ID).unwrap();
    let root = binary.parent().unwrap();
    assert_eq!(root.file_name().unwrap(), "runtime");
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 3);
    resource::verify(&binary).unwrap();
    for name in [
        "cua-driver.exe",
        "cua-cursor-theme.exe",
        "cua-driver-uia.exe",
    ] {
        let path = root.join(name);
        let original = std::fs::read(&path).unwrap();
        std::fs::write(&path, b"modified companion").unwrap();
        assert!(
            resource::verify(&binary).is_err(),
            "every executable companion must be pinned: {name}"
        );
        std::fs::write(&path, original).unwrap();
    }
    let extra = root.join("unreviewed.dll");
    std::fs::write(&extra, b"unreviewed executable code").unwrap();
    assert!(resource::verify(&binary)
        .unwrap_err()
        .to_string()
        .contains("unexpected file"));
    std::fs::remove_file(extra).unwrap();
    resource::verify(&binary).unwrap();

    let current = host.permit(false).await.unwrap().grant.unwrap();
    assert_eq!(current.provider_version, resource::VERSION);
    assert_ne!(current.provider_version, "0.69.0");
    let cached = host
        .service
        .tool_for_run(
            "p2",
            "before-version-change",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let mut old = current;
    old.provider_version = "0.69.0".into();
    DocumentStore::new(&host.db)
        .put(
            "settings",
            "computer_control_v1",
            &serde_json::to_string(&Some(old)).unwrap(),
            None,
            SystemClock.now(),
        )
        .unwrap();
    assert!(cached.invoke(json!({"action":"windows"})).await.is_err());
    host.service.refresh().await.unwrap();
    assert!(host
        .service
        .tool_for_run("p2", "old-version", ApprovalPolicy::FullAccess, true, false)
        .is_none());
    host.service.stop_all().await.unwrap();
    println!("P2 managed release: exact runtime layout, all companion hashes, extra-code rejection and old-grant rejection passed");
}
