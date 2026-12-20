//! Local compatibility presets. Only the resolved catalog identity can select
//! one. Endpoint, connection label and bare request aliases never participate.
use super::ThinkingFormat;
use crate::WireMode;

#[derive(Debug, Clone, Copy, Default)]
pub struct CatalogThinking {
    pub format: ThinkingFormat,
    pub allow_disable: bool,
}

impl CatalogThinking {
    /// Only a Messages preset maps catalog options to a thinking shape.
    /// Keep the preset for ambiguous (both) or missing declarations.
    pub fn with_declared_options(mut self, effort: bool, budget: bool) -> Self {
        use ThinkingFormat::{Adaptive, Budget};
        if matches!(self.format, Adaptive | Budget) {
            self.format = match (effort, budget) {
                (true, false) => Adaptive,
                (false, true) => Budget,
                _ => self.format,
            };
        }
        self
    }

    pub fn resolve(vendor: &str, model: &str, mode: WireMode) -> Self {
        if mode != WireMode::Messages || !vendor.eq_ignore_ascii_case("anthropic") {
            return Self::default();
        }
        let normalized = model.to_ascii_lowercase().replace('.', "-");
        let (family, version) = normalized
            .strip_prefix("claude-")
            .and_then(|name| name.split_once('-'))
            .map(|(family, rest)| {
                let mut parts = rest.split('-');
                let mut part = || {
                    parts
                        .next()
                        .and_then(|s| s.parse::<u16>().ok())
                        .unwrap_or(0)
                };
                (family, (part(), part()))
            })
            .unwrap_or_default();
        let adaptive = match family {
            "opus" => version >= (4, 6),
            "sonnet" => version == (4, 6) || version >= (5, 0),
            "haiku" => version >= (5, 0),
            _ => false,
        };
        let allow_disable = match family {
            "opus" | "sonnet" => version < (5, 5),
            "fable" | "mythos" => false,
            _ => true,
        };
        Self {
            format: if adaptive {
                ThinkingFormat::Adaptive
            } else {
                ThinkingFormat::Budget
            },
            allow_disable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p4_catalog_thinking_requires_both_vendor_and_protocol() {
        let id = "claude-opus-5-5";
        for (vendor, mode) in [
            ("unknown", WireMode::Messages),
            ("anthropic", WireMode::Responses),
            ("anthropic", WireMode::ChatCompletions),
        ] {
            assert_eq!(
                CatalogThinking::resolve(vendor, id, mode)
                    .with_declared_options(true, false)
                    .format,
                ThinkingFormat::EffortOnly
            );
        }
        let resolve = |id| CatalogThinking::resolve("anthropic", id, WireMode::Messages);
        assert_eq!(resolve(id).format, ThinkingFormat::Adaptive);
        assert_eq!(
            resolve(id).with_declared_options(false, true).format,
            ThinkingFormat::Budget
        );
        let legacy = resolve("claude-opus-4-5");
        assert_eq!(
            legacy.with_declared_options(true, true).format,
            ThinkingFormat::Budget
        );
        assert_eq!(
            legacy.with_declared_options(true, false).format,
            ThinkingFormat::Adaptive
        );
        assert!(!resolve(id).allow_disable);
        assert!(resolve("claude-sonnet-4-5-20250929").allow_disable);
        assert_eq!(
            resolve("claude-sonnet-4-5-20250929").format,
            ThinkingFormat::Budget
        );
        assert_eq!(
            resolve("claude-sonnet-4.6").format,
            ThinkingFormat::Adaptive
        );
    }
}
