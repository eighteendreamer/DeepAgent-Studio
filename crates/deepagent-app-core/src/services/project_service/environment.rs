//! Local design: one inert environment.toml per registered project.
//! Definitions are inert data: saving never executes scripts or grants workspace trust.
use super::ProjectService;
use deepagent_core::{
    clock::{Clock, SystemClock},
    error::{CoreError, Result},
};
use deepagent_persistence::document_store::{DocumentBodyChange, DocumentStore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::Path,
};

const FILE: &str = "environment.toml";
// Keep revision tokens exactly representable by JavaScript, separate from legacy counters.
const FILE_BIT: u64 = 1 << 52;
const COLLECTION: &str = "project_environments";
const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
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
    #[serde(default)]
    pub actions: Vec<EnvironmentAction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentSnapshot {
    /// Zero means no environment has been saved. Used for optimistic concurrency.
    pub revision: u64,
    pub value: Option<ProjectEnvironment>,
    pub legacy: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    migrated: bool,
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

fn io_error(error: std::io::Error) -> CoreError {
    CoreError::Persistence(format!("访问 environment.toml 失败：{error}"))
}

fn file_revision(body: &[u8]) -> u64 {
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&Sha256::digest(body)[..8]);
    FILE_BIT | (u64::from_le_bytes(bytes) & (FILE_BIT - 1))
}

fn read_file(path: &Path) -> Result<Option<EnvironmentSnapshot>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(e)),
    };
    if !meta.is_file() || meta.is_symlink() {
        return Err(CoreError::invalid("environment.toml 必须是普通文件"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(CoreError::invalid("environment.toml 不能是重解析点"));
        }
    }
    let mut body = String::new();
    fs::File::open(path)
        .map_err(io_error)?
        .take((MAX_BODY_BYTES + 1) as u64)
        .read_to_string(&mut body)
        .map_err(io_error)?;
    if body.len() > MAX_BODY_BYTES {
        return Err(CoreError::invalid("环境配置超过1 MiB存储上限"));
    }
    let mut value: ProjectEnvironment = toml::from_str(&body).map_err(|e| {
        let offset = e.span().map_or(0, |s| s.start);
        let line = body.bytes().take(offset).filter(|b| *b == b'\n').count() + 1;
        CoreError::invalid(format!("environment.toml 第 {line} 行格式无效，请检查配置"))
    })?;
    validate(&mut value)?;
    Ok(Some(EnvironmentSnapshot {
        revision: file_revision(body.as_bytes()),
        value: Some(value),
        legacy: false,
    }))
}

#[derive(Serialize)]
pub struct EnvironmentSummary {
    pub path: String,
    pub owner: Option<String>,
    pub name: Option<String>,
    pub legacy: bool,
    pub error: Option<String>,
}

fn repository_owner(path: &Path) -> Option<String> {
    use deepagent_workspace::git_sdk::{network::display_endpoint, GitRepository};
    let repo = GitRepository::discover(path).ok()??;
    let origin = repo
        .connection_config()
        .ok()?
        .remotes
        .into_iter()
        .find(|r| r.name == "origin")?;
    let url = display_endpoint(&origin.fetch_url);
    let remote = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("ssh://"))
        .and_then(|u| u.split_once('/'))
        .or_else(|| url.strip_prefix("git@")?.split_once(':'))?;
    let (owner, _) = remote.1.trim_end_matches('/').rsplit_once('/')?;
    (!owner.is_empty()
        && owner
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./".contains(c)))
    .then(|| owner.to_owned())
}

impl ProjectService {
    pub fn environment_summaries(&self) -> Result<Vec<EnvironmentSummary>> {
        Ok(self
            .registered_paths()?
            .into_iter()
            .filter(|p| Path::new(p).is_absolute())
            .map(|path| {
                let root = Path::new(&path);
                let owner = repository_owner(root);
                let result = self.read_environment(&path, &root.join(FILE));
                let legacy = result.as_ref().is_ok_and(|snapshot| snapshot.legacy);
                let error = result.as_ref().err().map(ToString::to_string);
                let name = result.ok().and_then(|s| s.value).map(|v| v.name);
                EnvironmentSummary {
                    path,
                    owner,
                    name,
                    legacy,
                    error,
                }
            })
            .collect())
    }

    fn project_root(&self, project: &str) -> Result<std::path::PathBuf> {
        if !self.registered_paths()?.contains(project) || !Path::new(project).is_absolute() {
            return Err(CoreError::not_found("项目未注册或已关闭"));
        }
        Path::new(project).canonicalize().map_err(io_error)
    }

    fn read_environment(&self, project: &str, path: &Path) -> Result<EnvironmentSnapshot> {
        if let Some(snapshot) = read_file(path)? {
            return Ok(snapshot);
        }
        let store = DocumentStore::new(&self.db);
        if let Some(body) = store.get_body_bounded(COLLECTION, project, MAX_BODY_BYTES)? {
            let doc = decode(&body)?;
            if !doc.migrated {
                return Ok(EnvironmentSnapshot {
                    revision: doc.revision,
                    value: Some(doc.value),
                    legacy: true,
                });
            }
        }
        Ok(EnvironmentSnapshot::default())
    }

    pub fn environment(&self, project: &str) -> Result<EnvironmentSnapshot> {
        let root = self.project_root(project)?;
        self.read_environment(project, &root.join(FILE))
    }

    pub fn save_environment(
        &self,
        project: &str,
        expected_revision: u64,
        mut value: ProjectEnvironment,
    ) -> Result<EnvironmentSnapshot> {
        let root = self.project_root(project)?;
        let path = root.join(FILE);
        validate(&mut value)?;
        let body = toml::to_string_pretty(&value)
            .map_err(|e| CoreError::Persistence(format!("生成 environment.toml 失败：{e}")))?;
        if body.len() > MAX_BODY_BYTES {
            return Err(CoreError::invalid("环境配置超过1 MiB存储上限"));
        }

        // A create-new sibling doubles as a cross-process writer lock and atomic staging file.
        let mut temp = tempfile::Builder::new()
            .prefix(".environment.toml.lock")
            .rand_bytes(0)
            .tempfile_in(&root)
            .map_err(io_error)?;
        temp.write_all(body.as_bytes()).map_err(io_error)?;
        temp.as_file().sync_all().map_err(io_error)?;
        let current = self.read_environment(project, &path)?;
        if current.revision != expected_revision {
            return Err(CoreError::invalid(
                "环境配置已被其他窗口或外部编辑器更新，请重新打开编辑；当前草稿已保留",
            ));
        }
        if current.revision == 0 || current.legacy {
            temp.persist_noclobber(&path)
        } else {
            temp.persist(&path)
        }
        .map_err(|e| io_error(e.error))?;
        if current.legacy {
            self.mark_migrated(project, current.revision)?;
        }
        let revision = file_revision(body.as_bytes());
        tracing::info!(
            revision,
            actions = value.actions.len(),
            "project environment file saved"
        );
        Ok(EnvironmentSnapshot {
            revision,
            value: Some(value),
            legacy: false,
        })
    }

    // Retain the original database definition as a backup, never resurrect it after file removal.
    fn mark_migrated(&self, project: &str, revision: u64) -> Result<()> {
        let store = DocumentStore::new(&self.db);
        if let Some(before) = store.get_body_bounded(COLLECTION, project, MAX_BODY_BYTES)? {
            let mut doc = decode(&before)?;
            doc.migrated = true;
            let body = serde_json::to_string(&doc)?;
            if doc.revision != revision
                || !store.compare_exchange_bodies(
                    &[DocumentBodyChange {
                        collection: COLLECTION,
                        id: project,
                        expected: Some(&before),
                        body: &body,
                    }],
                    SystemClock.now(),
                )?
            {
                return Err(CoreError::invalid(
                    "文件已保存，但旧版环境配置发生变化，请重新打开",
                ));
            }
        }
        Ok(())
    }
}
