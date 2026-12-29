//! Token counting abstraction.
//!
//! The budget system needs to estimate token counts for prompt fragments. We
//! abstract this behind [`TokenCounter`] so a precise model-specific tokenizer
//! (e.g. a BPE implementation) can replace the heuristic without touching the
//! budgeting logic.

/// Anything that can estimate the token cost of a piece of text.
pub trait TokenCounter: Send + Sync {
    /// Estimated number of tokens in `text`.
    fn count(&self, text: &str) -> usize;

    fn source(&self) -> &'static str {
        "custom_text_estimate"
    }
}

/// A fast, dependency-free heuristic tokenizer.
///
/// Uses a mixed-script estimate: CJK characters are roughly one token each in
/// modern BPE vocabularies (weighted at 5/6 to stay slightly conservative),
/// while Latin/code text averages ~4 chars/token. The estimate is never
/// fewer than the whitespace word count, which keeps short-word bursts
/// honest. This is still a cheap fragment-ranking estimate, not a
/// conservative provider pressure count.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeuristicTokenizer;

impl HeuristicTokenizer {
    /// Construct the heuristic tokenizer.
    pub const fn new() -> Self {
        Self
    }
}

/// Ranges where one character is approximately one BPE token: CJK ideographs
/// and extensions, kana, and Hangul syllables.
const CJK_ONE_TOKEN_PER_CHAR_RANGES: &[(u32, u32)] = &[
    (0x4e00, 0x9fff),
    (0x3400, 0x4dbf),
    (0x20000, 0x2a6df),
    (0x3040, 0x309f),
    (0x30a0, 0x30ff),
    (0xac00, 0xd7af),
];

fn is_cjk_per_char(ch: char) -> bool {
    let code = ch as u32;
    CJK_ONE_TOKEN_PER_CHAR_RANGES
        .iter()
        .any(|&(low, high)| code >= low && code <= high)
}

impl TokenCounter for HeuristicTokenizer {
    fn source(&self) -> &'static str {
        "heuristic_mixed_script_estimate"
    }

    fn count(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let (other, cjk) = text.chars().fold((0usize, 0usize), |(other, cjk), ch| {
            if is_cjk_per_char(ch) {
                (other, cjk + 1)
            } else {
                (other + 1, cjk)
            }
        });
        let by_script = other.div_ceil(4) + cjk.saturating_mul(5).div_ceil(6);
        let by_words = text.split_whitespace().count();
        by_script.max(by_words).max(1)
    }
}

/// Provider-neutral estimate used when a route has no exact tokenizer or
/// remote count endpoint.
///
/// The implementation is intentionally shared with [`HeuristicTokenizer`].
/// Keeping a separate type gives request metering a stable provenance label and
/// leaves room for replacing the generic strategy without changing the budget
/// pipeline.
pub(crate) struct GenericTokenEstimate;

impl TokenCounter for GenericTokenEstimate {
    fn count(&self, text: &str) -> usize {
        HeuristicTokenizer.count(text)
    }

    fn source(&self) -> &'static str {
        "generic_mixed_script_estimate"
    }
}

/// Deliberately cautious fallback when no matching prompt template is known.
/// UTF-8 byte length is not a claim about an arbitrary provider's tokenizer or
/// hidden prompt. It trades early compaction for avoiding character/4's known
/// multilingual undercount; provider usage still calibrates subsequent turns.
#[derive(Debug, Clone, Copy, Default)]
pub struct ByteTokenCounter;

impl TokenCounter for ByteTokenCounter {
    fn count(&self, text: &str) -> usize {
        text.len()
    }

    fn source(&self) -> &'static str {
        "utf8_bytes_estimate:unmatched_template"
    }
}

/// Plain-text counter at the existing TokenCounter seam. Full requests must
/// additionally use the model client's official template/serializer boundary.
#[derive(Debug, Clone, Copy)]
pub struct ModelTokenCounter(deepagent_models::tokenizer::TokenMetering);

impl ModelTokenCounter {
    /// A name without a route cannot establish a tokenizer version.
    pub fn for_model(_model: &str) -> Self {
        Self(Default::default())
    }

    pub fn for_client(client: &deepagent_models::ModelClient, model: &str) -> Self {
        Self(client.token_metering(model))
    }
}

impl TokenCounter for ModelTokenCounter {
    fn count(&self, text: &str) -> usize {
        match self.0.count_text(text) {
            Ok(Some(count)) => count,
            Err(_) => {
                tracing::warn!("offline text encoding failed; using generic estimate");
                GenericTokenEstimate.count(text)
            }
            Ok(None) => GenericTokenEstimate.count(text),
        }
    }

    fn source(&self) -> &'static str {
        // Even a matched text counter is not a full prompt measurement. Its
        // infallible trait may use the generic fallback on an encoder failure.
        if !self.0.has_encoder() {
            GenericTokenEstimate.source()
        } else {
            "model_text_estimate:generic_fallback_possible"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_zero() {
        assert_eq!(HeuristicTokenizer::new().count(""), 0);
    }

    #[test]
    fn nonempty_is_at_least_one() {
        assert_eq!(HeuristicTokenizer::new().count("a"), 1);
    }

    #[test]
    fn scales_with_length() {
        let t = HeuristicTokenizer::new();
        let short = t.count("hello world");
        let long = t.count(&"hello world ".repeat(100));
        assert!(long > short);
    }

    #[test]
    fn word_count_floor() {
        let t = HeuristicTokenizer::new();
        // Many short words: word count dominates the char/4 estimate.
        let text = "a a a a a a a a";
        assert!(t.count(text) >= 8);
    }

    #[test]
    fn cjk_text_is_not_undercounted_by_char4() {
        let t = HeuristicTokenizer::new();
        // 60 CJK chars: ~one token each (50 by the 5/6 weighting), while the
        // legacy chars/4 formula would have claimed 15.
        let text = "中".repeat(60);
        assert_eq!(t.count(&text), 50);
        // Mixed script: Latin part scales by chars/4, CJK part by 5/6.
        let mixed = format!("{}{}", "a".repeat(40), "中".repeat(12));
        assert_eq!(t.count(&mixed), 10 + 10);
        // English behaviour is unchanged.
        assert_eq!(t.count("hello world"), 3);
    }

    #[test]
    fn unknown_models_use_the_provider_neutral_estimate() {
        let counter = ModelTokenCounter::for_model("openai-gpt-4o");
        assert_eq!(counter.source(), "generic_mixed_script_estimate");
        assert_eq!(
            counter.count("中文 and code"),
            HeuristicTokenizer.count("中文 and code")
        );
    }
}
