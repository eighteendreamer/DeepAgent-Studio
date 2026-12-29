#![cfg(windows)]
use deepagent_app_core::{
    sandbox_backend::host_sandbox_backends, EffectivePermissionProfile, PermissionPreset,
    SandboxBackendKind, SandboxMode,
};
use deepagent_app_core::{
    settings::TerminalShell, DirectTerminalSessionBackend, ProjectService, TerminalService,
};
use deepagent_builtins::{terminal_tools, SystemExecutor, WorkspaceRoot};
use deepagent_persistence::Database;
use deepagent_terminal::{TerminalInputHolder, TerminalOpenRequest, TerminalSessionBackend};
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::json;
use std::{sync::Arc, time::Duration};

fn fixture(shell: TerminalShell) -> (tempfile::TempDir, Vec<Arc<dyn Tool>>) {
    command_fixture(shell, None)
}

fn command_fixture(
    shell: TerminalShell,
    profile: Option<EffectivePermissionProfile>,
) -> (tempfile::TempDir, Vec<Arc<dyn Tool>>) {
    let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = Arc::new(TerminalService::with_executor(
        Arc::new(ProjectService::new(db.clone())),
        dir.path().to_string_lossy(),
        Arc::new(SystemExecutor),
    ));
    let mut backend =
        DirectTerminalSessionBackend::with_sqlite_lease_store(service, shell, db).unwrap();
    if let Some(profile) = profile {
        let mxc = host_sandbox_backends(dir.path())
            .into_iter()
            .find(|backend| backend.capabilities().kind == SandboxBackendKind::WindowsMxc)
            .unwrap();
        assert!(
            mxc.capabilities().supports_interactive_pty,
            "{:?}",
            mxc.capabilities()
        );
        backend = backend
            .with_command_sandbox(mxc, dir.path(), profile)
            .unwrap();
    }
    let tools = terminal_tools(
        Arc::new(backend),
        WorkspaceRoot::new(dir.path()),
        "real-io-fixture",
    );
    (dir, tools)
}
fn find(tools: &[Arc<dyn Tool>], name: &str) -> Arc<dyn Tool> {
    tools
        .iter()
        .find(|t| t.descriptor().name == name)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn run_scoped_services_do_not_alias_durable_terminal_cursor_identity() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut ids = Vec::new();
    for run in ["run-a", "run-b"] {
        let service = Arc::new(TerminalService::with_executor(
            Arc::new(ProjectService::new(db.clone())),
            dir.path().to_string_lossy(),
            Arc::new(SystemExecutor),
        ));
        let backend = DirectTerminalSessionBackend::with_sqlite_lease_store(
            service,
            TerminalShell::CommandPrompt,
            db.clone(),
        )
        .unwrap();
        let (session, lease) = backend
            .open_command(
                TerminalOpenRequest {
                    target: Default::default(),
                    run_id: run.into(),
                    cwd: dir.path().to_string_lossy().into(),
                    cols: 80,
                    rows: 24,
                    initial_holder: TerminalInputHolder::Runtime,
                },
                "echo CURSOR_IDENTITY_FIXTURE",
            )
            .await
            .unwrap();
        ids.push(session.session_id.clone());
        backend.close(&session, &lease).await.unwrap();
    }
    assert_ne!(
        ids[0], ids[1],
        "durable cursors are keyed by session ID across independent run services"
    );
}

#[tokio::test]
async fn real_pty_accepts_input_and_releases_the_completed_handle() {
    let (_dir, tools) = fixture(TerminalShell::PowerShell);
    let output=find(&tools,"exec_command").invoke(json!({"command":"$value = Read-Host 'INPUT'; Write-Output ('GOT:' + $value)","yield_time_ms":500})).await.unwrap();
    let id = output.value["session_id"].as_str().unwrap();
    let mut result = find(&tools, "write_stdin")
        .invoke(json!({"session_id":id,"chars":"typed-value\r","yield_time_ms":500}))
        .await
        .unwrap();
    let mut text = result.value["output"].as_str().unwrap().to_owned();
    tokio::time::timeout(Duration::from_secs(15), async {
        while !result.value["eof"].as_bool().unwrap() {
            result = find(&tools, "read_process")
                .invoke(json!({"session_id":id,"yield_time_ms":500}))
                .await
                .unwrap();
            text.push_str(result.value["output"].as_str().unwrap());
        }
    })
    .await
    .unwrap();
    assert!(text.contains("GOT:typed-value"), "{text}");
    assert!(find(&tools, "read_process")
        .invoke(json!({"session_id":id}))
        .await
        .is_err());
}

#[tokio::test]
async fn stopping_a_real_pty_reaps_its_shell_process() {
    let (_dir, tools) = fixture(TerminalShell::PowerShell);
    verify_reaped(&tools, false).await;
}

#[tokio::test]
#[ignore = "requires a provisioned DEEPAGENT_WINDOWS_MXC_HELPER and ProcessContainer"]
async fn cancelling_mxc_reaps_the_contained_shell() {
    let (_dir, tools) = command_fixture(
        TerminalShell::PowerShell,
        Some(PermissionPreset::AutoReview.to_effective_profile()),
    );
    verify_reaped(&tools, true).await;
}

async fn verify_reaped(tools: &[Arc<dyn Tool>], cancel: bool) {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    let context = ToolExecutionContext::default();
    let first=find(tools,"exec_command").invoke_with_context(json!({"command":"Write-Output ('OWNED_PID=' + $PID); Start-Sleep -Seconds 30","yield_time_ms":1000}),context.clone()).await.unwrap();
    let id = first.value["session_id"].as_str().unwrap();
    let mut text = first.value["output"].as_str().unwrap().to_owned();
    let pid = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(after) = text.split("OWNED_PID=").nth(1) {
                let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
                if !digits.is_empty() {
                    break digits.parse::<u32>().unwrap();
                }
            }
            let next = find(tools, "read_process")
                .invoke(json!({"session_id":id,"yield_time_ms":500}))
                .await
                .unwrap();
            text.push_str(next.value["output"].as_str().unwrap());
        }
    })
    .await
    .unwrap();
    // SAFETY: open a synchronization-only handle to the fixture's published PID.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(!raw.is_null());
    let process = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
    if cancel {
        context.cancellation_token().cancel();
    } else {
        find(tools, "stop_process")
            .invoke(json!({"session_id":id}))
            .await
            .unwrap();
    }
    // SAFETY: the owned process handle remains valid throughout the finite wait.
    let status = tokio::task::spawn_blocking(move || unsafe {
        WaitForSingleObject(process.as_raw_handle().cast(), 5000)
    })
    .await
    .unwrap();
    assert_eq!(status, WAIT_OBJECT_0);
}

#[tokio::test]
async fn approved_command_exits_instead_of_leaving_an_unrestricted_shell() {
    for shell in [TerminalShell::CommandPrompt, TerminalShell::PowerShell] {
        let (_dir, tools) = fixture(shell);
        let find = |name: &str| find(&tools, name);
        let mut result = find("exec_command")
            .invoke(json!({"command":"echo APPROVED_COMMAND_SENTINEL","yield_time_ms":100}))
            .await
            .unwrap();
        let mut output = result.value["output"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(id) = result.value["session_id"].as_str().map(str::to_owned) {
                result = find("read_process")
                    .invoke(json!({"session_id":id,"yield_time_ms":100}))
                    .await
                    .unwrap();
                output.push_str(result.value["output"].as_str().unwrap_or_default());
            }
        })
        .await
        .expect("approved command must terminate without a shell prompt");
        assert!(output.contains("APPROVED_COMMAND_SENTINEL"), "{output}");
        assert_eq!(result.value["eof"], true);
    }
}

#[tokio::test]
#[ignore = "requires a provisioned DEEPAGENT_WINDOWS_MXC_HELPER and ProcessContainer"]
async fn mxc_keeps_interactive_input_and_enforces_the_workspace_policy() {
    for mode in [SandboxMode::WorkspaceWrite, SandboxMode::ReadOnly] {
        let mut profile = PermissionPreset::Default.to_effective_profile();
        profile.sandbox_mode = mode;
        let (dir, tools) = command_fixture(TerminalShell::PowerShell, Some(profile));
        let command = r#"if ($env:DEEPAGENT_MXC_SESSION) { throw 'unexpected launcher environment' }
$value = Read-Host 'INPUT'
try { Set-Content -LiteralPath inside.txt -Value $value -ErrorAction Stop; Write-Output 'WRITE_OK' }
catch { Write-Output 'WRITE_DENIED'; exit 17 }"#;
        let mut result = find(&tools, "exec_command")
            .invoke(json!({"command":command,"yield_time_ms":0}))
            .await
            .unwrap();
        let mut text = String::new();
        let mut sent = false;
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                text.push_str(result.value["output"].as_str().unwrap());
                let Some(id) = result.value["session_id"].as_str() else {
                    break;
                };
                result = if !sent && text.contains("INPUT") {
                    sent = true;
                    find(&tools, "write_stdin")
                        .invoke(
                            json!({"session_id":id,"chars":"fixture-value\r","yield_time_ms":500}),
                        )
                        .await
                        .unwrap()
                } else {
                    find(&tools, "read_process")
                        .invoke(json!({"session_id":id,"yield_time_ms":500}))
                        .await
                        .unwrap()
                };
            }
        })
        .await
        .unwrap_or_else(|_| panic!("PTY timeout: {text:?}"));
        assert!(sent, "{text:?}");
        let file = dir.path().join("inside.txt");
        if mode == SandboxMode::WorkspaceWrite {
            assert_eq!(result.value["exit_code"], 0, "{text:?}");
            assert!(result.ok);
            assert!(text.contains("WRITE_OK"), "{text:?}");
            assert_eq!(
                std::fs::read_to_string(file).unwrap().trim(),
                "fixture-value"
            );
        } else {
            assert_eq!(result.value["exit_code"], 17, "{text:?}");
            assert!(!result.ok);
            assert!(text.contains("WRITE_DENIED"), "{text:?}");
            assert!(!file.exists());
        }
    }
}
