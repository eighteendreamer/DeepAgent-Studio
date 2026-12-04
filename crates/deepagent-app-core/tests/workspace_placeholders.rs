use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use deepagent_app_core::{
    AudioRecorder, PluginHealthStatus, PluginRoots, PluginService, RecordingService,
};
use deepagent_core::error::{CoreError, Result};

#[test]
fn utilities_uses_the_real_bundled_plugin_and_persists_its_launcher_gate() {
    let dir = tempfile::tempdir().unwrap();
    let roots = PluginRoots {
        session: vec![],
        builtin: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src-tauri/resources/plugins"),
        workspace: None,
        personal: dir.path().join("personal"),
    };
    let state = dir.path().join("state");
    let service = PluginService::new(roots.clone(), &state);
    let plugin = service.read("utilities@builtin").unwrap().unwrap();
    assert_eq!(plugin.health_status, PluginHealthStatus::Ready);
    service.set_enabled("utilities@builtin", false).unwrap();
    assert!(!service
        .list_apps()
        .unwrap()
        .iter()
        .any(|app| app.plugin_id == "utilities@builtin"));
    service.set_enabled("utilities@builtin", true).unwrap();
    let restarted = PluginService::new(roots.clone(), &state);
    assert!(restarted
        .list_apps()
        .unwrap()
        .iter()
        .any(|app| app.plugin_id == "utilities@builtin" && app.component == "builtin:utilities"));
    restarted.set_enabled("utilities@builtin", false).unwrap();
    let restarted = PluginService::new(roots, &state);
    assert!(!restarted
        .list_apps()
        .unwrap()
        .iter()
        .any(|app| app.plugin_id == "utilities@builtin"));
}

struct PermissionRecorder {
    denied: AtomicBool,
    attempts: AtomicUsize,
}
impl AudioRecorder for PermissionRecorder {
    fn list_input_devices(&self) -> Result<Vec<String>> {
        Ok(vec![])
    }
    fn start(&self, _: &str, _: &Path) -> Result<()> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        if self.denied.load(Ordering::SeqCst) {
            Err(CoreError::other(
                "build input stream: access denied (0x80070005)",
            ))
        } else {
            Ok(())
        }
    }
    fn pause(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn resume(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn stop(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

#[test]
fn microphone_denial_is_not_cached_and_granted_access_can_retry_without_restart() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(PermissionRecorder {
        denied: AtomicBool::new(true),
        attempts: AtomicUsize::new(0),
    });
    let service = RecordingService::new(dir.path(), recorder.clone());
    for _ in 0..2 {
        assert!(service
            .start_recording("permission-recovery")
            .unwrap_err()
            .to_string()
            .contains("0x80070005"));
    }
    recorder.denied.store(false, Ordering::SeqCst);
    let started = service.start_recording("permission-recovery").unwrap();
    assert_eq!(started.status, "recording");
    assert_eq!(recorder.attempts.load(Ordering::SeqCst), 3);
    service.stop_recording(&started.id).unwrap();
}
