//! P5: identities never supply capabilities or change an explicit declaration.
use deepagent_models::{
    thinking::{ThinkingCapabilities, ThinkingFormat, ThinkingLevel},
    CapabilitySource, ModelCapabilityResolver, ModelInfo, WireMode,
};
use serde_json::json;

const MODELS: &[&str] = &[
    "unknown",
    "deepseek-flash",
    "deepseek-v4-pro",
    "vendor/deepseek-pro",
    "claude-opus-5",
    "kimi-k2",
    "glm-5",
    "grok-4",
    "step-3",
    "doubao-seed-2",
];

#[test]
fn absent_declarations_do_not_invent_controls_format_or_default() {
    for base in [
        "https://api.deepseek.com/anthropic",
        "https://gateway.test/v1",
    ] {
        for model in MODELS {
            for mode in [
                WireMode::Responses,
                WireMode::ChatCompletions,
                WireMode::Messages,
            ] {
                let policy =
                    ThinkingCapabilities::for_route(base, model, mode, &json!({})).unwrap();
                assert_eq!(
                    policy,
                    ThinkingCapabilities::default(),
                    "{base} {model} {mode:?}"
                );
            }
        }
    }
}

#[test]
fn explicit_efforts_never_gain_aliases_off_or_an_unselected_default() {
    for model in MODELS {
        let policy = ThinkingCapabilities::for_model(
            model,
            &json!({
                "effort":{"supported_levels":["low","high","max"],"default_level":"low"}
            }),
        )
        .unwrap();
        assert_eq!(
            policy.levels(),
            [ThinkingLevel::Low, ThinkingLevel::High, ThinkingLevel::Max]
        );
        assert_eq!(policy.default_effort, Some(ThinkingLevel::Low));
        assert!(!policy.allows(ThinkingLevel::Medium));
        assert!(!policy.allows(ThinkingLevel::Off));
        let map = ThinkingCapabilities::for_model(
            model,
            &json!({"reasoning_efforts":{"off":null,"high":"high"}}),
        )
        .unwrap();
        assert_eq!(
            map.default_effort, None,
            "levels alone must not select high"
        );
        assert_eq!(map.thinking_format, ThinkingFormat::EffortOnly);
    }
}

#[test]
fn capacity_and_modalities_are_metadata_owned_not_model_name_owned() {
    let resolver = ModelCapabilityResolver::new();
    for model in MODELS {
        let fallback = resolver.resolve_model_id(model);
        assert_eq!(
            (fallback.context_window, fallback.max_output_tokens),
            (128_000, 32_000),
            "{model}"
        );
        assert_eq!(fallback.input_modalities, None, "{model}");
        assert!(!fallback.supports_thinking, "{model}");
        assert_eq!(
            fallback.capability_source,
            CapabilitySource::ConservativeFallback
        );
        let metadata: ModelInfo = serde_json::from_value(json!({
            "id":model,"context_window":8192,"max_output_tokens":1024,"input_modalities":["text"]
        }))
        .unwrap();
        let policy = resolver.resolve_model(&metadata);
        assert_eq!(
            (policy.context_window, policy.max_output_tokens),
            (8192, 1024)
        );
        assert_eq!(policy.input_modalities, Some(vec!["text".into()]));
        assert!(
            !policy.supports_thinking,
            "capacity metadata must not infer thinking"
        );
    }
}
