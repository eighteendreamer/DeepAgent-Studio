//! Desktop dispatch contract. The lease owns authorization and serialization.
//! Only the managed Driver owns the cursor overlay and OS input.
use super::*;

#[async_trait]
pub(super) trait DesktopBackend: Sync {
    async fn dispatch(
        &self,
        call: &ComputerCall,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput>;
}

pub(super) struct DriverBackend<'a> {
    registry: Arc<McpRegistry>,
    host: &'a ComputerControlService,
    session: &'a str,
}

impl<'a> DriverBackend<'a> {
    pub(super) fn new(
        registry: Arc<McpRegistry>,
        host: &'a ComputerControlService,
        session: &'a str,
    ) -> Self {
        Self {
            registry,
            host,
            session,
        }
    }

    #[cfg(windows)]
    pub(super) async fn configure_cursor(&self, context: ToolExecutionContext) -> Result<()> {
        // Host-owned feedback only. The session label is identical to the one
        // attached to every click/key. Keep the OS reduced-motion preference.
        let remote = self
            .registry
            .all_tools()
            .into_iter()
            .find(|tool| tool.local_name == "set_agent_cursor_motion")
            .ok_or_else(|| CoreError::invalid("Driver cursor motion unavailable"))?;
        let args = json!({
            "session": self.session, "style": "adaptive", "timing": "deliberate",
            "idle_hide_ms": 0, "dwell_after_click_ms": 300,
            "effects": {"ripple":"on", "squish":"on", "glow":"on"}
        });
        let output = McpToolAdapter::new(remote, self.registry.clone())
            .invoke_with_context(args, context)
            .await?;
        if !output.ok {
            return Err(CoreError::invalid(
                "Driver rejected foreground cursor settings",
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl DesktopBackend for DriverBackend<'_> {
    async fn dispatch(
        &self,
        call: &ComputerCall,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let name = call.remote_name()?;
        let remote = self
            .registry
            .all_tools()
            .into_iter()
            .find(|tool| tool.local_name == name)
            .ok_or_else(|| {
                CoreError::invalid("required computer tool unavailable in the bounded runtime")
            })?;
        let args = call.arguments(&remote.input_schema, self.session)?;
        let store = Arc::new(crate::mcp_image_store::McpAttachmentStore(
            crate::AttachmentService::new(
                crate::data_root::UserPaths::under(self.host.settings.computer_data_root())
                    .attachments,
            ),
        ));
        McpToolAdapter::new(remote, self.registry.clone())
            .with_image_store(store)
            .invoke_with_context(args, context)
            .await
    }
}

#[derive(Default)]
pub(super) struct Observation {
    pub tokens: Vec<String>,
    pub target: (u32, u64),
    pub id: String,
    pub capture: Option<(String, u64, u64)>,
    pub at: i64,
}

impl Observation {
    pub(super) fn new(call: &ComputerCall, output: &ToolOutput) -> Result<Self> {
        let state = &output.value["structuredContent"];
        let target = call
            .pid
            .zip(call.window_id)
            .ok_or_else(|| CoreError::invalid("missing window"))?;
        if !state.is_object()
            || state["pid"]
                .as_u64()
                .is_some_and(|p| p != u64::from(target.0))
            || state["window_id"].as_u64().is_some_and(|w| w != target.1)
        {
            return Err(CoreError::invalid("Driver observation target mismatch"));
        }
        let capture = (call.screenshot == Some(true))
            .then(|| {
                Some((
                    state["capture_id"].as_str()?.to_owned(),
                    state["screenshot_width"].as_u64()?,
                    state["screenshot_height"].as_u64()?,
                ))
            })
            .flatten();
        Ok(Self {
            tokens: state["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["element_token"].as_str().map(str::to_owned))
                .collect(),
            target,
            capture,
            at: now_ms(),
            id: deepagent_core::id::EventId::new().to_string(),
        })
    }

    pub(super) fn admit_element(&self, call: &ComputerCall) -> Result<()> {
        if Some(self.target) != call.pid.zip(call.window_id)
            || !(0..=60_000).contains(&(now_ms() - self.at))
            || call
                .element_token
                .as_ref()
                .is_none_or(|t| !self.tokens.contains(t))
            || (call.delivery_mode == Delivery::Foreground
                && call.state_id.as_ref() != Some(&self.id))
        {
            return Err(CoreError::invalid(
                "observe this window again and use a fresh element_token and foreground state_id",
            ));
        }
        Ok(())
    }

    pub(super) fn admit(&self, call: &ComputerCall) -> Result<()> {
        if Some(self.target) != call.pid.zip(call.window_id) {
            return Err(CoreError::invalid(
                "observe this exact window before every input action",
            ));
        }
        if call.delivery_mode != Delivery::Foreground {
            return Ok(());
        }
        if call.state_id.as_deref() != Some(&self.id)
            || !(0..=60_000).contains(&(now_ms() - self.at))
        {
            return Err(CoreError::invalid(
                "stale foreground state_id; observe this window again",
            ));
        }
        if call.action == "scroll" || (call.action == "click" && call.element_token.is_none()) {
            let valid = self.capture.as_ref().is_some_and(|(id, width, height)| {
                call.capture_id.as_ref() == Some(id)
                    && call.x.is_some_and(|x| (0.0..*width as f64).contains(&x))
                    && call.y.is_some_and(|y| (0.0..*height as f64).contains(&y))
            });
            if !valid {
                return Err(CoreError::invalid(
                    "foreground coordinates require a matching capture_id and in-image point",
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn receipt(
    output: &mut ToolOutput,
    delivery: Delivery,
    allowed: bool,
    after: Option<&ToolOutput>,
) {
    let result = &output.value["structuredContent"];
    let effect = result["effect"].as_str().unwrap_or("unknown");
    let refused = delivery == Delivery::Background
        && effect == "refused"
        && (result["code"] == "background_unavailable"
            || result["escalation"]["recommended"] == "foreground");
    let escalation = if !refused {
        None
    } else if allowed {
        Some("observe_before_foreground")
    } else {
        Some("foreground_authorization_required")
    };
    let post = after
        .map(|o| &o.value["structuredContent"])
        .filter(|v| v.is_object());
    let receipt = json!({
        "delivery_mode":delivery, "route":result["route"], "effect":effect,
        "verified": output.ok && effect == "confirmed" && result["verified"] != false,
        "escalation":escalation, "retry_safe":false,
        "observed":post.is_some(), "tree_markdown":post.and_then(|state| state["tree_markdown"].as_str()),
    });
    output.value["post_action"] = receipt;
}
