use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUpBehavior {
    #[default]
    Queue,
    Guide,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ComposerSettings {
    pub revision: u64,
    pub long_text_protection: bool,
    pub follow_up_behavior: FollowUpBehavior,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposerSettingsPatch {
    pub long_text_protection: Option<bool>,
    pub follow_up_behavior: Option<FollowUpBehavior>,
}

impl SettingsService {
    pub fn composer_settings(&self) -> Result<ComposerSettings> {
        Ok(self.load()?.map(|s| s.composer).unwrap_or_default())
    }

    pub fn update_composer_settings(
        &self,
        patch: ComposerSettingsPatch,
    ) -> Result<ComposerSettings> {
        self.update_settings(|settings| {
            let mut next = settings.composer.clone();
            if let Some(value) = patch.long_text_protection {
                next.long_text_protection = value;
            }
            if let Some(value) = patch.follow_up_behavior {
                next.follow_up_behavior = value;
            }
            if next != settings.composer {
                next.revision = next
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| CoreError::invalid("composer settings revision exhausted"))?;
            }
            settings.composer = next;
            Ok(())
        })
        .map(|s| s.composer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::MemorySecretStore;
    use deepagent_models::transport::MockTransport;

    #[test]
    fn composer_preferences_survive_reopening_and_preserve_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.sqlite");
        let open = || {
            SettingsService::new(
                Arc::new(Database::open(&path).unwrap()),
                Arc::new(MockTransport::default()),
                Arc::new(MemorySecretStore::new()),
            )
        };
        let first = open();
        assert_eq!(
            first.composer_settings().unwrap(),
            ComposerSettings::default()
        );
        first
            .set_terminal_shell(TerminalShell::CommandPrompt)
            .unwrap();
        let saved = first
            .update_composer_settings(ComposerSettingsPatch {
                long_text_protection: Some(true),
                follow_up_behavior: Some(FollowUpBehavior::Guide),
            })
            .unwrap();
        drop(first);
        let second = open();
        assert_eq!(second.composer_settings().unwrap(), saved);
        second
            .update_composer_settings(ComposerSettingsPatch {
                long_text_protection: Some(false),
                ..Default::default()
            })
            .unwrap();
        let next = second.composer_settings().unwrap();
        assert_eq!(next.follow_up_behavior, FollowUpBehavior::Guide);
        assert!(!next.long_text_protection);
        assert_eq!(next.revision, saved.revision + 1);
        assert_eq!(
            second.terminal_shell().unwrap(),
            TerminalShell::CommandPrompt
        );
    }
}
