//! Per-model-family calibration appended to the cacheable system prefix.
//!
//! Ported verbatim from Tianshu's `MODEL_CALIBRATIONS`
//! (`借鉴/Tianshu-harness/src/prompt/static.ts:286-290`): different model
//! families fail in different predictable ways, so the cognitive layer states
//! the countermeasures explicitly instead of serving every model the same
//! generic prompt. Only families with a grounded upstream calibration are
//! ported; unknown families get no block rather than invented claims.
//!
//! The block is embedded before the dynamic boundary, so it participates in
//! the stable-prefix hash: switching models mid-session restarts the runtime
//! snapshot series (see `runtime_snapshot.rs`), never silently rewrites the
//! past.

/// Tianshu model families with a grounded calibration. `openai`/`anthropic`
/// exist upstream but ship no calibration text, so they resolve to `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelFamily {
    DeepSeek,
    Mimo,
    Glm,
}

impl ModelFamily {
    fn label(self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek",
            Self::Mimo => "mimo",
            Self::Glm => "glm",
        }
    }

    /// Verbatim Tianshu calibration text (static.ts:286-291).
    fn text(self) -> &'static str {
        match self {
            Self::DeepSeek => {
                "改代码前 grep 验证消费方不被破坏。审查/回答时引用代码字段值、函数签名、触发条件的断言——先确认最近一轮是否 read_file 或 grep 过该文件。距今超过 3 轮的记忆不可靠，用一条工具调用确认再下结论。记忆是模糊的，最近一次工具输出才是物理事实。"
            }
            Self::Mimo => {
                "你擅长全景探索，但需收敛：每次探索设定明确目标，达到目标后停止扩展。探索结果用一句话结论收束，再决定下一步。"
            }
            Self::Glm => {
                "你擅长排除法定位问题，但要用行动排除，不用推理排除。怀疑某个方向时，不要在推理里把它推到底再否定——立即用一次工具（grep/read_file/glob/小测试/运行命令）对这个假设打探针、亮红灯（快速证伪），让工具结果替你排除，而不是脑补。推理里冒出\"另一种可能…让我再想想另一个方向\"时，停——把那个方向记成下一轮的探针，不在本轮继续推。每轮推理只产出两件事：选定下一个要验证的假设、用哪个工具，然后立刻输出工具调用。不要在推理里写完整代码：要写代码就直接用 edit/write 工具落地，推理里最多一句\"改哪里、什么思路\"。\n\n不要把\"穷尽查证\"理解为无限工具调用。同一工具同一错误连续 2 次时，停止变体重试，改用不同证据路径；不同路径也被阻断时，报告阻断点和已知证据。每轮最多围绕一个假设查 3 个关键证据，证据足够时收束结论，不要为覆盖所有可能性继续扩展。\n\n分层下达目标——计划阶段：产出\"假设 → 探针（怎么验）→ 预期红/绿灯\"的清单，一次推理给出计划骨架即收束，用 todo 落地，不在脑内预演所有分支。实施阶段：每轮只推进一个 todo，先打探针确认前提再动手，动手即调工具。\n\n步骤纪律：多步任务（≥2 个工具调用才能完成）先建 todo 列表再执行。每轮只处理一个 todo 步骤——推理聚焦当前步骤的执行，不重新审视整个任务的全貌。完成一个步骤后标记完成，下一轮直接进入下一个步骤，不要在推理中重复已完成的分析。这样每轮推理短而精确，避免单轮推理过长导致超时。"
            }
        }
    }
}

/// Detect the model family the same way Tianshu does: substring match on the
/// lowercased model name (`detectModelFamily`, static.ts:315-323). Only the
/// families that carry a calibration are resolved here.
pub(crate) fn detect_model_family(model_id: &str) -> Option<ModelFamily> {
    let lower = model_id.to_lowercase();
    if lower.contains("deepseek") {
        Some(ModelFamily::DeepSeek)
    } else if lower.contains("mimo") {
        Some(ModelFamily::Mimo)
    } else if lower.contains("glm") {
        Some(ModelFamily::Glm)
    } else {
        None
    }
}

/// Render the `<calibration>` block for `model_id`, or `None` when the family
/// has no grounded calibration. The block follows the upstream shape: a
/// `<calibration>` envelope appended after the static prompt.
pub(crate) fn calibration_block(model_id: &str) -> Option<String> {
    let family = detect_model_family(model_id)?;
    Some(format!(
        "<calibration family=\"{}\">{}</calibration>",
        family.label(),
        family.text()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p0_observed_family_guidance_changes_only_the_static_system_prefix() {
        use crate::settings::SandboxMode;
        use crate::system_context::{
            build_system_manifest_with_instruction_sources, SYSTEM_PROMPT_DYNAMIC_BOUNDARY,
        };

        let root = tempfile::tempdir().unwrap();
        let render = |model: &str| {
            let (manifest, _) = build_system_manifest_with_instruction_sources(
                root.path(),
                SandboxMode::WorkspaceWrite,
                None,
                None,
                None,
                None,
                vec![],
                usize::MAX,
                None,
                None,
                "",
                calibration_block(model),
                false,
                &mut |_| {},
                false,
            );
            manifest.render()
        };
        let base = render("neutral-model");
        let (prefix, tail) = base.split_once(SYSTEM_PROMPT_DYNAMIC_BOUNDARY).unwrap();
        assert!(!prefix.contains("<calibration"));
        for (id, family) in [
            ("proxy/DeepSeek-fixture", "deepseek"),
            ("fixture-mimo", "mimo"),
            ("fixture-glm", "glm"),
        ] {
            let rendered = render(id);
            let (head, dynamic) = rendered.split_once(SYSTEM_PROMPT_DYNAMIC_BOUNDARY).unwrap();
            assert!(dynamic == tail);
            let block = calibration_block(id).unwrap();
            assert!(block.starts_with(&format!("<calibration family=\"{family}\">")));
            assert!(head.matches(&block).count() == 1);
            assert!(head.replace(&format!("\n\n{block}"), "") == prefix);
            let extra = head.chars().count() - prefix.chars().count();
            eprintln!("family={family} extra_chars={extra}");
        }
    }

    #[test]
    fn grounded_families_resolve_and_unknown_families_stay_none() {
        assert!(matches!(
            detect_model_family("deepseek-chat"),
            Some(ModelFamily::DeepSeek)
        ));
        assert!(matches!(
            detect_model_family("DeepSeek-V4-Pro"),
            Some(ModelFamily::DeepSeek)
        ));
        // openai family exists upstream without calibration text.
        assert!(detect_model_family("gpt-6-luna").is_none());
        assert!(detect_model_family("claude-opus-5").is_none());
        assert!(detect_model_family("").is_none());
    }

    #[test]
    fn calibration_block_is_wrapped_and_goes_to_deepseek_and_glm() {
        let deepseek = calibration_block("deepseek-v4-flash").unwrap();
        assert!(deepseek.starts_with("<calibration family=\"deepseek\">"));
        assert!(deepseek.contains("最近一次工具输出才是物理事实"));
        assert!(deepseek.ends_with("</calibration>"));

        let glm = calibration_block("glm-5").unwrap();
        assert!(glm.starts_with("<calibration family=\"glm\">"));
        assert!(glm.contains("要用行动排除，不用推理排除"));

        assert!(calibration_block("gpt-6-luna").is_none());
    }
}
