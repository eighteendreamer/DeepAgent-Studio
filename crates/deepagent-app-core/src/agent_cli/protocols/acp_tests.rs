use super::*;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Default)]
struct Callbacks {
    allow: bool,
    approvals: Mutex<Vec<String>>,
    progress: Mutex<Vec<String>>,
}
#[async_trait]
impl AgentCliCallbacks for Callbacks {
    async fn approve(&self, id: &str, _: &str, _: Value) -> bool {
        self.approvals.lock().unwrap().push(id.into());
        self.allow
    }
    fn progress(&self, stage: &str, detail: &str) {
        self.progress
            .lock()
            .unwrap()
            .push(format!("{stage}:{detail}"));
    }
}
struct Peer {
    reader: BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    writer: tokio::io::WriteHalf<tokio::io::DuplexStream>,
}
impl Peer {
    async fn recv(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).await.unwrap();
        serde_json::from_str(&line).unwrap()
    }
    async fn send(&mut self, value: Value) {
        self.writer
            .write_all(format!("{value}\n").as_bytes())
            .await
            .unwrap();
    }
    async fn respond(&mut self, method: &str, result: Value) -> Value {
        let request = self.recv().await;
        assert_eq!(request["method"], method);
        self.send(json!({"jsonrpc":"2.0","id":request["id"],"result":result}))
            .await;
        request
    }
    async fn initialize(&mut self) -> Value {
        self.respond("initialize",json!({"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":false}},"authMethods":[{"id":"login","name":"Existing CLI login"}],"agentInfo":{"name":"fixture","version":"2.0.0"}})).await
    }
    async fn update(&mut self, session: &str, update: Value) {
        self.send(json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":update}})).await;
    }
}
fn request(id: &str) -> AgentCliExecution {
    AgentCliExecution {
        cli_id: id.into(),
        program: "D:/fixture/agent.cmd".into(),
        cwd: "D:/fixture".into(),
        prompt: "Review only $(data)\nwith arbitrary text".into(),
        model: None,
    }
}

async fn run_case<F, Fut>(
    id: &str,
    callbacks: Arc<Callbacks>,
    server: F,
) -> Result<deepagent_builtins::SubagentOutcome>
where
    F: FnOnce(Peer) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    run_request_case(request(id), callbacks, server).await
}

async fn run_request_case<F, Fut>(
    request: AgentCliExecution,
    callbacks: Arc<Callbacks>,
    server: F,
) -> Result<deepagent_builtins::SubagentOutcome>
where
    F: FnOnce(Peer) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (client, peer) = tokio::io::duplex(256 * 1024);
    let (reader, writer) = tokio::io::split(peer);
    let task = tokio::spawn(server(Peer {
        reader: BufReader::new(reader),
        writer,
    }));
    let (reader, writer) = tokio::io::split(client);
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        super::run_acp(BufReader::new(reader), writer, &request, callbacks),
    )
    .await
    .expect("ACP exchange stalled");
    task.await.unwrap();
    result
}

#[tokio::test]
async fn acp_unadvertised_host_tools_and_foreign_permissions_are_not_granted() {
    let callbacks = Arc::new(Callbacks {
        allow: true,
        ..Default::default()
    });
    run_case("mimo-code",callbacks.clone(),|mut peer|async move{
        peer.initialize().await;peer.respond("session/new",json!({"sessionId":"session"})).await;
        let prompt=peer.recv().await;
        peer.send(json!({"jsonrpc":"2.0","id":"foreign","method":"session/request_permission","params":{"sessionId":"foreign","toolCall":{"toolCallId":"tool"},"options":[{"kind":"allow_once","name":"Allow","optionId":"allow"}]}})).await;
        assert_eq!(peer.recv().await["result"]["outcome"]["outcome"],"cancelled");
        peer.send(json!({"jsonrpc":"2.0","id":"write","method":"fs/write_text_file","params":{"sessionId":"session","path":"D:/outside.txt","content":"blocked"}})).await;
        assert_eq!(peer.recv().await["error"]["code"],-32601);
        peer.send(json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).await;
    }).await.unwrap();
    assert!(callbacks.approvals.lock().unwrap().is_empty());
}

#[tokio::test]
async fn acp_model_override_uses_only_an_advertised_model_selector() {
    let mut input = request("qwen-code");
    input.model = Some("selected-model".into());
    run_request_case(input,Arc::new(Callbacks::default()),|mut peer|async move{
        peer.initialize().await;
        peer.respond("session/new",json!({"sessionId":"session","configOptions":[{"id":"model-selector","name":"Model","category":"model","type":"select","currentValue":"default-model","options":[{"value":"selected-model","name":"Selected"}]}]})).await;
        let selection=peer.respond("session/set_config_option",json!({"configOptions":[]})).await;
        assert_eq!(selection["params"]["configId"],"model-selector");assert_eq!(selection["params"]["value"],"selected-model");
        let prompt=peer.recv().await;assert_eq!(prompt["method"],"session/prompt");
        peer.send(json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).await;
    }).await.unwrap();
    let mut input = request("kimi-code");
    input.model = Some("unadvertised".into());
    let error = run_request_case(
        input,
        Arc::new(Callbacks::default()),
        |mut peer| async move {
            peer.initialize().await;
            peer.respond("session/new", json!({"sessionId":"session"}))
                .await;
        },
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("MODEL_UNAVAILABLE"));
}

#[tokio::test]
async fn acp_input_limits_and_partial_eof_do_not_stall_the_sdk() {
    for payload in [
        b"not json\n".to_vec(),
        vec![b'x'; MAX_FRAME + 1],
        b"{\"jsonrpc\":".to_vec(),
    ] {
        let result = run_case(
            "gemini",
            Arc::new(Callbacks::default()),
            move |mut peer| async move {
                let _ = peer.recv().await;
                let _ = peer.writer.write_all(&payload).await;
            },
        )
        .await;
        assert!(result.is_err());
    }
}

#[tokio::test]
async fn acp_common_flow_preserves_prompt_and_collects_only_matching_session_messages() {
    for id in [
        "gemini",
        "grok-build",
        "qwen-code",
        "kimi-code",
        "mimo-code",
    ] {
        let callbacks = Arc::new(Callbacks::default());
        let result=run_case(id,callbacks.clone(),|mut peer|async move{
            let init=peer.initialize().await;
            assert_eq!(init["params"]["protocolVersion"],1);
            assert_ne!(init["params"]["clientCapabilities"]["terminal"],true);
            assert_ne!(init["params"]["clientCapabilities"]["fs"]["writeTextFile"],true);
            let created=peer.respond("session/new",json!({"sessionId":"session"})).await;
            assert_eq!(created["params"]["mcpServers"],json!([]));
            let prompt=peer.recv().await;assert_eq!(prompt["method"],"session/prompt");
            assert_eq!(prompt["params"]["prompt"][0]["text"],request("fixture").prompt);
            peer.update("foreign",json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ignore"}})).await;
            for text in ["fixture ","answer"] {peer.update("session",json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}})).await;}
            peer.update("session",json!({"sessionUpdate":"tool_call","toolCallId":"tool","title":"Fixture tool","kind":"execute","status":"in_progress","rawInput":{"password":"fixture-secret"}})).await;
            peer.update("session",json!({"sessionUpdate":"tool_call_update","toolCallId":"tool","status":"completed"})).await;
            peer.send(json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).await;
        }).await.unwrap();
        assert_eq!(result.result, "fixture answer");
        assert_eq!(result.tool_use_count, 1);
        assert!(!callbacks
            .progress
            .lock()
            .unwrap()
            .join(" ")
            .contains("fixture-secret"));
    }
}

#[tokio::test]
async fn acp_output_budget_cannot_be_reported_as_a_successful_partial_answer() {
    let result=run_case("gemini",Arc::new(Callbacks::default()),|mut peer|async move{
        peer.initialize().await;peer.respond("session/new",json!({"sessionId":"session"})).await;
        let prompt=peer.recv().await;
        peer.update("session",json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"x".repeat(MAX_RESULT+1)}})).await;
        let _=peer.writer.write_all(format!("{}\n",json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).as_bytes()).await;
    }).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn acp_approval_selects_allow_once_by_kind_and_never_upgrades_to_permanent() {
    let callbacks = Arc::new(Callbacks {
        allow: true,
        ..Default::default()
    });
    run_case("qwen-code",callbacks.clone(),|mut peer|async move{
        peer.initialize().await;peer.respond("session/new",json!({"sessionId":"session"})).await;
        let prompt=peer.recv().await;
        for (id,options,expected) in [
            ("once",json!([{"optionId":"permanent","name":"Always","kind":"allow_always"},{"optionId":"narrow","name":"Once","kind":"allow_once"}]),json!({"outcome":"selected","optionId":"narrow"})),
            ("permanent-only",json!([{"optionId":"permanent","name":"Always","kind":"allow_always"}]),json!({"outcome":"cancelled"})),
        ]{
            peer.send(json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{"sessionId":"session","toolCall":{"toolCallId":"tool","title":"Write file","kind":"edit"},"options":options}})).await;
            let response=peer.recv().await;assert_eq!(response["result"]["outcome"],expected);
        }
        peer.send(json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).await;
    }).await.unwrap();
    assert_eq!(
        callbacks.approvals.lock().unwrap().len(),
        1,
        "no prompt for unusable permanent-only grant"
    );
}

#[tokio::test]
async fn acp_auth_required_reports_advertised_methods_without_starting_interactive_login() {
    let error=run_case("kimi-code",Arc::new(Callbacks::default()),|mut peer|async move{
        peer.initialize().await;
        let request=peer.recv().await;assert_eq!(request["method"],"session/new");
        peer.send(json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32000,"message":"Authentication required"}})).await;
    }).await.unwrap_err().to_string();
    assert!(error.contains("AUTH_REQUIRED"));
    assert!(error.contains("login"));
}

#[tokio::test]
async fn acp_protocol_mismatch_is_rejected_before_session_or_prompt() {
    let error = run_case(
        "gemini",
        Arc::new(Callbacks::default()),
        |mut peer| async move {
            peer.respond(
                "initialize",
                json!({"protocolVersion":2,"agentCapabilities":{},"authMethods":[]}),
            )
            .await;
        },
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("version") || error.contains("Version"));
}

#[tokio::test]
async fn acp_abnormal_stop_does_not_turn_partial_output_into_success() {
    for reason in ["max_tokens", "refusal", "cancelled"] {
        let reason = reason.to_owned();
        let callbacks = Arc::new(Callbacks::default());
        let result=run_case("grok-build",callbacks.clone(),move|mut peer|async move{
            peer.initialize().await;peer.respond("session/new",json!({"sessionId":"session"})).await;
            let request=peer.recv().await;
            peer.update("session",json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"partial output"}})).await;
            peer.send(json!({"jsonrpc":"2.0","id":request["id"],"result":{"stopReason":reason}})).await;
        }).await;
        assert!(result.is_err());
        assert!(callbacks
            .progress
            .lock()
            .unwrap()
            .iter()
            .any(|text| text.contains("partial output")));
    }
}
