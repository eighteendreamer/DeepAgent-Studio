//! Official stable-v1 SDK. The host owns processes, deadlines and authority;
//! the SDK owns bidirectional RPC dispatch, response correlation and ordering.
use super::*;
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::{schema::*, ConnectionTo};
use agent_client_protocol::{Agent, Client, Error as AcpError, ErrorCode};
use deepagent_builtins::SubagentOutcome;
use deepagent_core::Result;
use std::collections::HashSet;
use std::sync::Mutex;

#[derive(Default)]
struct State {
    session: Option<SessionId>,
    answer: String,
    tools: HashSet<String>,
    auth_methods: Vec<String>,
    fatal: Option<String>,
}

pub(in crate::agent_cli) async fn run<R, W>(
    reader: R,
    writer: W,
    request: &AgentCliExecution,
    callbacks: Arc<dyn AgentCliCallbacks>,
) -> Result<SubagentOutcome>
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let state = Arc::new(Mutex::new(State::default()));
    let outcome = Arc::new(Mutex::new(None));
    let updates = state.clone();
    let permission_state = state.clone();
    let setup = state.clone();
    let update_callbacks = callbacks.clone();
    let permission_callbacks = callbacks.clone();
    let output = outcome.clone();
    let cwd = request.cwd.clone();
    let prompt = request.prompt.clone();
    let model = request.model.clone();
    let result = Client
        .v1()
        .on_receive_notification(
            async move |notification: SessionNotification, _cx| {
                let progress = {
                    let mut state = updates.lock().unwrap_or_else(|p| p.into_inner());
                    if state.session.as_ref() != Some(&notification.session_id) {
                        return Ok(());
                    }
                    match update(&mut state, notification.update) {
                        Ok(progress) => progress,
                        Err(error) => {
                            state.fatal = Some(format!("{error:?}"));
                            return Err(error);
                        }
                    }
                };
                if let Some((stage, detail)) = progress {
                    update_callbacks.progress(stage, &detail);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _connection| {
                let in_scope = permission_state
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .session
                    .as_ref()
                    == Some(&request.session_id);
                let mut outcome = RequestPermissionOutcome::Cancelled;
                if in_scope {
                    if let Some(option) = request
                        .options
                        .iter()
                        .find(|option| option.kind == PermissionOptionKind::AllowOnce)
                    {
                        let arguments = serde_json::to_value(&request.tool_call)
                            .map_err(|error| AcpError::internal_error().data(error.to_string()))?;
                        let allowed = permission_callbacks
                            .approve(
                                &request.tool_call.tool_call_id.0,
                                "acp/request_permission",
                                arguments,
                            )
                            .await;
                        let selected = if allowed {
                            Some(option)
                        } else {
                            request
                                .options
                                .iter()
                                .find(|option| option.kind == PermissionOptionKind::RejectOnce)
                        };
                        if let Some(option) = selected {
                            outcome = RequestPermissionOutcome::Selected(
                                SelectedPermissionOutcome::new(option.option_id.clone()),
                            );
                        }
                    }
                }
                responder.respond(RequestPermissionResponse::new(outcome))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(
            lines::acp_transport(reader, writer),
            async move |connection: ConnectionTo<Agent>| {
                // Do not advertise host fs, terminal, login or elicitation handlers
                // that are not implemented through the existing permission layer.
                let init = connection
                    .send_request(
                        InitializeRequest::new(ProtocolVersion::V1)
                            .client_capabilities(ClientCapabilities::new()),
                    )
                    .block_task()
                    .await?;
                if init.protocol_version != ProtocolVersion::V1 {
                    return Err(AcpError::invalid_params()
                        .data("ACP protocol version mismatch: stable v1 required"));
                }
                setup.lock().unwrap_or_else(|p| p.into_inner()).auth_methods = init
                    .auth_methods
                    .iter()
                    .take(32)
                    .map(|method| method.id().0.chars().take(256).collect())
                    .collect();
                callbacks.progress(
                    "initialized",
                    &redacted_json(json!({
                        "protocolVersion": init.protocol_version,
                        "agentInfo": init.agent_info,
                        "agentCapabilities": init.agent_capabilities,
                    }))?,
                );
                // Reuse the CLI's configured authentication. Never select an auth
                // method, start a login terminal/browser or read its token files.
                let created = connection
                    .send_request(NewSessionRequest::new(cwd))
                    .block_task()
                    .await?;
                if created.session_id.0.is_empty() || created.session_id.0.len() > 1024 {
                    return Err(AcpError::invalid_params().data("invalid ACP session identifier"));
                }
                setup.lock().unwrap_or_else(|p| p.into_inner()).session =
                    Some(created.session_id.clone());
                if let Some(model) = model {
                    select_model(&connection, &created, &model).await?;
                }
                let response = connection
                    .send_request(PromptRequest::new(
                        created.session_id,
                        vec![ContentBlock::Text(TextContent::new(prompt))],
                    ))
                    .block_task()
                    .await?;
                if response.stop_reason != StopReason::EndTurn {
                    return Err(AcpError::internal_error()
                        .data(format!("ACP_INCOMPLETE: {:?}", response.stop_reason)));
                }
                let state = setup.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(error) = &state.fatal {
                    return Err(AcpError::internal_error().data(error.clone()));
                }
                *output.lock().unwrap_or_else(|p| p.into_inner()) = Some(SubagentOutcome {
                    result: state.answer.clone(),
                    tool_use_count: state.tools.len(),
                    ..Default::default()
                });
                Ok(())
            },
        )
        .await;
    result.map_err(|error| {
        let state = state.lock().unwrap_or_else(|p| p.into_inner());
        let error_detail = redacted_json(&error)
            .unwrap_or_else(|_| "ACP error serialization failed".into());
        let details = if error.code == ErrorCode::AUTH_REQUIRED {
            format!("ACP_AUTH_REQUIRED: {} needs existing CLI login/configuration; advertised methods: {}; no interactive login started; {error_detail}",request.cli_id,state.auth_methods.join(", "))
        } else {
            format!("ACP {}: {error_detail}", request.cli_id)
        };
        CoreError::other(deepagent_core::redaction::scrub_secret_literals(&details)
            .chars().take(4000).collect::<String>())
    })?;
    let result = outcome
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
        .ok_or_else(|| CoreError::other("ACP closed without a completed prompt result"));
    result
}

fn update(
    state: &mut State,
    update: SessionUpdate,
) -> std::result::Result<Option<(&'static str, String)>, AcpError> {
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            if let ContentBlock::Text(content) = chunk.content {
                bounded_append(&mut state.answer, &content.text)
                    .map_err(|error| AcpError::internal_error().data(error.to_string()))?;
                return Ok(Some(("message", content.text)));
            }
        }
        SessionUpdate::ToolCall(call) => {
            track_tool(state, &call.tool_call_id.0)?;
            return Ok(Some(("tool", redacted_json(call)?)));
        }
        SessionUpdate::ToolCallUpdate(call) => {
            track_tool(state, &call.tool_call_id.0)?;
            return Ok(Some(("tool", redacted_json(call)?)));
        }
        _ => {}
    }
    Ok(None)
}

fn redacted_json(value: impl Serialize) -> std::result::Result<String, AcpError> {
    let value = serde_json::to_value(value)
        .map_err(|error| AcpError::internal_error().data(error.to_string()))?;
    serde_json::to_string(&deepagent_core::redaction::scrub_secrets_value(value))
        .map_err(|error| AcpError::internal_error().data(error.to_string()))
}

fn track_tool(state: &mut State, id: &str) -> std::result::Result<(), AcpError> {
    if id.is_empty() || id.len() > 256 || (state.tools.len() >= 1024 && !state.tools.contains(id)) {
        return Err(AcpError::invalid_params().data("ACP tool identity/budget exceeded"));
    }
    state.tools.insert(id.to_owned());
    Ok(())
}

async fn select_model(
    connection: &ConnectionTo<Agent>,
    created: &NewSessionResponse,
    model: &str,
) -> std::result::Result<(), AcpError> {
    let option = created
        .config_options
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|option| option.category == Some(SessionConfigOptionCategory::Model))
        .ok_or_else(|| {
            AcpError::invalid_params()
                .data("ACP_MODEL_UNAVAILABLE: agent did not advertise model selection")
        })?;
    let SessionConfigKind::Select(select) = &option.kind else {
        return Err(AcpError::invalid_params()
            .data("ACP_MODEL_UNAVAILABLE: model selector is not a select option"));
    };
    let available = match &select.options {
        SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .any(|option| option.value.0.as_ref() == model),
        SessionConfigSelectOptions::Grouped(groups) => groups.iter().any(|group| {
            group
                .options
                .iter()
                .any(|option| option.value.0.as_ref() == model)
        }),
        _ => false,
    };
    if !available {
        return Err(AcpError::invalid_params()
            .data("ACP_MODEL_UNAVAILABLE: requested model was not advertised"));
    }
    if select.current_value.0.as_ref() != model {
        connection
            .send_request(SetSessionConfigOptionRequest::new(
                created.session_id.clone(),
                option.id.clone(),
                model,
            ))
            .block_task()
            .await?;
    }
    Ok(())
}
