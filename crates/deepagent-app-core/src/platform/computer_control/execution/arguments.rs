//! Small host protocol. Driver fields are mapped only after schema discovery.
use super::*;

// Fixed Driver 0.69.0: platform-windows/src/tools/scroll.rs input schema.
const MAX_SCROLL_AMOUNT: u64 = 50;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Delivery {
    #[default]
    Background,
    Foreground,
}

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct ComputerCall {
    pub action: String,
    #[serde(default)]
    pub delivery_mode: Delivery,
    pub state_id: Option<String>,
    pub pid: Option<u32>,
    pub window_id: Option<u64>,
    pub element_token: Option<String>,
    pub capture_id: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub text: Option<String>,
    pub key: Option<String>,
    pub direction: Option<String>,
    pub amount: Option<u64>,
    pub screenshot: Option<bool>,
    pub executable: Option<String>,
}

impl ComputerCall {
    pub(super) fn validate(&mut self, images: bool, grant: &ComputerGrant) -> Result<()> {
        if self.delivery_mode == Delivery::Foreground
            && (!self.mutates() || !grant.control || !grant.foreground)
        {
            return Err(CoreError::invalid("foreground delivery requires explicit desktop collaboration authorization and an input action"));
        }
        // Some providers fill every optional schema field with a placeholder.
        // Discovery never selects a PID. Only the host decides its scope.
        if self.action == "windows" {
            *self = Self {
                action: "windows".into(),
                ..Default::default()
            };
            return Ok(());
        }
        if self.action == "launch" {
            if !grant.control {
                return Err(CoreError::invalid(
                    "launch requires computer control authorization",
                ));
            }
            let executable = self
                .executable
                .as_deref()
                .map(str::trim)
                .unwrap_or_default();
            if executable.is_empty() || executable.len() > 4096 || executable.contains('\0') {
                return Err(CoreError::invalid(
                    "launch requires an executable path or application name",
                ));
            }
            self.executable = Some(executable.to_string());
            return Ok(());
        }
        if self.action == "bring_to_front"
            && (grant.provider != Platform::Windows.provider()
                || self.delivery_mode != Delivery::Foreground)
        {
            return Err(CoreError::invalid(
                "bring_to_front requires the Windows Driver and explicit foreground delivery",
            ));
        }
        self.element_token = self.element_token.take().filter(|s| !s.is_empty());
        self.capture_id = self.capture_id.take().filter(|s| !s.is_empty());
        if self.element_token.is_some()
            && self.capture_id.is_none()
            && self.x == Some(0.)
            && self.y == Some(0.)
        {
            self.x = None;
            self.y = None;
        }
        if self.delivery_mode == Delivery::Foreground
            && self.state_id.as_deref().is_none_or(str::is_empty)
        {
            return Err(CoreError::invalid(
                "foreground delivery requires state_id from a fresh observe",
            ));
        }
        if self.action == "end" {
            return Ok(());
        }
        self.remote_name()?;
        if self.action == "observe" && self.screenshot == Some(true) && !images {
            return Err(CoreError::invalid(
                "the selected protocol cannot return tool screenshots; use text observation or select the Responses protocol",
            ));
        }
        if self.action != "windows"
            && self.action != "launch"
            && (self.pid.is_none_or(|pid| pid == 0) || self.window_id.is_none_or(|id| id == 0))
        {
            return Err(CoreError::invalid(
                "an exact authorized pid and window_id are required",
            ));
        }
        if self.text.as_ref().is_some_and(|text| text.len() > 64000) {
            return Err(CoreError::invalid("computer input text is too long"));
        }
        if self
            .amount
            .is_some_and(|amount| !(1..=MAX_SCROLL_AMOUNT).contains(&amount))
        {
            return Err(CoreError::invalid("scroll amount must be between 1 and 50"));
        }
        Ok(())
    }
    pub(super) fn mutates(&self) -> bool {
        matches!(
            self.action.as_str(),
            "click" | "type" | "key" | "scroll" | "launch" | "restore" | "bring_to_front"
        )
    }
    pub(super) fn remote_name(&self) -> Result<&'static str> {
        match self.action.as_str() {
            "windows" => Ok("list_windows"),
            "observe" => Ok("get_window_state"),
            "click" => Ok("click"),
            "type" => Ok("type_text"),
            "key" => Ok("press_key"),
            "scroll" => Ok("scroll"),
            "launch" => Ok("launch_application"),
            "restore" => Ok("restore_window"),
            "bring_to_front" => Ok("bring_to_front"),
            _ => Err(CoreError::invalid("unsupported computer action")),
        }
    }
    pub(super) fn arguments(
        &self,
        schema: &serde_json::Value,
        session: &str,
    ) -> Result<serde_json::Value> {
        let pid = self
            .pid
            .filter(|p| *p > 0)
            .ok_or_else(|| CoreError::invalid("select a pid from authorized windows"))?;
        let window_id = self
            .window_id
            .filter(|id| *id > 0)
            .ok_or_else(|| CoreError::invalid("select an exact window_id"))?;
        let properties = schema["properties"]
            .as_object()
            .ok_or_else(|| CoreError::invalid("unsupported Driver input schema"))?;
        let mut args = json!({});
        if self.action == "observe" || !properties.contains_key("target") {
            args["pid"] = pid.into();
            args["window_id"] = window_id.into();
        } else {
            args["target"] = json!({"kind":"window","pid":pid,"window_id":window_id});
        }
        if properties.contains_key("session") {
            args["session"] = session.into();
        }
        // Activation is itself a foreground operation. The Driver accepts
        // only the exact identity and session, not an input delivery mode.
        if self.mutates() && self.action != "bring_to_front" {
            if self.delivery_mode == Delivery::Foreground
                && !properties
                    .get("delivery_mode")
                    .and_then(|schema| schema["enum"].as_array())
                    .is_some_and(|modes| modes.iter().any(|mode| mode == "foreground"))
            {
                return Err(CoreError::invalid(
                    "Driver does not advertise foreground delivery for this action",
                ));
            }
            if properties.contains_key("delivery_mode") {
                args["delivery_mode"] = json!(self.delivery_mode);
            }
        }
        match self.action.as_str() {
            "observe" => {
                args["include_screenshot"] = self.screenshot.unwrap_or(false).into();
                args["include_accessibility_tree"] = true.into();
            }
            "click" => {
                if let Some(token) = &self.element_token {
                    if self.x.is_some() || self.y.is_some() || self.capture_id.is_some() {
                        return Err(CoreError::invalid(
                            "choose an element or captured coordinates",
                        ));
                    }
                    args["element_token"] = token.clone().into();
                } else {
                    args["x"] = self
                        .x
                        .ok_or_else(|| CoreError::invalid("click requires x"))?
                        .into();
                    args["y"] = self
                        .y
                        .ok_or_else(|| CoreError::invalid("click requires y"))?
                        .into();
                    args["capture_id"] = self
                        .capture_id
                        .as_ref()
                        .ok_or_else(|| {
                            CoreError::invalid("coordinate clicks require a fresh capture_id")
                        })?
                        .clone()
                        .into();
                }
            }
            "type" => {
                args["text"] = self
                    .text
                    .as_ref()
                    .ok_or_else(|| CoreError::invalid("type requires text"))?
                    .clone()
                    .into();
            }
            "key" => {
                args["key"] = self
                    .key
                    .as_ref()
                    .ok_or_else(|| CoreError::invalid("key action requires key"))?
                    .clone()
                    .into();
            }
            "scroll" => {
                args["direction"] = self
                    .direction
                    .as_ref()
                    .filter(|d| ["up", "down", "left", "right"].contains(&d.as_str()))
                    .ok_or_else(|| CoreError::invalid("invalid scroll direction"))?
                    .clone()
                    .into();
                args["x"] = self
                    .x
                    .ok_or_else(|| CoreError::invalid("scroll requires x"))?
                    .into();
                args["y"] = self
                    .y
                    .ok_or_else(|| CoreError::invalid("scroll requires y"))?
                    .into();
                args["amount"] = self.amount.unwrap_or(3).into();
            }
            "bring_to_front" => {}
            _ => return Err(CoreError::invalid("unsupported computer action")),
        }
        if matches!(self.action.as_str(), "type" | "key") {
            if let Some(token) = &self.element_token {
                if !properties.contains_key("element_token") {
                    return Err(CoreError::invalid(
                        "Driver does not support element-specific input for this action",
                    ));
                }
                args["element_token"] = token.clone().into();
            }
        }
        if args
            .as_object()
            .unwrap()
            .keys()
            .any(|key| !properties.contains_key(key))
        {
            return Err(CoreError::invalid(
                "Driver schema differs from reviewed computer adapter",
            ));
        }
        Ok(args)
    }

    pub(super) fn schema(grant: &ComputerGrant, images: bool) -> serde_json::Value {
        let mut actions = if grant.control {
            vec![
                "windows", "observe", "click", "type", "key", "scroll", "launch", "restore", "end",
            ]
        } else {
            vec!["windows", "observe", "end"]
        };
        if grant.control && grant.foreground && grant.provider == Platform::Windows.provider() {
            actions.push("bring_to_front");
        }
        let mut schema = json!({"type":"object","required":["action"],"additionalProperties":false,"properties":{
            "action":{"type":"string","enum":actions},"pid":{"type":"integer","minimum":1},"window_id":{"type":"integer","minimum":1},
            "executable":{"type":"string","description":"Application executable path or platform application name for launch. Arguments and shell commands are not accepted."},
            "element_token":{"type":"string"},"capture_id":{"type":"string"},"x":{"type":"number"},"y":{"type":"number"},
            "text":{"type":"string","maxLength":16000},"key":{"type":"string"},"direction":{"type":"string","enum":["up","down","left","right"]},
            "amount":{"type":"integer","minimum":1,"maximum":MAX_SCROLL_AMOUNT}}});
        if grant.control && grant.foreground {
            schema["properties"]["delivery_mode"] = json!({"type":"string","enum":["background","foreground"],"default":"background","description":"Input only. Foreground can activate a window and use real keyboard/pointer input. Requires a fresh state_id."});
            schema["properties"]["state_id"] = json!({"type":"string","description":"Copy state_id from the latest explicit observe for foreground input."});
        }
        if images {
            schema["properties"]["screenshot"] = json!({"type":"boolean","default":false});
        }
        schema
    }
}
