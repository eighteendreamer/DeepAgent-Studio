#![cfg(windows)]
use deepagent_app_core::{
    settings::TerminalShell, DirectTerminalSessionBackend, ProjectService, TerminalService,
};
use deepagent_builtins::{terminal_tools, SystemExecutor, WorkspaceRoot};
use deepagent_persistence::Database;
use deepagent_terminal::{TerminalInputHolder, TerminalOpenRequest, TerminalSessionBackend};
use deepagent_tools::Tool;
use serde_json::json;
use std::{sync::Arc, time::Duration};

fn fixture(shell: TerminalShell) -> (tempfile::TempDir, Vec<Arc<dyn Tool>>) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = Arc::new(TerminalService::with_executor(
        Arc::new(ProjectService::new(db.clone())),
        dir.path().to_string_lossy(),
        Arc::new(SystemExecutor),
    ));
    let backend = Arc::new(
        DirectTerminalSessionBackend::with_sqlite_lease_store(service, shell, db).unwrap(),
    );
    let tools = terminal_tools(backend, WorkspaceRoot::new(dir.path()), "real-io-fixture");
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
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    let (_dir, tools) = fixture(TerminalShell::PowerShell);
    let first=find(&tools,"exec_command").invoke(json!({"command":"Write-Output ('OWNED_PID=' + $PID); Start-Sleep -Seconds 30","yield_time_ms":1000})).await.unwrap();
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
            let next = find(&tools, "read_process")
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
    find(&tools, "stop_process")
        .invoke(json!({"session_id":id}))
        .await
        .unwrap();
    // SAFETY: the owned process handle remains valid throughout the finite wait.
    assert_eq!(
        unsafe { WaitForSingleObject(process.as_raw_handle().cast(), 5000) },
        WAIT_OBJECT_0
    );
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
