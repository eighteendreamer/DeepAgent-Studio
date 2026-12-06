use super::*;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GitIdentity {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalGitIdentity {
    pub identity: GitIdentity,
    pub global: GitIdentity,
    pub target: String,
}

fn identity(config: &git2::Config) -> Result<GitIdentity> {
    let read = |key| match config.get_string(key) {
        Ok(value) => Ok(value),
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(String::new()),
        Err(e) => Err(CoreError::other(format!("读取 Git 身份失败：{e}"))),
    };
    Ok(GitIdentity {
        name: read("user.name")?,
        email: read("user.email")?,
    })
}

pub fn local_git_identity() -> Result<LocalGitIdentity> {
    let mut config = git2::Config::open_default().map_err(|e| CoreError::other(e.to_string()))?;
    let target = git2::Config::find_global()
        .or_else(|e| {
            if e.code() != git2::ErrorCode::NotFound {
                return Err(e);
            }
            git2::Config::find_xdg().or_else(|e| {
                if e.code() != git2::ErrorCode::NotFound {
                    return Err(e);
                }
                crate::data_root::home_dir()
                    .map(|p| p.join(".gitconfig"))
                    .ok_or_else(|| git2::Error::from_str("用户目录不可用"))
            })
        })
        .map_err(|e| CoreError::other(format!("查找用户 Git 配置失败：{e}")))?;
    let global = if target.is_file() {
        identity(
            &config
                .open_global()
                .map_err(|e| CoreError::other(e.to_string()))?,
        )?
    } else {
        GitIdentity::default()
    };
    Ok(LocalGitIdentity {
        identity: identity(&config)?,
        global,
        target: target.to_string_lossy().into(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct GitPreferences {
    pub branch_prefix: String,
    pub confirm_before_push: bool,
    pub batch_stage_all: bool,
    pub commit_instructions: String,
    pub identity: GitIdentity,
}

impl Default for GitPreferences {
    fn default() -> Self {
        Self {
            branch_prefix: "deepagent/".into(),
            confirm_before_push: true,
            batch_stage_all: false,
            commit_instructions: String::new(),
            identity: GitIdentity::default(),
        }
    }
}

impl GitPreferences {
    pub(crate) fn load(db: &Database) -> Result<Option<Self>> {
        let document = DocumentStore::new(db).get(SETTINGS_COLLECTION, SETTINGS_ID)?;
        let stored = document
            .map(|doc| serde_json::from_str::<serde_json::Value>(&doc.body))
            .transpose()?;
        match stored.and_then(|value| value.get("git").cloned()) {
            Some(value) => serde_json::from_value(value).map_err(Into::into),
            None => Ok(None),
        }
    }

    fn validate(&mut self) -> Result<()> {
        self.branch_prefix = self.branch_prefix.trim().to_owned();
        if !self.branch_prefix.is_empty() && !self.branch_prefix.ends_with('/') {
            self.branch_prefix.push('/');
        }
        if self.branch_prefix.len() > 128
            || !git2::Branch::name_is_valid(&format!("{}validation", self.branch_prefix))
                .map_err(|e| CoreError::invalid(e.to_string()))?
        {
            return Err(CoreError::invalid("分支前缀无效"));
        }
        if self.commit_instructions.chars().count() > 4000 {
            return Err(CoreError::invalid("提交说明偏好最多 4000 个字符"));
        }
        self.identity.name = self.identity.name.trim().into();
        self.identity.email = self.identity.email.trim().into();
        if [&self.identity.name, &self.identity.email]
            .iter()
            .any(|s| s.len() > 256 || s.contains(['\n', '\r', '\0']))
        {
            return Err(CoreError::invalid("Git 身份无效"));
        }
        Ok(())
    }
}

impl SettingsService {
    pub fn stored_git_preferences(&self) -> Result<Option<GitPreferences>> {
        GitPreferences::load(&self.db)
    }
    pub fn git_preferences(&self) -> Result<GitPreferences> {
        Ok(self.stored_git_preferences()?.unwrap_or_default())
    }

    pub fn save_git_preferences(&self, mut preferences: GitPreferences) -> Result<GitPreferences> {
        preferences.validate()?;
        self.update_settings(|settings| {
            settings.git = Some(preferences.clone());
            Ok(())
        })
        .map(|s| s.git.unwrap_or_default())
    }

    /// Explicit UI action only. The supplied preview is a compare guard, never
    /// an arbitrary write target. Tokens are deliberately absent from this DTO.
    pub fn sync_git_identity(
        &self,
        expected: LocalGitIdentity,
        desired: GitIdentity,
    ) -> Result<()> {
        let current = local_git_identity()?;
        if current != expected {
            return Err(CoreError::invalid("本机 Git 配置已改变，请重新预览"));
        }
        let prefs = self.git_preferences()?;
        if prefs.identity != desired {
            return Err(CoreError::invalid("应用 Git 身份已改变，请重新预览"));
        }
        if prefs.identity.name.is_empty() || prefs.identity.email.is_empty() {
            return Err(CoreError::invalid("请先保存 Git 用户名称和邮箱"));
        }
        write_identity(std::path::Path::new(&current.target), &prefs.identity)
    }
}

fn write_identity(target: &std::path::Path, identity: &GitIdentity) -> Result<()> {
    if !target.exists() {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(|e| CoreError::other(format!("创建用户 Git 配置失败：{e}")))?;
    }
    let mut config = git2::Config::open(target).map_err(|e| CoreError::other(e.to_string()))?;
    config
        .set_str("user.name", &identity.name)
        .map_err(|e| CoreError::other(format!("写入 Git 用户名称失败：{e}")))?;
    config
        .set_str("user.email", &identity.email)
        .map_err(|e| CoreError::other(format!("名称已同步，但写入邮箱失败：{e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_sync_preserves_other_config_and_works_without_git_process() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("gitconfig");
        let author = GitIdentity {
            name: "Example".into(),
            email: "example@example.invalid".into(),
        };
        write_identity(&path, &author).unwrap();
        let mut config = git2::Config::open(&path).unwrap();
        config
            .set_str("credential.helper", "existing-helper")
            .unwrap();
        drop(config);
        write_identity(&path, &author).unwrap();
        let config = git2::Config::open(&path).unwrap();
        assert_eq!(identity(&config).unwrap(), author);
        assert_eq!(
            config.get_string("credential.helper").unwrap(),
            "existing-helper"
        );
        assert!(!std::fs::read_to_string(path).unwrap().contains("token"));
    }
    #[test]
    fn git_preferences_reopen_and_reject_invalid_prefix_without_losing_other_settings() {
        let temp = tempfile::tempdir().unwrap();
        let open = || {
            SettingsService::new(
                Arc::new(Database::open(temp.path().join("app.db")).unwrap()),
                Arc::new(deepagent_models::transport::MockTransport::default()),
                Arc::new(crate::secret_store::MemorySecretStore::new()),
            )
        };
        let service = open();
        service
            .set_terminal_shell(TerminalShell::CommandPrompt)
            .unwrap();
        let mut preferences = service.git_preferences().unwrap();
        preferences.branch_prefix = "team".into();
        preferences.identity = GitIdentity {
            name: "Fixture".into(),
            email: "fixture@example.invalid".into(),
        };
        let saved = service.save_git_preferences(preferences).unwrap();
        assert_eq!(saved.branch_prefix, "team/");
        drop(service);
        let service = open();
        assert_eq!(service.git_preferences().unwrap(), saved);
        let mut invalid = saved.clone();
        invalid.branch_prefix = "bad../".into();
        assert!(service.save_git_preferences(invalid).is_err());
        assert_eq!(service.git_preferences().unwrap(), saved);
        assert_eq!(
            service.load().unwrap().unwrap().terminal_shell,
            TerminalShell::CommandPrompt
        );
    }
}
