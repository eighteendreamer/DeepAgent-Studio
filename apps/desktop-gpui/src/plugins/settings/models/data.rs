use crate::backend::{Result, Services};
use deepagent_app_core::harness_model_service::{HarnessModelView, HarnessProviderView};
use std::collections::BTreeMap;
pub struct Snapshot {
    pub providers: Vec<HarnessProviderView>,
    pub models: BTreeMap<String, Vec<HarnessModelView>>,
}
pub fn load(s: &Services) -> Result<Snapshot> {
    let providers = s.models.list_providers().map_err(|e| e.to_string())?;
    let models = providers
        .iter()
        .map(|p| {
            Ok((
                p.id.clone(),
                s.models.list_models(&p.id).map_err(|e| e.to_string())?,
            ))
        })
        .collect::<Result<_>>()?;
    Ok(Snapshot { providers, models })
}
pub fn protocol_label(value: &str) -> &str {
    match value {
        "responses" => "Responses",
        "chat_completions" => "Chat Completions",
        "messages" => "Messages (Anthropic)",
        v => v,
    }
}
