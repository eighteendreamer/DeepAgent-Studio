use std::sync::Arc;

use deepagent_app_core::{
    secret_store::MemorySecretStore,
    settings::{SettingsService, TerminalShell},
};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::Database;

#[test]
fn git_preferences_remain_unmigrated_until_explicitly_saved() {
    let temp = tempfile::tempdir().unwrap();
    let open = || {
        SettingsService::new(
            Arc::new(Database::open(temp.path().join("app.db")).unwrap()),
            Arc::new(MockTransport::default()),
            Arc::new(MemorySecretStore::new()),
        )
    };
    let service = open();
    service.load().unwrap();
    service
        .set_terminal_shell(TerminalShell::CommandPrompt)
        .unwrap();
    assert!(
        service.stored_git_preferences().unwrap().is_none(),
        "loading/saving unrelated settings must not suppress legacy UI preference migration"
    );
    let mut preferences = service.git_preferences().unwrap();
    preferences.branch_prefix = "legacy".into();
    let saved = service.save_git_preferences(preferences).unwrap();
    drop(service);
    let service = open();
    assert_eq!(service.stored_git_preferences().unwrap(), Some(saved));
    assert_eq!(service.git_preferences().unwrap().branch_prefix, "legacy/");
    assert_eq!(
        service.load().unwrap().unwrap().terminal_shell,
        TerminalShell::CommandPrompt
    );
}
