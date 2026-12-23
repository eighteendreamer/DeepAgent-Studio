use super::*;
use futures::FutureExt;
use std::path::Path;
use std::sync::atomic::AtomicUsize;

struct Review {
    allow: bool,
    calls: AtomicUsize,
    started: tokio::sync::Notify,
}
#[async_trait]
impl AgentCliCallbacks for Review {
    async fn approve(&self, _: &str, tool: &str, args: serde_json::Value) -> bool {
        assert_eq!(tool, "cli_command");
        assert_eq!(args["cli_id"], "himalaya");
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.allow
    }
    fn progress(&self, _: &str, _: &str) {
        self.started.notify_one();
    }
}

fn request(program: &Path, args: serde_json::Value) -> AgentCliExecution {
    AgentCliExecution {
        cli_id: "himalaya".into(),
        program: program.into(),
        cwd: program.parent().unwrap().into(),
        prompt: args.to_string(),
        model: None,
    }
}

#[tokio::test]
async fn native_commands_preserve_argv_stdin_exit_and_obey_denial_cancellation_and_output_limits() {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let dir = tempfile::tempdir_in(scratch).unwrap();
    let source = dir.path().join("fixture.rs");
    std::fs::write(
        &source,
        r#"
use std::io::{Read,Write};
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sleep") => std::thread::sleep(std::time::Duration::from_secs(30)),
        Some("flood") => { std::io::stdout().write_all(&vec![b'x'; 700000]).unwrap(); },
        _ => {
            let mut input = String::new(); std::io::stdin().read_to_string(&mut input).unwrap();
            println!("{}|{}", args.join("|"), input); eprintln!("fixture diagnostic");
            std::process::exit(3);
        }
    }
}
"#,
    )
    .unwrap();
    let program = dir.path().join("fixture.exe");
    assert!(std::process::Command::new("rustc")
        .arg(&source)
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    let runtime = Arc::new(crate::RuntimeBroker::new(Arc::new(
        crate::RuntimeService::with_registry(
            &[dir.path().join("runtimes")],
            Arc::new(crate::UnavailableDownloader),
            vec![],
        ),
    )));
    let backend = LocalAgentCliBackend::new(runtime);
    let denied = Arc::new(Review {
        allow: false,
        calls: AtomicUsize::new(0),
        started: tokio::sync::Notify::new(),
    });
    let error = backend
        .execute(
            request(&program, serde_json::json!({"args":[]})),
            denied.clone(),
            ToolExecutionContext::default(),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("denied"));
    assert_eq!(denied.calls.load(Ordering::SeqCst), 1);
    let review = Arc::new(Review {
        allow: true,
        calls: AtomicUsize::new(0),
        started: tokio::sync::Notify::new(),
    });
    let result = backend
        .execute(
            request(
                &program,
                serde_json::json!({"args":["literal;$(whoami)","a b"],"stdin":"synthetic mail"}),
            ),
            review.clone(),
            ToolExecutionContext::default(),
        )
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&result.result).unwrap();
    assert_eq!(value["exit_code"], 3);
    assert!(value["stdout"]
        .as_str()
        .unwrap()
        .contains("literal;$(whoami)|a b|synthetic mail"));
    assert!(value["stderr"]
        .as_str()
        .unwrap()
        .contains("fixture diagnostic"));
    let console = program.with_extension("com");
    std::fs::copy(&program, &console).unwrap();
    let result = backend
        .execute(
            request(&console, serde_json::json!({"args":["console-entry"]})),
            review.clone(),
            ToolExecutionContext::default(),
        )
        .await
        .unwrap();
    assert!(result.result.contains("console-entry"));
    let result = backend
        .execute(
            request(&program, serde_json::json!({"args":["flood"]})),
            review.clone(),
            ToolExecutionContext::default(),
        )
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&result.result).unwrap();
    assert_eq!(value["stdout"].as_str().unwrap().len(), 256 * 1024);
    assert_eq!(value["stdout_truncated"], true);
    let context = ToolExecutionContext::default();
    let run = backend.execute(
        request(&program, serde_json::json!({"args":["sleep"]})),
        review.clone(),
        context.clone(),
    );
    tokio::pin!(run);
    // Poll the actual owned process before cancellation, not a cancelled-before-start fixture.
    let _ = review.started.notified().now_or_never();
    tokio::select! { result=&mut run=>panic!("unexpected early completion {result:?}"), _=review.started.notified()=>{} }
    context.cancellation_token().cancel();
    let result = tokio::time::timeout(Duration::from_secs(5), &mut run)
        .await
        .unwrap()
        .unwrap_err();
    assert!(result.to_string().contains("cancelled"));
    let result = backend
        .execute(
            request(&program, serde_json::json!({"args":["sleep"]})),
            review.clone(),
            ToolExecutionContext::default().with_timeout(Duration::from_millis(100)),
        )
        .await
        .unwrap_err();
    assert!(result.to_string().contains("timed out"));
    assert_eq!(review.calls.load(Ordering::SeqCst), 5);
    // A surviving Windows process would hold this executable open.
    std::fs::remove_file(&program).unwrap();
    std::fs::remove_file(&console).unwrap();
}
