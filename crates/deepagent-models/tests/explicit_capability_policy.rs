//! Model reasoning capabilities come from declarations, independent of model ids.
use deepagent_models::{
    CapabilitySource, ModelCapabilityResolver, ModelInfo, WireMode,
    thinking::{ThinkingCapabilities, ThinkingFormat, ThinkingLevel},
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
fn route_presets_never_force_an_application_default() {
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
                assert_eq!(policy.default_effort, None, "{base} {model} {mode:?}");
            }
        }
    }
}

#[test]
fn explicit_maps_and_catalog_defaults_survive_route_presets() {
    for model in MODELS {
        let policy = ThinkingCapabilities::for_model(
            model,
            &json!({
                "effort":{"supported_levels":["low","high","max"],"default_level":"low"}
            }),
        )
        .unwrap();
        assert_eq!(
            policy.distinct_levels(),
            [ThinkingLevel::Low, ThinkingLevel::High, ThinkingLevel::Max]
        );
        assert_eq!(policy.default_effort, Some(ThinkingLevel::Low));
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
fn model_names_do_not_infer_reasoning_capabilities_or_wire_mappings() {
    for model in MODELS {
        let inferred = ThinkingCapabilities::for_model(model, &json!({})).unwrap();
        assert!(inferred.levels().is_empty(), "{model}");
        assert_eq!(inferred.thinking_format, ThinkingFormat::EffortOnly);
    }

    let declared = ThinkingCapabilities::for_model(
        "deepseek-flash",
        &json!({"reasoning_efforts":{"low":"minimal","medium":"high","max":"xhigh"}}),
    )
    .unwrap();
    assert_eq!(
        declared.wire_effort(ThinkingLevel::Low).unwrap(),
        Some("minimal")
    );
    assert_eq!(
        declared.wire_effort(ThinkingLevel::Medium).unwrap(),
        Some("high")
    );
    assert_eq!(
        declared.wire_effort(ThinkingLevel::Max).unwrap(),
        Some("xhigh")
    );
}

#[test]
fn messages_transport_format_must_be_declared_for_each_model() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        let policy = ThinkingCapabilities::for_route(
            "https://gateway.test/v1",
            "claude-opus-5-5",
            mode,
            &json!({}),
        )
        .unwrap();
        assert!(policy.levels().is_empty());
        assert_eq!(policy.default_effort, None);
        assert_eq!(policy.thinking_format, ThinkingFormat::EffortOnly);
    }

    let configured = ThinkingCapabilities::for_route(
        "https://gateway.test/v1",
        "claude-opus-5-5",
        WireMode::Messages,
        &json!({
            "reasoning_efforts":{"low":"low","medium":"medium","high":"high","max":"max"},
            "thinking_format":"adaptive"
        }),
    )
    .unwrap();
    assert_eq!(configured.distinct_levels().len(), 4);
    assert_eq!(configured.thinking_format, ThinkingFormat::Adaptive);
    assert_eq!(
        configured.wire_effort(ThinkingLevel::Max).unwrap(),
        Some("max")
    );
}

#[test]
fn capacities_are_not_guessed_and_explicit_modalities_win_over_legacy_snapshots() {
    let resolver = ModelCapabilityResolver::new();
    for model in MODELS {
        let fallback = resolver.resolve_model_id(model);
        assert_eq!(
            (fallback.context_window, fallback.max_output_tokens),
            (1_000_000, 32_000),
            "{model}"
        );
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
    assert_eq!(
        resolver.resolve_model_id("deepseek-flash").input_modalities,
        Some(vec!["text".into(), "image".into()])
    );
}
