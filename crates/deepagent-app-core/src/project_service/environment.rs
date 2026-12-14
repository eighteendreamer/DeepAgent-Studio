//! Local design: editable environment definitions, stored in the existing document store.
//! Definitions are inert data: saving never executes scripts or grants workspace trust.
use super::ProjectService;
use deepagent_core::{
    clock::{Clock, SystemClock},
    error::{CoreError, Result},
};
use deepagent_persistence::document_store::{DocumentBodyChange, DocumentStore};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const COLLECTION: &str = "project_environments";
const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentScripts {
    pub default: String,
    pub macos: String,
    pub linux: String,
    pub windows: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionIcon {
    #[default]
    Tool,
    Run,
    Debug,
    Test,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionPlatform {
    #[default]
    All,
    Macos,
    Linux,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentAction {
    pub id: String,
    pub name: String,
    pub script: String,
    #[serde(default)]
    pub icon: ActionIcon,
    #[serde(default)]
    pub platform: ActionPlatform,
}
impl EnvironmentAction {
    pub fn new(name: String, script: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            script,
            icon: ActionIcon::default(),
            platform: ActionPlatform::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectEnvironment {
    pub name: String,
    pub setup: EnvironmentScripts,
    pub cleanup: EnvironmentScripts,
    pub actions: Vec<EnvironmentAction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentSnapshot {
    /// Zero means no environment has been saved. Used for optimistic concurrency.
    pub revision: u64,
    pub value: Option<ProjectEnvironment>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    revision: u64,
    value: ProjectEnvironment,
}

fn decode(body: &str) -> Result<Document> {
    let document: Document = serde_json::from_str(body)
        .map_err(|e| CoreError::Persistence(format!("读取项目环境配置失败：{e}")))?;
    if document.version != 1 || document.revision == 0 {
        return Err(CoreError::invalid("不支持的项目环境配置版本"));
    }
    Ok(document)
}

fn validate(value: &mut ProjectEnvironment) -> Result<()> {
    value.name = value.name.trim().to_owned();
    if value.name.is_empty() || value.name.chars().count() > 100 {
        return Err(CoreError::invalid("环境名称须为1至100个字符"));
    }
    if value.actions.len() > 64 {
        return Err(CoreError::invalid("自定义操作最多64项"));
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for action in &mut value.actions {
        action.name = action.name.trim().to_owned();
        if action.id.is_empty() || action.id.len() > 100 || !ids.insert(action.id.clone()) {
            return Err(CoreError::invalid("自定义操作标识为空或重复"));
        }
        if action.name.is_empty()
            || action.name.chars().count() > 100
            || !names.insert(action.name.to_lowercase())
        {
            return Err(CoreError::invalid("操作名称须为1至100个字符且不能重复"));
        }
        if action.script.trim().is_empty() || action.script.contains('\0') {
            return Err(CoreError::invalid("自定义操作脚本不能为空或包含空字符"));
        }
    }
    for script in [&value.setup, &value.cleanup] {
        if [
            &script.default,
            &script.macos,
            &script.linux,
            &script.windows,
        ]
        .iter()
        .any(|text| text.contains('\0'))
        {
            return Err(CoreError::invalid("环境脚本不能包含空字符"));
        }
    }
    Ok(())
}

impl ProjectService {
    pub fn environment(&self, project: &str) -> Result<EnvironmentSnapshot> {
        if !self.registered_paths()?.contains(project) {
            return Err(CoreError::not_found("项目未注册或已关闭"));
        }
        let store = DocumentStore::new(&self.db);
        match store.get_body_bounded(COLLECTION, project, MAX_BODY_BYTES)? {
            Some(body) => {
                let doc = decode(&body)?;
                Ok(EnvironmentSnapshot {
                    revision: doc.revision,
                    value: Some(doc.value),
                })
            }
            None => Ok(EnvironmentSnapshot::default()),
        }
    }

    /// Save only against the version displayed by the editor. Concurrent hosts cannot overwrite it.
    pub fn save_environment(
        &self,
        project: &str,
        expected_revision: u64,
        mut value: ProjectEnvironment,
    ) -> Result<EnvironmentSnapshot> {
        if !self.registered_paths()?.contains(project) {
            return Err(CoreError::not_found("项目未注册或已关闭"));
        }
        validate(&mut value)?;
        let store = DocumentStore::new(&self.db);
        let before = store.get_body_bounded(COLLECTION, project, MAX_BODY_BYTES)?;
        let current = before
            .as_deref()
            .map(decode)
            .transpose()?
            .map_or(0, |d| d.revision);
        if current != expected_revision {
            return Err(CoreError::invalid(
                "环境配置已被其他窗口更新，请重新打开编辑；当前草稿已保留",
            ));
        }
        let revision = current
            .checked_add(1)
            .ok_or_else(|| CoreError::invalid("环境版本溢出"))?;
        let body = serde_json::to_string(&Document {
            version: 1,
            revision,
            value: value.clone(),
        })?;
        if body.len() > MAX_BODY_BYTES {
            return Err(CoreError::invalid("环境配置超过1 MiB存储上限"));
        }
        if !store.compare_exchange_bodies(
            &[DocumentBodyChange {
                collection: COLLECTION,
                id: project,
                expected: before.as_deref(),
                body: &body,
            }],
            SystemClock.now(),
        )? {
            return Err(CoreError::invalid(
                "环境配置已被其他窗口更新，请重新打开编辑；当前草稿已保留",
            ));
        }
        tracing::info!(
            revision,
            actions = value.actions.len(),
            "project environment definition saved"
        );
        Ok(EnvironmentSnapshot {
            revision,
            value: Some(value),
        })
    }
}
