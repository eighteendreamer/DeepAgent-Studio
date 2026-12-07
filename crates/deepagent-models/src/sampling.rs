//! Historical sampling evidence DTOs. No model-name rules or parameter rewriting
//! live here; SDK requests preserve explicit caller parameters.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplingReason {
    FlashThinkingFloor,
    FlashNonThinkingFixed,
    ProThinkingToolsFixed,
    ProThinkingNoToolsFixed,
    ProNonThinkingRequested,
    UnpublishedModel,
    UnvalidatedInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSamplingConfig {
    pub configured_top_p: Option<f32>,
    pub effective_top_p: Option<f32>,
    pub wire_top_p: Option<f32>,
    pub thinking_enabled: bool,
    pub tools_enabled: bool,
    pub reason: SamplingReason,
}
