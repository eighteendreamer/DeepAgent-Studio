use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct Callbacks {
    approvals: Mutex<Vec<(String, String)>>,
    progress: Mutex<Vec<String>>,
    allow: bool,
}
#[async_trait]
impl AgentCliCallbacks for Callbacks {
    async fn approve(&self, id: &str, tool: &str, _: Value) -> bool {
        self.approvals
            .lock()
            .unwrap()
            .push((id.into(), tool.into()));
        self.allow
    }
    fn progress(&self, stage: &str, _: &str) {
        self.progress.lock().unwrap().push(stage.into());
    }
}
fn request(id: &str) -> AgentCliExecution {
    AgentCliExecution {
        cli_id: id.into(),
        program: "D:/fixture/cli.exe".into(),
        cwd: "D:/fixture/workspace".into(),
        prompt: "A prompt with $(quotes)\n& arbitrary text".into(),
        model: None,
    }
}
fn encoded(frames: Vec<Value>) -> Vec<u8> {
    frames
        .into_iter()
        .flat_map(|frame| {
            let mut bytes = serde_json::to_vec(&frame).unwrap();
            bytes.push(b'\n');
            bytes
        })
        .collect()
}
fn decoded(bytes: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
fn codex_setup() -> Vec<Value> {
    vec![
        json!({"id":1,"result":{"userAgent":"fixture"}}),
        json!({"id":2,"result":{"thread":{"id":"thread"}}}),
    ]
}

#[tokio::test]
async fn installation_handshakes_do_not_create_sessions_or_send_prompts() {
    let callbacks = Callbacks::default();
    let input = encoded(vec![json!({"id":1,"result":{"userAgent":"fixture"}})]);
    let mut output = Vec::new();
    codex::initialize(&mut Wire::new(input.as_slice(), &mut output), &callbacks)
        .await
        .unwrap();
    let sent = decoded(&output);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["method"], "initialize");
    assert_eq!(sent[1]["method"], "initialized");
    let input = encoded(vec![
        json!({"type":"control_response","response":{"request_id":"initialize","subtype":"success"}}),
    ]);
    let mut output = Vec::new();
    claude::initialize(&mut Wire::new(input.as_slice(), &mut output), &callbacks)
        .await
        .unwrap();
    let sent = decoded(&output);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["request"]["subtype"], "initialize");
    assert!(callbacks.approvals.lock().unwrap().is_empty());
}

#[tokio::test]
async fn codex_uses_stdin_prompt_correlates_early_notifications_and_denies_unknown_requests() {
    let mut frames = codex_setup();
    frames.extend([
        json!({"id":"approval","method":"item/commandExecution/requestApproval","params":{"threadId":"thread","command":"echo fixture"}}),
        json!({"id":"unknown","method":"item/permissions/requestApproval","params":{}}),
        json!({"method":"item/completed","params":{"threadId":"foreign","item":{"type":"agentMessage","text":"must ignore"}}}),
        json!({"method":"item/completed","params":{"threadId":"thread","turnId":"turn","item":{"type":"agentMessage","id":"item","text":"fixture answer"}}}),
        json!({"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn","status":"completed"}}}),
        json!({"id":3,"result":{"turn":{"id":"turn"}}}),
    ]);
    let input = encoded(frames);
    let mut output = Vec::new();
    let callbacks = Callbacks::default();
    let result = run_codex(
        &mut Wire::new(input.as_slice(), &mut output),
        &request("codex"),
        &callbacks,
    )
    .await
    .unwrap();
    assert_eq!(result.result, "fixture answer");
    let sent = decoded(&output);
    assert_eq!(
        sent[3]["params"]["input"][0]["text"],
        request("codex").prompt
    );
    assert_eq!(sent[4]["result"]["decision"], "decline");
    assert_eq!(sent[5]["error"]["code"], -32601);
    assert_eq!(callbacks.approvals.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn codex_accepts_only_individual_approval_and_requires_terminal_result() {
    let mut frames = codex_setup();
    frames.extend([
        json!({"id":3,"result":{"turn":{"id":"turn"}}}),
        json!({"id":99,"method":"item/fileChange/requestApproval","params":{"threadId":"thread","turnId":"turn"}}),
    ]);
    let input = encoded(frames);
    let mut output = Vec::new();
    let callbacks = Callbacks {
        allow: true,
        ..Default::default()
    };
    assert!(run_codex(
        &mut Wire::new(input.as_slice(), &mut output),
        &request("codex"),
        &callbacks
    )
    .await
    .is_err());
    assert_eq!(
        decoded(&output).last().unwrap()["result"]["decision"],
        "accept"
    );
}

#[tokio::test]
async fn claude_control_permissions_roundtrip_preserves_input_without_permanent_grants() {
    let input = encoded(vec![
        json!({"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{}}}),
        json!({"type":"control_request","request_id":"allow-1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"fixture.txt","content":"sample"}}}),
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write"},{"type":"text","text":"working"}]}}),
        json!({"type":"result","subtype":"success","is_error":false,"result":"done","usage":{"input_tokens":10,"output_tokens":20}}),
    ]);
    let mut output = Vec::new();
    let callbacks = Callbacks {
        allow: true,
        ..Default::default()
    };
    let result = run_claude(
        &mut Wire::new(input.as_slice(), &mut output),
        &request("claude-code"),
        &callbacks,
    )
    .await
    .unwrap();
    assert_eq!(result.result, "done");
    assert_eq!(result.tokens, 30);
    assert_eq!(result.tool_use_count, 1);
    let sent = decoded(&output);
    assert_eq!(sent[1]["message"]["content"], request("claude-code").prompt);
    assert_eq!(sent[2]["response"]["response"]["behavior"], "allow");
    assert_eq!(
        sent[2]["response"]["response"]["updatedInput"]["content"],
        "sample"
    );
    assert!(sent[2]["response"]["response"]
        .get("updatedPermissions")
        .is_none());
}

#[tokio::test]
async fn claude_errors_or_disconnects_are_not_success() {
    for terminal in [
        json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":"partial"}),
        json!({"type":"system"}),
    ] {
        let input = encoded(vec![
            json!({"type":"control_response","response":{"subtype":"success","request_id":"initialize"}}),
            terminal,
        ]);
        assert!(run_claude(
            &mut Wire::new(input.as_slice(), Vec::new()),
            &request("claude-code"),
            &Callbacks::default()
        )
        .await
        .is_err());
    }
}

#[tokio::test]
async fn frames_and_results_are_bounded_and_invalid_json_is_explicit() {
    let oversized = vec![b'x'; MAX_FRAME + 1];
    assert!(Wire::new(oversized.as_slice(), Vec::new())
        .recv()
        .await
        .unwrap_err()
        .to_string()
        .contains("1 MiB"));
    assert!(Wire::new(&b"bad json\n"[..], Vec::new())
        .recv()
        .await
        .unwrap_err()
        .to_string()
        .contains("JSONL"));
    assert!(bounded_append(&mut String::new(), &"x".repeat(MAX_RESULT + 1)).is_err());
}
