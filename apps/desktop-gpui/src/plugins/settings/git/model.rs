use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitPreferences {
    pub branch_prefix: String,
    pub confirm_before_push: bool,
    pub batch_stage_all: bool,
    pub commit_instructions: String,
}
impl Default for GitPreferences {
    fn default() -> Self {
        Self {
            branch_prefix: "codex/".into(),
            confirm_before_push: true,
            batch_stage_all: false,
            commit_instructions: String::new(),
        }
    }
}
pub fn normalize_prefix(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() || value.ends_with('/') {
        value.to_owned()
    } else {
        format!("{value}/")
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn prefix_matches_original_ui_contract() {
        for (input, expected) in [
            (" codex ", "codex/"),
            ("", ""),
            ("  ", ""),
            ("feature/", "feature/"),
        ] {
            assert_eq!(super::normalize_prefix(input), expected);
        }
    }
}
