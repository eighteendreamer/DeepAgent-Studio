#![allow(dead_code)]
//! A single owned sandbox invocation. Configuration, cancellation, captures and
//! cleanup all refer to this resource, never the shared UI/status box.
use super::*;
use fs2::FileExt;
use std::time::Duration;

struct Invocation {
    service: SandboxieService,
    tools: SandboxieTools,
    captures: tempfile::TempDir,
    _lease: std::fs::File,
    cleaned: bool,
}

impl Invocation {
    fn prepare(parent: &SandboxieService, cwd: &str, mode: SandboxMode) -> Result<Self> {
        let tools = parent
            .locate_tools()
            .ok_or_else(|| SandboxieExecutor::containment_error("Sandboxie-Plus not installed"))?;
        if tools
            .install_dir
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .count()
            + 2
            > 128
        {
            return Err(CoreError::invalid(
                "Sandboxie launcher bootstrap directory exceeds 128 UTF-16 units",
            ));
        }
        let root = std::env::temp_dir().join("deepagent-sandboxie-sessions-v1");
        std::fs::create_dir_all(&root)
            .map_err(|error| CoreError::other(format!("sandbox session root: {error}")))?;
        recover(&tools, &root)?;
        let captures = tempfile::Builder::new()
            .prefix("DAStudio_")
            .tempdir_in(&root)
            .map_err(|error| CoreError::other(format!("sandbox capture directory: {error}")))?;
        let lease = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(captures.path().join("owner.lock"))
            .map_err(|error| CoreError::other(format!("sandbox resource lease: {error}")))?;
        lease
            .lock_exclusive()
            .map_err(|error| CoreError::other(format!("sandbox lease lock: {error}")))?;
        std::fs::write(
            captures.path().join("owner-v1"),
            b"deepagent-sandboxie-invocation-v1",
        )
        .map_err(|error| CoreError::other(format!("sandbox ownership record: {error}")))?;
        let value = Self {
            service: SandboxieService {
                box_name: captures
                    .path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                bundled_installer: None,
            },
            tools,
            captures,
            _lease: lease,
            cleaned: false,
        };
        std::fs::create_dir(value.captures.path().join("work"))
            .map_err(|error| CoreError::other(format!("sandbox work directory: {error}")))?;
        for (key, content) in [
            ("Enabled", "y"),
            ("ConfigLevel", "10"),
            ("AutoRecover", "n"),
        ] {
            value.set(key, content)?;
        }
        // ReadFilePath keeps reads available and denies direct writes. ClosedFilePath
        // would deny reads too; it cannot implement a read-only workspace.
        value.set(
            if mode == SandboxMode::ReadOnly {
                "ReadFilePath"
            } else {
                "OpenFilePath"
            },
            cwd,
        )?;
        // The workload receives only its work directory, not the host's lease
        // and recovery ownership records alongside it.
        value.set(
            "OpenFilePath",
            &display_path(&value.captures.path().join("work")),
        )?;
        for record in ["owner.lock", "owner-v1"] {
            value.set(
                "ClosedFilePath",
                &display_path(&value.captures.path().join(record)),
            )?;
        }
        if query(&value.tools, &value.service.box_name, "Enabled")? != "y" {
            return Err(CoreError::other(
                "sandbox configuration did not become effective; refusing launch",
            ));
        }
        tracing::info!(box_name=%value.service.box_name, "sandbox invocation prepared");
        Ok(value)
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        // Append is safe only here: the section is fresh and owned by this invocation.
        self.service
            .run_sbie_ini(&self.tools, ["append", &self.service.box_name, key, value])
    }

    fn cleanup(&mut self) -> Result<()> {
        if self.cleaned {
            return Ok(());
        }
        cleanup_box(&self.service, &self.tools)?;
        self.cleaned = true;
        Ok(())
    }
}

fn cleanup_box(service: &SandboxieService, tools: &SandboxieTools) -> Result<()> {
    // The section may already be gone (recovery after successful deletion).
    if !query(tools, &service.box_name, "Enabled")?.is_empty() {
        service.terminate_box_processes()?;
        let mut delete = Command::new(&tools.start_exe);
        delete.args([
            format!("/box:{}", service.box_name),
            "/silent".into(),
            "delete_sandbox_silent".into(),
        ]);
        configure_hidden_process(&mut delete);
        let output = delete
            .output()
            .map_err(|error| CoreError::other(format!("sandbox cleanup: {error}")))?;
        if !output.status.success() {
            return Err(CoreError::other(format!(
                "sandbox cleanup exited with {:?}",
                output.status.code()
            )));
        }
        // SbieIni update.c: set <section> * removes the section.
        service.run_sbie_ini(tools, ["set", &service.box_name, "*"])?;
    }
    if !query(tools, &service.box_name, "Enabled")?.is_empty() {
        return Err(CoreError::other(
            "sandbox configuration section remained after cleanup",
        ));
    }
    Ok(())
}

fn query(tools: &SandboxieTools, box_name: &str, key: &str) -> Result<String> {
    let mut command = Command::new(&tools.sbie_ini_exe);
    command.args(["query", box_name, key]);
    configure_hidden_process(&mut command);
    let result = command
        .output()
        .map_err(|error| CoreError::other(format!("sandbox config query: {error}")))?;
    if !result.status.success() {
        return Err(CoreError::other("sandbox configuration query failed"));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn recover(tools: &SandboxieTools, root: &Path) -> Result<()> {
    let root = root
        .canonicalize()
        .map_err(|error| CoreError::other(format!("sandbox recovery root: {error}")))?;
    for entry in std::fs::read_dir(&root)
        .map_err(|error| CoreError::other(format!("sandbox recovery scan: {error}")))?
    {
        let entry =
            entry.map_err(|error| CoreError::other(format!("sandbox recovery entry: {error}")))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("DAStudio_")
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            continue;
        }
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|error| CoreError::other(error.to_string()))?
            .is_symlink()
        {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if canonical.parent() != Some(root.as_path()) {
            continue;
        }
        if std::fs::read(path.join("owner-v1")).ok().as_deref()
            != Some(b"deepagent-sandboxie-invocation-v1")
        {
            continue;
        }
        let Ok(lease) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path.join("owner.lock"))
        else {
            continue;
        };
        if lease.try_lock_exclusive().is_err() {
            continue;
        }
        let service = SandboxieService {
            box_name: name.clone(),
            bundled_installer: None,
        };
        cleanup_box(&service, tools)?;
        // This is an abandoned, unlocked, marked directory directly below our root.
        std::fs::remove_dir_all(&path)
            .map_err(|error| CoreError::other(format!("sandbox recovery cleanup: {error}")))?;
        tracing::info!(box_name=%name, "recovered abandoned sandbox invocation");
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires installed Sandboxie; creates only invocation-owned boxes"]
    async fn native_invocation_preserves_output_exit_and_cleans_configuration() {
        let root = tempfile::Builder::new()
            .prefix("sandbox cwd 空格 ")
            .tempdir()
            .unwrap();
        let service = Arc::new(SandboxieService::new(None));
        for shell in [CommandShell::Powershell, CommandShell::Cmd] {
            let command = if shell == CommandShell::Cmd {
                "echo sandbox-out & echo sandbox-error 1>&2 & exit /b 7"
            } else {
                "Write-Output 'sandbox-out'; Write-Error 'sandbox-error' -ErrorAction Continue; exit 7"
            };
            let output = execute(
                service.clone(),
                SandboxieControlledRequest {
                    command,
                    cwd: root.path().to_str().unwrap(),
                    shell,
                    cancel: Arc::new(AtomicBool::new(false)),
                    timeout: Duration::from_secs(30),
                    environment: &[],
                },
                SandboxMode::WorkspaceWrite,
            )
            .await
            .unwrap();
            assert_eq!(output.exit_code, Some(7), "{output:?}");
            assert!(output.stdout.contains("sandbox-out"), "{output:?}");
            assert!(output.stderr.contains("sandbox-error"), "{output:?}");
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        }
    }

    #[tokio::test]
    #[ignore = "requires installed Sandboxie; creates only invocation-owned boxes"]
    async fn native_cancel_does_not_terminate_other_invocations() {
        let root = tempfile::tempdir().unwrap();
        let service = Arc::new(SandboxieService::new(None));
        let cancelled = Arc::new(AtomicBool::new(false));
        let first = execute(
            service.clone(),
            SandboxieControlledRequest {
                command: "Start-Sleep -Seconds 20",
                cwd: root.path().to_str().unwrap(),
                shell: CommandShell::Powershell,
                cancel: cancelled.clone(),
                timeout: Duration::from_secs(30),
                environment: &[],
            },
            SandboxMode::WorkspaceWrite,
        );
        let second = execute(
            service,
            SandboxieControlledRequest {
                command: "Start-Sleep -Seconds 3; Write-Output 'other-survived'",
                cwd: root.path().to_str().unwrap(),
                shell: CommandShell::Powershell,
                cancel: Arc::new(AtomicBool::new(false)),
                timeout: Duration::from_secs(30),
                environment: &[],
            },
            SandboxMode::WorkspaceWrite,
        );
        let cancel = async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            cancelled.store(true, Ordering::Release);
        };
        let (first, second, _) = tokio::join!(first, second, cancel);
        assert!(first.unwrap_err().to_string().contains("cancelled"));
        assert!(second.unwrap().stdout.contains("other-survived"));
    }

    #[test]
    #[ignore = "requires installed Sandboxie; creates only invocation-owned boxes"]
    fn native_recovery_skips_active_leases_and_cleans_abandoned_box() {
        let root = tempfile::tempdir().unwrap();
        let service = SandboxieService::new(None);
        let mut invocation = Invocation::prepare(
            &service,
            root.path().to_str().unwrap(),
            SandboxMode::ReadOnly,
        )
        .unwrap();
        let name = invocation.service.box_name.clone();
        let directory = invocation.captures.path().to_path_buf();
        let cache = directory.parent().unwrap().to_path_buf();
        let tools = invocation.tools.clone();
        recover(&tools, &cache).unwrap();
        assert!(directory.exists(), "active lease must survive recovery");
        assert_eq!(
            query(&tools, &name, "ReadFilePath").unwrap(),
            root.path().to_str().unwrap()
        );
        invocation.cleaned = true;
        invocation.captures.disable_cleanup(true);
        drop(invocation);
        recover(&tools, &cache).unwrap();
        assert!(!directory.exists());
        assert!(query(&tools, &name, "Enabled").unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "requires installed Sandboxie; creates only invocation-owned boxes"]
    async fn native_readonly_and_writable_workspaces_keep_separate_rules() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("source.txt"), "original").unwrap();
        let service = Arc::new(SandboxieService::new(None));
        for mode in [SandboxMode::ReadOnly, SandboxMode::WorkspaceWrite] {
            let output = execute(service.clone(), SandboxieControlledRequest {
                command: "$ErrorActionPreference='Stop'; Get-Content ./source.txt; try { [IO.File]::WriteAllText((Join-Path (Get-Location) 'written.txt'), 'written'); Write-Output 'write-ok' } catch { Write-Output 'write-denied' }",
                cwd: root.path().to_str().unwrap(), shell: CommandShell::Powershell,
                cancel: Arc::new(AtomicBool::new(false)), timeout: Duration::from_secs(30), environment: &[],
            }, mode).await.unwrap();
            assert!(output.stdout.contains("original"), "{output:?}");
            assert_eq!(
                root.path().join("written.txt").exists(),
                mode == SandboxMode::WorkspaceWrite,
                "{output:?}"
            );
            assert!(
                output.stdout.contains(if mode == SandboxMode::ReadOnly {
                    "write-denied"
                } else {
                    "write-ok"
                }),
                "{output:?}"
            );
        }
    }
}

impl Drop for Invocation {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            tracing::error!(box_name=%self.service.box_name, %error, "sandbox invocation cleanup failed");
            // Keep the ownership record for the next recovery scan.
            self.captures.disable_cleanup(true);
        }
    }
}

pub(super) async fn execute(
    parent: Arc<SandboxieService>,
    request: SandboxieControlledRequest<'_>,
    mode: SandboxMode,
) -> Result<CommandOutcome> {
    let deadline = tokio::time::Instant::now() + request.timeout;
    if request.cancel.load(Ordering::Acquire) {
        return Err(CoreError::other("command cancelled before start"));
    }
    let cwd = request.cwd.to_owned();
    let preparation = tokio::task::spawn_blocking(move || Invocation::prepare(&parent, &cwd, mode));
    tokio::pin!(preparation);
    let prepared = tokio::select! {
        result = &mut preparation => result,
        _ = wait_for_cancel(request.cancel.clone()) => return Err(CoreError::other("command cancelled during sandbox preparation")),
        _ = tokio::time::sleep_until(deadline) => return Err(CoreError::other("command timed out during sandbox preparation")),
    };
    let mut invocation = prepared
        .map_err(|error| CoreError::other(format!("sandbox preparation task: {error}")))??;
    if request.cancel.load(Ordering::Acquire) {
        return Err(CoreError::other(
            "command cancelled during sandbox preparation",
        ));
    }
    let work = invocation.captures.path().join("work");
    let capture_root = display_path(&work);
    let wrapped = wrap_command_with_capture(
        request.command,
        request.shell,
        &display_path(&work.join("stdout")),
        &display_path(&work.join("stderr")),
    );
    let launch = prepare_sandboxed_shell(request.shell, &wrapped, &work)?;
    let mut command = Command::new(&invocation.tools.start_exe);
    command.args([
        format!("/box:{}", invocation.service.box_name),
        "/wait".into(),
        "/silent".into(),
        "/hide_window".into(),
    ]);
    launch.append_to(&mut command);
    command
        .current_dir(&invocation.tools.install_dir)
        .envs(request.environment.iter().map(|(key, value)| (key, value)))
        .env(BOXED_CWD_ENV, request.cwd.replace('\\', "/"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    configure_hidden_process(&mut command);
    let child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| CoreError::other(format!("sandbox launcher spawn: {error}")))?;
    let output = child.wait_with_output();
    tokio::pin!(output);
    let completed = tokio::select! {
        result = &mut output => Some(result),
        _ = wait_for_cancel(request.cancel.clone()) => None,
        _ = tokio::time::sleep_until(deadline) => None,
    };
    let result = match completed {
        Some(result) => {
            let result = result
                .map_err(|error| CoreError::other(format!("sandbox launcher wait: {error}")))?;
            let stdout =
                collect_capture_file(&capture_root, "stdout", &invocation.service.box_name);
            let stderr =
                collect_capture_file(&capture_root, "stderr", &invocation.service.box_name);
            if stdout.is_none() && stderr.is_none() {
                return Err(CoreError::other(format!("sandbox workload did not create captures (launcher exit {:?}); shell startup failed", result.status.code())));
            }
            Ok(CommandOutcome {
                exit_code: result.status.code(),
                stdout: stdout.unwrap_or_default(),
                stderr: stderr.unwrap_or_default(),
            })
        }
        None => {
            let service = invocation.service.clone();
            tokio::task::spawn_blocking(move || service.terminate_box_processes())
                .await
                .map_err(|error| {
                    CoreError::other(format!("sandbox termination task: {error}"))
                })??;
            let _ = tokio::time::timeout(Duration::from_secs(3), &mut output).await;
            Err(CoreError::other(
                if request.cancel.load(Ordering::Acquire) {
                    "command cancelled; invocation sandbox terminated"
                } else {
                    "command timed out; invocation sandbox terminated"
                },
            ))
        }
    };
    drop(launch);
    // Cleanup owns only this box. Do not return its resource to the caller or leak
    // it into a detached blocking command task on timeout/cancellation.
    let cleanup = tokio::task::spawn_blocking(move || invocation.cleanup())
        .await
        .map_err(|error| CoreError::other(format!("sandbox cleanup task: {error}")))?;
    match (result, cleanup) {
        (Ok(mut output), Err(error)) => {
            output.stderr.push_str(&format!("\nWorkload finished; sandbox cleanup failed and was retained for recovery: {error}"));
            Ok(output)
        }
        (result, _) => result,
    }
}

async fn wait_for_cancel(cancel: Arc<AtomicBool>) {
    while !cancel.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
