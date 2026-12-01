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
        .authorize_all_applications(true, &gate)
        .await
        .unwrap();
    let grant = approved.grant.unwrap();
    assert!(grant.all_applications);
    assert!(grant.executable.is_empty());
    assert_eq!(f.settings.computer_grant().unwrap(), Some(grant.clone()));
    f.service.refresh().await.unwrap();
    assert_eq!(f.service.status().grant, Some(grant));
    assert!(f
        .service
        .tool_for_run("s", "ask", ApprovalPolicy::AlwaysAsk, true, false)
        .is_none());
    f.service.revoke_desktop().await.unwrap();
    assert!(f.settings.computer_grant().unwrap().is_none());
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
    legacy.as_object_mut().unwrap().remove("all_applications");
    let restored: deepagent_app_core::computer_control::ComputerGrant =
        serde_json::from_value(legacy).unwrap();
    assert!(!restored.all_applications);
    assert_eq!(restored.executable, grant.executable);
    assert!(!restored.control);
}
