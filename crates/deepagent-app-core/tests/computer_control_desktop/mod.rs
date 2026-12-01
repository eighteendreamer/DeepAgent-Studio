//! Opt-in P2 acceptance. Input targets are owned fixtures or explicitly selected system apps.
use super::*;
use deepagent_tools::{Tool, ToolOutput};
use serde_json::Value;
use std::process::{Child, Command};
mod all_apps;
mod processes;
mod resources;

struct NativeFixture {
    child: Child,
    root: tempfile::TempDir,
    executable: PathBuf,
    command_sequence: AtomicUsize,
    cooperative_shutdown: bool,
}

impl NativeFixture {
    fn launch() -> Self {
        Self::launch_with_dpi("legacy")
    }

    fn launch_with_dpi(dpi: &str) -> Self {
        Self::launch_source(
            dpi,
            include_str!("../support/computer_desktop_fixture.cs"),
            &[],
        )
    }

    fn launch_wpf() -> Self {
        let framework = PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Microsoft.NET/Framework64/v4.0.30319");
        let references = [
            "WPF/PresentationFramework.dll",
            "WPF/PresentationCore.dll",
            "WPF/WindowsBase.dll",
            "System.Xaml.dll",
        ]
        .map(|relative| framework.join(relative));
        Self::launch_source(
            "system",
            include_str!("../support/computer_wpf_fixture.cs"),
            &references,
        )
    }

    fn launch_elevated() -> Self {
        Self::launch_source(
            "elevated-launch",
            include_str!("../support/computer_admin_fixture.cs"),
            &[],
        )
    }

    fn launch_calculator() -> Self {
        Self::launch_system_app("calculator")
    }

    fn launch_notepad(seeded: bool) -> Self {
        Self::launch_system_app(if seeded {
            "notepad-classic-seeded"
        } else {
            "notepad-classic"
        })
    }

    fn launch_system_app(mode: &str) -> Self {
        let framework = PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Microsoft.NET/Framework64/v4.0.30319/WPF");
        let references = [
            "UIAutomationClient.dll",
            "UIAutomationTypes.dll",
            "WindowsBase.dll",
        ]
        .map(|name| framework.join(name));
        Self::launch_source(
            mode,
            include_str!("../support/computer_system_app_fixture.cs"),
            &references,
        )
    }

    fn launch_source(dpi: &str, source: &str, references: &[PathBuf]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("fixture-editor.exe");
        let compiler = PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Microsoft.NET/Framework64/v4.0.30319/csc.exe");
        std::fs::write(root.path().join("fixture.cs"), source).unwrap();
        let output = Command::new(compiler)
            .current_dir(root.path())
            .args(["/nologo", "/target:winexe", "/platform:x64"])
            .arg(format!("/out:{}", executable.display()))
            .args([
                "/reference:System.Windows.Forms.dll",
                "/reference:System.Drawing.dll",
                "/reference:System.Web.Extensions.dll",
            ])
            .args(
                references
                    .iter()
                    .map(|path| format!("/reference:{}", path.display())),
            )
            .arg("fixture.cs")
            .output()
            .expect("P2 requires the Windows .NET Framework C# compiler");
        assert!(
            output.status.success(),
            "fixture compile: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let child = Command::new(&executable)
            .arg(root.path())
            .arg(dpi)
            .spawn()
            .unwrap();
        Self {
            child,
            root,
            executable,
            command_sequence: AtomicUsize::new(0),
            cooperative_shutdown: matches!(
                dpi,
                "elevated-launch" | "calculator" | "notepad-classic" | "notepad-classic-seeded"
            ),
        }
    }

    async fn state(&self) -> Value {
        let deadline = if self.cooperative_shutdown { 60 } else { 10 };
        tokio::time::timeout(Duration::from_secs(deadline), async {
            loop {
                if self.cooperative_shutdown {
                    if let Ok(code) =
                        std::fs::read_to_string(self.root.path().join("fixture-launch-error"))
                    {
                        panic!("owned native fixture launch failed: {code}");
                    }
                }
                if let Ok(bytes) = std::fs::read(self.root.path().join("state.json")) {
                    if let Ok(state) = serde_json::from_slice::<Value>(&bytes) {
                        return state;
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("native fixture must publish a state sample")
    }

    async fn until(&self, predicate: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let state = self.state().await;
                if predicate(&state) {
                    return state;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "native effect did not reach the independent oracle: {}",
                std::fs::read_to_string(self.root.path().join("state.json")).unwrap_or_default()
            )
        })
    }

    async fn host(&self) -> Fixture {
        self.state().await;
        host_for_target(&self.executable).await
    }

    async fn close_system_app(&mut self) {
        std::fs::write(self.root.path().join("fixture-stop"), "stop").unwrap();
        tokio::time::timeout(Duration::from_secs(8), async {
            while self.child.try_wait().unwrap().is_none() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("owned system app launcher must finish cleanup");
        assert!(self.root.path().join("fixture-closed").is_file());
    }

    async fn command(&self, command: &str) {
        // Publish an immutable message: neither side rewrites a file while
        // the other has it open (Windows does not allow that sharing race).
        let sequence = self.command_sequence.fetch_add(1, Ordering::Relaxed);
        let temporary = self.root.path().join(format!("command-{sequence:08}.tmp"));
        let published = self.root.path().join(format!("command-{sequence:08}.txt"));
        std::fs::write(&temporary, command).unwrap();
        std::fs::rename(temporary, published).unwrap();
        self.until(|state| state["applied"] == command).await;
    }
}

async fn host_for_target(target: &Path) -> Fixture {
    let mut fixture = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").expect("select verified official ZIP"),
    )));
    fixture.target = target.to_path_buf();
    fixture
        .runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    fixture.permit(true).await.unwrap();
    fixture
}

impl Drop for NativeFixture {
    fn drop(&mut self) {
        if self.cooperative_shutdown {
            let _ = std::fs::write(self.root.path().join("fixture-stop"), "stop");
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        // Only the Child handle created by this fixture is terminated.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn call(tool: &dyn Tool, args: Value) -> ToolOutput {
    let output = tool
        .invoke(args.clone())
        .await
        .unwrap_or_else(|error| panic!("action {} rejected: {error}", args["action"]));
    assert!(
        output.ok,
        "action {} failed: {}",
        args["action"], output.value
    );
    if matches!(args["action"].as_str(), Some("type" | "key" | "click")) {
        let receipt = structured(&output);
        println!(
            "synthetic native action receipt: action={} effect={} route={}",
            args["action"], receipt["effect"], receipt["route"]
        );
    }
    output
}

fn structured(output: &ToolOutput) -> &Value {
    output
        .value
        .get("structuredContent")
        .expect("preserve Driver structured content")
}

async fn observe(tool: &dyn Tool, pid: u32, window: u64) -> ToolOutput {
    call(
        tool,
        json!({"action":"observe","pid":pid,"window_id":window}),
    )
    .await
}

fn token(output: &ToolOutput, label: &str) -> String {
    let state = structured(output);
    // Upstream's default is compact markdown. Its documented address is
    // <snapshot_id>:<row index>; structured elements are an optional view.
    let row = state["tree_markdown"]
        .as_str()
        .unwrap()
        .lines()
        .find(|row| row.contains(&format!("\"{label}\"")))
        .expect("synthetic label must appear in the real accessibility tree");
    let index = row
        .split_once("- [")
        .expect("actionable row")
        .1
        .split_once(']')
        .unwrap()
        .0
        .parse::<u32>()
        .unwrap();
    format!("{}:{index}", state["snapshot_id"].as_str().unwrap())
}

fn unchanged(before: &Value, after: &Value) {
    assert_eq!(
        after["foreground"], before["foreground"],
        "background operation must not steal focus"
    );
    assert_eq!(
        after["cursor"], before["cursor"],
        "background operation must not move the pointer"
    );
}

fn retired(host: &Fixture, processes: &[processes::Process]) {
    assert!(host.service.status().active_runs.is_empty());
    assert!(
        processes.iter().all(|process| !process.running()),
        "all owned Driver/helper processes must exit before cleanup returns"
    );
    assert_eq!(
        std::fs::read_dir(host.root.path().join("control"))
            .unwrap()
            .count(),
        0
    );
}

mod actions;
mod browser_probe;
mod candidate;
mod candidate_text;
mod compatibility;
mod lifecycle;
mod pixels;
mod security;
mod system_apps;
