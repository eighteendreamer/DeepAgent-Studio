#![allow(dead_code)]
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::computer_control::execution) struct BrowserCall {
    pub action: String,
    pub url: Option<String>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub text: Option<String>,
    pub replace: Option<bool>,
    pub tab_ref: Option<String>,
    pub input_route: Option<String>,
}

impl BrowserCall {
    pub fn ends(&self) -> bool {
        self.action == "end"
    }
    pub fn validate(&self, grant: &BrowserGrant) -> Result<()> {
        if self.action != "navigate" && self.url.is_some()
            || !matches!(self.action.as_str(), "click" | "type") && self.reference.is_some()
            || self.action != "type" && (self.text.is_some() || self.replace.is_some())
            || self.action != "select_tab" && self.tab_ref.is_some()
            || self.action != "click" && self.input_route.is_some()
        {
            return Err(CoreError::invalid(
                "browser fields do not match the requested action",
            ));
        }
        match self.action.as_str() {
            "end" | "observe" | "tabs" => Ok(()),
            "select_tab" => {
                if self
                    .tab_ref
                    .as_ref()
                    .is_none_or(|value| value.is_empty() || value.len() > 1024)
                {
                    return Err(CoreError::invalid(
                        "select_tab requires a fresh host tab_ref",
                    ));
                }
                Ok(())
            }
            "navigate" => grant.permits(
                self.url
                    .as_deref()
                    .ok_or_else(|| CoreError::invalid("browser navigation requires url"))?,
            ),
            "click" | "type" => {
                if !grant.application.control {
                    return Err(CoreError::invalid("browser grant allows observation only"));
                }
                if self
                    .input_route
                    .as_deref()
                    .is_some_and(|route| !matches!(route, "trusted" | "dom_event"))
                {
                    return Err(CoreError::invalid("unsupported browser input route"));
                }
                if self
                    .reference
                    .as_ref()
                    .is_none_or(|reference| reference.is_empty() || reference.len() > 1024)
                {
                    return Err(CoreError::invalid("browser input requires a fresh ref"));
                }
                if self.action == "type"
                    && self
                        .text
                        .as_ref()
                        .is_none_or(|text| text.chars().count() > 16000)
                {
                    return Err(CoreError::invalid(
                        "browser type requires at most 16000 text characters",
                    ));
                }
                Ok(())
            }
            _ => Err(CoreError::invalid("unsupported browser action")),
        }
    }
    pub fn schema(control: bool) -> serde_json::Value {
        let actions = if control {
            vec![
                "navigate",
                "observe",
                "tabs",
                "select_tab",
                "click",
                "type",
                "end",
            ]
        } else {
            vec!["navigate", "observe", "tabs", "select_tab", "end"]
        };
        json!({"type":"object","additionalProperties":false,"required":["action"],"properties":{
            "action":{"type":"string","enum":actions},"url":{"type":"string"},
            "ref":{"type":"string"},"text":{"type":"string","maxLength":16000},"replace":{"type":"boolean","default":false},
            "tab_ref":{"type":"string","description":"Fresh host ref from tabs; select_tab only. Selection changes the tool's target without activating a native window."},
            "input_route":{"type":"string","enum":["dom_event","trusted"],"default":"dom_event","description":"click only. trusted requests a background CDP click for trust-gated controls and links. Never replay an unknown outcome or fall back to foreground input."}
        }})
    }
}
