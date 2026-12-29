//! The same RunLease admits native and Driver actions. System actions are
//! bound to an accessibility element, never to unverified screen coordinates.
use super::*;

pub(super) struct SystemBackend<'a>(pub &'a RunLease);

pub(super) fn validate(call: &ComputerCall, grant: &ComputerGrant) -> Result<()> {
    if matches!(call.action.as_str(), "launch" | "restore") {
        if !grant.control {
            return Err(CoreError::invalid(
                "computer control authorization is required",
            ));
        }
        return Ok(());
    }
    if !call.mutates() {
        return Ok(());
    }
    if !grant.control || grant.provider == "linux-wayland-atspi" {
        return Err(CoreError::invalid("observation only"));
    }
    if call.element_token.as_deref().is_none_or(str::is_empty)
        || call.x.is_some()
        || call.y.is_some()
        || call.capture_id.is_some()
    {
        return Err(CoreError::invalid(
            "use an observed element_token, not coordinates",
        ));
    }
    let valid = match call.action.as_str() {
        "type" => call
            .text
            .as_ref()
            .is_some_and(|s| !s.is_empty() && !s.contains('\0') && s.len() <= 4096),
        "key" => call.key.as_ref().is_some_and(|k| {
            matches!(
                k.to_ascii_lowercase().as_str(),
                "enter"
                    | "return"
                    | "escape"
                    | "space"
                    | "tab"
                    | "delete"
                    | "backspace"
                    | "up"
                    | "down"
                    | "left"
                    | "right"
            )
        }),
        "scroll" => matches!(
            call.direction.as_deref(),
            Some("up" | "down" | "left" | "right")
        ),
        "click" => true,
        _ => false,
    };
    if !valid {
        return Err(CoreError::invalid(
            "unsupported accessibility input arguments",
        ));
    }
    Ok(())
}

pub(super) fn schema(grant: &ComputerGrant) -> serde_json::Value {
    let mut schema = ComputerCall::schema(grant, false);
    let fields = schema["properties"].as_object_mut().unwrap();
    for key in ["x", "y", "capture_id"] {
        fields.remove(key);
    }
    if grant.control {
        fields.insert("element_token".into(), json!({"type":"string","description":"Required for every input. Copy from the latest observation of this window."}));
        fields.insert(
            "text".into(),
            json!({"type":"string","description":"Insert at caret, up to 4096 UTF-8 bytes."}),
        );
        fields.insert("key".into(), json!({"type":"string","enum":["enter","return","escape","space","tab","delete","backspace","up","down","left","right"]}));
    } else {
        for key in ["text", "element_token", "key", "amount", "direction"] {
            fields.remove(key);
        }
    }
    schema
}

#[async_trait]
impl DesktopBackend for SystemBackend<'_> {
    async fn dispatch(&self, call: &ComputerCall, _: ToolExecutionContext) -> Result<ToolOutput> {
        let lease = self.0;
        let host = lease.current()?;
        let platform = Platform::current();
        let grant = lease.grant.identity();
        if platform.provider() != grant.provider
            || !platform.system()
            || !grant.all_applications
            || call.pid == Some(std::process::id())
        {
            return Err(CoreError::invalid(
                "native target or session outside authorized scope",
            ));
        }
        validate(call, grant)?;
        let mut input = serde_json::to_value(call)?;
        input["host"] = std::process::id().into();
        let guard = lease.system_job.clone().lock_owned().await;
        lease.current()?;
        if !lease
            .started
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            host.changed();
        }
        let cancel = lease.cancel.clone();
        let value = tokio::spawn(async move {
            // close() waits for this guard even if the caller drops the RPC future.
            let _guard = guard;
            if cancel.is_cancelled() {
                return Err(CoreError::invalid("computer action cancelled"));
            }
            native::system::request(input, cancel).await
        })
        .await
        .map_err(|_| CoreError::other("computer accessibility worker failed"))??;
        if call.action == "windows" {
            return Ok(ToolOutput::success(value));
        }
        let mut value = value;
        if call.action == "observe" {
            if value["pid"].as_u64() != call.pid.map(u64::from)
                || value["window_id"].as_u64() != call.window_id
                || !value["elements"].is_array()
            {
                return Err(CoreError::invalid("system observation identity mismatch"));
            }
            // Tree projection for the shared post-action receipt.
            value["tree_markdown"] = json!(serde_json::to_string(&value["elements"])?);
        }
        let mut output = ToolOutput::success(json!({"structuredContent": value}));
        if output.value["structuredContent"]["effect"] == "refused" {
            output.ok = false;
        }
        Ok(output)
    }
}
