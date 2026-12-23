use super::*;
use deepagent_builtins::SubagentOutcome;

pub(in crate::agent_cli) async fn run<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    request: &AgentCliExecution,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<SubagentOutcome> {
    initialize(wire, callbacks).await?;
    wire.send(json!({"id":2,"method":"thread/start","params":{"cwd":request.cwd,"model":request.model,"approvalPolicy":"on-request","sandbox":"danger-full-access","ephemeral":true}})).await?;
    let started = response(wire, 2, callbacks).await?;
    let thread = text(&started["thread"], "id")?.to_owned();
    wire.send(json!({"id":3,"method":"turn/start","params":{"threadId":thread,"input":[{"type":"text","text":request.prompt,"text_elements":[]}]}})).await?;
    // Notifications can arrive before the turn/start response. Keep one reader
    // through the whole exchange rather than discarding early streamed items.
    let mut turn = None;
    let mut completed = None;
    let mut result = String::new();
    let mut tool_use_count = 0;
    loop {
        let frame = wire.recv().await?;
        if frame.get("id") == Some(&json!(3)) && frame.get("method").is_none() {
            if frame.get("error").is_some() {
                return Err(protocol_error(&frame));
            }
            turn = Some(text(&frame["result"]["turn"], "id")?.to_owned());
        } else if frame.get("method").is_some() && frame.get("id").is_some() {
            server_request(wire, &frame, callbacks, Some(&thread), turn.as_deref()).await?;
        } else {
            let params = &frame["params"];
            if params["threadId"] != thread {
                continue;
            }
            if let Some(expected) = &turn {
                if params
                    .get("turnId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id != expected)
                {
                    continue;
                }
            }
            match frame["method"].as_str() {
                Some("item/completed") => {
                    let item = &params["item"];
                    if item["type"] == "agentMessage" {
                        let message = text(item, "text")?;
                        if !result.is_empty() {
                            bounded_append(&mut result, "\n\n")?;
                        }
                        bounded_append(&mut result, message)?;
                        callbacks.progress("message", message);
                    } else if matches!(
                        item["type"].as_str(),
                        Some("commandExecution" | "fileChange" | "mcpToolCall" | "dynamicToolCall")
                    ) {
                        tool_use_count += 1;
                        callbacks.progress(
                            "tool",
                            &serde_json::to_string(
                                &deepagent_core::redaction::scrub_secrets_value(item.clone()),
                            )?,
                        );
                    }
                }
                Some("turn/completed") => {
                    completed = Some(params["turn"].clone());
                }
                Some("error") => return Err(protocol_error(params)),
                _ => {}
            }
        }
        if let (Some(expected), Some(done)) = (&turn, &completed) {
            if done["id"] != *expected {
                return Err(CoreError::other("Codex completed an unexpected turn"));
            }
            return match done["status"].as_str() {
                Some("completed") => Ok(SubagentOutcome {
                    result,
                    tool_use_count,
                    ..Default::default()
                }),
                Some("interrupted") => Err(CoreError::other("Codex turn interrupted")),
                _ => Err(protocol_error(done)),
            };
        }
    }
}

pub(super) async fn initialize<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<()> {
    wire.send(json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"deepagent_studio","version":env!("CARGO_PKG_VERSION")},"capabilities":null}})).await?;
    response(wire, 1, callbacks).await?;
    wire.send(json!({"method":"initialized"})).await?;
    callbacks.progress("initialized", "Codex app-server 已连接");
    Ok(())
}

async fn response<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    id: u64,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<Value> {
    loop {
        let frame = wire.recv().await?;
        if frame["id"] == id && frame.get("method").is_none() {
            if frame.get("error").is_some() {
                return Err(protocol_error(&frame));
            }
            return frame
                .get("result")
                .cloned()
                .ok_or_else(|| CoreError::other("Codex response missing result"));
        }
        if frame.get("id").is_some() && frame.get("method").is_some() {
            server_request(wire, &frame, callbacks, None, None).await?;
        }
    }
}

async fn server_request<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    frame: &Value,
    callbacks: &dyn AgentCliCallbacks,
    thread: Option<&str>,
    turn: Option<&str>,
) -> Result<()> {
    let method = text(frame, "method")?;
    let id = &frame["id"];
    if matches!(
        method,
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"
    ) {
        let call_id = serde_json::to_string(id)?;
        let in_scope = thread.is_some_and(|thread| frame["params"]["threadId"] == thread)
            && turn.is_none_or(|turn| frame["params"]["turnId"] == turn);
        let allowed = in_scope
            && callbacks
                .approve(&call_id, method, frame["params"].clone())
                .await;
        wire.send(json!({"id":id,"result":{"decision":if allowed{"accept"}else{"decline"}}}))
            .await
    } else {
        // New server-side tools/permission APIs must never become implicit grants.
        wire.send(json!({"id":id,"error":{"code":-32601,"message":"Unsupported host request; permission not granted"}})).await
    }
}

fn protocol_error(value: &Value) -> CoreError {
    let message = value
        .pointer("/error/message")
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("Codex protocol request or turn failed");
    CoreError::other(deepagent_core::redaction::scrub_secret_literals(
        &message.chars().take(2000).collect::<String>(),
    ))
}
