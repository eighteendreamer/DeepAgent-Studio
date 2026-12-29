use super::*;

#[tokio::test]
async fn all_application_authorization_is_explicit_persisted_and_revocable() {
    let f = Fixture::new(None);
    let gate = CountingGate::allow();
    assert!(f
        .service
        .authorize_all_applications(true, &gate)
        .await
        .is_err());
    assert_eq!(gate.calls.load(Ordering::SeqCst), 0);
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    let approved = f
        .service
        .authorize_all_applications(false, &gate)
        .await
        .unwrap();
    let grant = approved.grant.unwrap();
    assert!(grant.all_applications);
    assert!(
        grant.control,
        "native desktop authorization always grants input control"
    );
    assert!(grant.executable.is_empty());
    assert_eq!(grant.expires_at, None);
    assert_eq!(f.settings.computer_grant().unwrap(), Some(grant.clone()));
    let restarted = ComputerControlService::new(
        f.settings.clone(),
        f.plugins.clone(),
        f.runtime.clone(),
        f.mcp.clone(),
        f.root.path().join("control"),
    );
    assert_eq!(restarted.refresh().await.unwrap().grant, Some(grant));
    assert!(f
        .service
        .tool_for_run("s", "ask", ApprovalPolicy::AlwaysAsk, true, false)
        .is_none());
    f.service.revoke_desktop().await.unwrap();
    assert!(f.settings.computer_grant().unwrap().is_none());
    assert!(restarted.refresh().await.unwrap().grant.is_none());
    let denied = CountingGate {
        calls: AtomicUsize::new(0),
        approved: false,
    };
    assert!(f
        .service
        .authorize_all_applications(true, &denied)
        .await
        .is_err());
    assert!(f.settings.computer_grant().unwrap().is_none());
}

#[tokio::test]
async fn existing_application_grants_never_silently_become_global() {
    let f = Fixture::new(None);
    let grant = f.permit(false).await.unwrap().grant.unwrap();
    let mut legacy = serde_json::to_value(&grant).unwrap();
    let expires_at = 1_800_000_000_000_i64;
    legacy["expires_at"] = json!(expires_at);
    legacy.as_object_mut().unwrap().remove("all_applications");
    legacy.as_object_mut().unwrap().remove("foreground");
    let restored: deepagent_app_core::computer_control::ComputerGrant =
        serde_json::from_value(legacy.clone()).unwrap();
    assert!(!restored.all_applications);
    assert!(!restored.foreground);
    assert_eq!(restored.executable, grant.executable);
    assert!(
        restored.control,
        "native desktop grants default to input control"
    );
    assert_eq!(restored.expires_at, Some(expires_at));
    legacy.as_object_mut().unwrap().remove("expires_at");
    assert!(
        serde_json::from_value::<deepagent_app_core::computer_control::ComputerGrant>(legacy)
            .is_err()
    );
}

#[tokio::test]
async fn only_active_legacy_desktop_grants_migrate_to_permanent() {
    let f = Fixture::new(None);
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    let grant = f
        .service
        .authorize_all_applications(true, &CountingGate::allow())
        .await
        .unwrap()
        .grant
        .unwrap();
    let mut legacy = grant.clone();
    let now = deepagent_core::clock::Clock::now(&deepagent_core::clock::SystemClock).as_millis();
    let persist = |grant: &deepagent_app_core::computer_control::ComputerGrant| {
        DocumentStore::new(&f.db)
            .put(
                "settings",
                "computer_control_v1",
                &serde_json::to_string(&Some(grant)).unwrap(),
                None,
                deepagent_core::clock::Clock::now(&deepagent_core::clock::SystemClock),
            )
            .unwrap();
    };
    legacy.expires_at = Some(now + 60_000);
    persist(&legacy);
    assert_eq!(
        f.settings.computer_grant().unwrap().unwrap().expires_at,
        None
    );

    legacy.expires_at = Some(now - 1);
    persist(&legacy);
    assert_eq!(
        f.settings.computer_grant().unwrap().unwrap().expires_at,
        legacy.expires_at,
        "expired desktop permissions must never be restored"
    );
}

#[tokio::test]
async fn foreground_requires_independent_approval_and_can_be_downgraded() {
    let f = Fixture::new(None);
    let grant = f.permit(true).await.unwrap().grant.unwrap();
    assert!(!grant.foreground);
    let deny = CountingGate {
        calls: AtomicUsize::new(0),
        approved: false,
    };
    assert!(f
        .service
        .authorize_foreground_all_applications(&deny)
        .await
        .is_err());
    assert_eq!(deny.calls.load(Ordering::SeqCst), 1);
    assert_eq!(f.settings.computer_grant().unwrap(), Some(grant));
    let approved = f
        .service
        .authorize_foreground_all_applications(&CountingGate::allow())
        .await
        .unwrap()
        .grant
        .unwrap();
    assert!(approved.foreground && approved.all_applications && approved.control);
    assert_eq!(f.settings.computer_grant().unwrap(), Some(approved));
    let legacy = f
        .service
        .authorize_all_applications(true, &CountingGate::allow())
        .await
        .unwrap()
        .grant
        .unwrap();
    assert!(!legacy.foreground);
}
