//! Native shell orchestration over the same registry, marketplace and review as Tauri.
use super::{Result, Services};
use deepagent_app_core::{
    data_root::UserPaths, secret_store::SecretStore, ApiKeySource, MarketSearchData, ScanReport,
    SearchQuery, SkillDto, SkillsMpClientHandle, SkillsRoots, SkillsService, SortBy, TempSkillDir,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

#[path = "skills_zip.rs"]
mod archive;
// Persisted key name shared with the existing Tauri shell.
const KEYCHAIN_SKILLSMP_KEY_NAME: &str = "skillsmp_api_key";
pub struct NativeSkills {
    pub registry: Arc<Mutex<SkillsService>>,
    paths: UserPaths,
    builtin: PathBuf,
    workspace: Mutex<Option<String>>,
    market: Mutex<Option<Arc<SkillsMpClientHandle>>>,
    secrets: Arc<dyn SecretStore>,
}
impl NativeSkills {
    pub fn new(root: &Path, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        let paths = UserPaths::under(root);
        let builtin = builtin_root(root);
        let registry = SkillsService::open_v2(SkillsRoots {
            builtin: builtin.clone(),
            user: paths.skills_user.clone(),
            marketplace: paths.skills_marketplace.clone(),
            workspace: None,
        })
        .map_err(|e| format!("打开技能目录失败：{e}"))?
        .with_state_root(root);
        Ok(Self {
            registry: Arc::new(Mutex::new(registry)),
            paths,
            builtin,
            workspace: Mutex::new(None),
            market: Mutex::new(None),
            secrets,
        })
    }
    fn market(&self) -> Result<Arc<SkillsMpClientHandle>> {
        let mut slot = self.market.lock().map_err(|e| e.to_string())?;
        if slot.is_none() {
            let key = self
                .secrets
                .get(KEYCHAIN_SKILLSMP_KEY_NAME)
                .map_err(|e| e.to_string())?;
            *slot = Some(Arc::new(SkillsMpClientHandle::new(key)));
        }
        Ok(slot.as_ref().expect("initialized SkillsMP client").clone())
    }
    /// Never return the secret value to the view.
    pub fn key_source(&self) -> Result<ApiKeySource> {
        Ok(self.market()?.source())
    }
    pub fn save_key(&self, value: Option<String>) -> Result<()> {
        let client = self.market()?;
        match value {
            Some(key) => {
                let key = key.trim();
                if key.is_empty() {
                    return Err("API Key 不能为空".into());
                }
                self.secrets
                    .set(KEYCHAIN_SKILLSMP_KEY_NAME, key)
                    .map_err(|e| e.to_string())?;
                client.set_user_key(Some(key.into()));
            }
            None => {
                self.secrets
                    .delete(KEYCHAIN_SKILLSMP_KEY_NAME)
                    .map_err(|e| e.to_string())?;
                client.set_user_key(None);
            }
        }
        Ok(())
    }
    pub fn search(&self, s: &Services, q: String, page: u32) -> Result<MarketSearchData> {
        let client = self.market()?.with_client(Clone::clone);
        s.async_runtime
            .block_on(client.search(&SearchQuery {
                q,
                page: Some(page),
                limit: Some(24),
                sort_by: Some(SortBy::Stars),
                ..Default::default()
            }))
            .map_err(|e| e.to_string())
    }
    pub fn test_key(&self, s: &Services) -> Result<String> {
        let client = self.market()?.with_client(Clone::clone);
        s.async_runtime
            .block_on(client.search(&SearchQuery {
                q: "test".into(),
                limit: Some(1),
                ..Default::default()
            }))
            .map_err(|e| e.to_string())?;
        Ok(client
            .last_daily_remaining()
            .map(|n| format!("连接成功，今日剩余 {n} 次"))
            .unwrap_or_else(|| "连接成功".into()))
    }
    pub fn scan_market(&self, s: &Services, url: &str) -> Result<Prepared> {
        let client = self.market()?.with_client(Clone::clone);
        let locator =
            deepagent_app_core::SkillsMpClient::parse_github_url(url).map_err(|e| e.to_string())?;
        let temp = s
            .async_runtime
            .block_on(client.download_skill_to_temp(&locator))
            .map_err(|e| e.to_string())?;
        let report = deepagent_app_core::scan_dir(&temp.root).map_err(|e| e.to_string())?;
        Ok(Prepared {
            root: temp.root.clone(),
            report,
            created: Instant::now(),
            _owner: Owner::Market(temp),
        })
    }
}
fn builtin_root(root: &Path) -> PathBuf {
    #[cfg(not(test))]
    {
        let bundle = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("resources")));
        if let Some(bundle) = bundle.filter(|p| p.join("skills").is_dir()) {
            return deepagent_app_core::builtin_resources::locate_builtin_skills_dir(&bundle);
        }
        if cfg!(debug_assertions) {
            for ancestor in Path::new(env!("CARGO_MANIFEST_DIR")).ancestors() {
                let candidate = ancestor.join("apps/desktop/src-tauri/resources/skills");
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    root.join("resources/skills")
}
/// The dialog owns the prepared package. Dropping it (including stale async
/// completions or cancellation) cleans disk; no second global pending registry.
pub struct Prepared {
    pub root: PathBuf,
    pub report: ScanReport,
    created: Instant,
    _owner: Owner,
}
#[allow(dead_code)] // RAII owners intentionally only drop.
enum Owner {
    Market(TempSkillDir),
    Zip(tempfile::TempDir),
}
pub fn scan_zip(path: &Path) -> Result<Prepared> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
    {
        return Err("请选择 ZIP 技能包".into());
    }
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = archive::extract(path, temp.path()).map_err(|e| format!("解压技能包失败：{e}"))?;
    let report = deepagent_app_core::scan_dir(&root).map_err(|e| e.to_string())?;
    Ok(Prepared {
        root,
        report,
        created: Instant::now(),
        _owner: Owner::Zip(temp),
    })
}
pub fn list(s: &Services, reload: bool) -> Result<Vec<SkillDto>> {
    let project = s.ext.projects.active().map_err(|e| e.to_string())?;
    let plugin_roots = s
        .ext
        .plugins()?
        .runtime_projection()
        .map_err(|e| e.to_string())?
        .skill_roots;
    let mut active = s.skills.workspace.lock().map_err(|e| e.to_string())?;
    let mut svc = s.skills.registry.lock().map_err(|e| e.to_string())?;
    let changed = *active != project;
    if changed {
        *svc = SkillsService::open_v2(SkillsRoots {
            builtin: s.skills.builtin.clone(),
            user: s.skills.paths.skills_user.clone(),
            marketplace: s.skills.paths.skills_marketplace.clone(),
            workspace: project
                .as_ref()
                .map(|p| Path::new(p).join(".deepagent/skills")),
        })
        .map_err(|e| e.to_string())?
        .with_state_root(&s.skills.paths.root);
        *active = project;
    }
    let plugins_changed = svc
        .sync_plugin_roots(plugin_roots)
        .map_err(|e| e.to_string())?;
    if reload {
        svc.reload().map_err(|e| e.to_string())?;
    }
    if reload || changed || plugins_changed {
        s.chat.reset_all_sent_skills();
    }
    Ok(svc.list())
}
pub fn activate(s: &Services, id: &str) -> Result<String> {
    s.skills
        .registry
        .lock()
        .map_err(|e| e.to_string())?
        .activate(id)
        .map(|v| v.body)
        .ok_or_else(|| "技能已不存在，请刷新列表".into())
}
pub fn install(s: &Services, package: &Prepared) -> Result<SkillDto> {
    if package.created.elapsed().as_secs() > 1800 {
        return Err("预览已过期，请重新下载".into());
    }
    let dto = s
        .skills
        .registry
        .lock()
        .map_err(|e| e.to_string())?
        .install_from_temp(&package.root)
        .map_err(|e| e.to_string())?;
    s.chat.reset_all_sent_skills();
    Ok(dto)
}
pub fn uninstall(s: &Services, id: &str) -> Result<()> {
    s.skills
        .registry
        .lock()
        .map_err(|e| e.to_string())?
        .uninstall(id)
        .map_err(|e| e.to_string())?;
    s.chat.reset_all_sent_skills();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn archive(path: &Path, entries: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    #[test]
    fn prepared_zip_installs_into_shared_registry_and_drop_removes_staging() {
        let root = tempfile::tempdir().unwrap();
        let mut s = Services::open().unwrap();
        s.skills = NativeSkills::new(
            root.path(),
            Arc::new(deepagent_app_core::MemorySecretStore::new()),
        )
        .unwrap();
        let zip = root.path().join("skill.zip");
        archive(
            &zip,
            &[(
                "fixture/SKILL.md",
                "---\nname: fixture\ndescription: fixture trigger\n---\n# Real body\nhello",
            )],
        );
        let prepared = scan_zip(&zip).unwrap();
        let staging = prepared.root.clone();
        assert_eq!(prepared.report.files.len(), 1);
        assert!(
            s.skills.registry.lock().unwrap().list().is_empty(),
            "scan must not install"
        );
        install(&s, &prepared).unwrap();
        assert!(activate(&s, "fixture").unwrap().contains("Real body"));
        assert_eq!(
            s.skills.registry.lock().unwrap().list()[0].origin,
            "installed"
        );
        drop(prepared);
        assert!(!staging.exists());
        assert!(
            activate(&s, "fixture").is_ok(),
            "installed copy outlives staging"
        );
        uninstall(&s, "fixture").unwrap();
        assert!(activate(&s, "fixture").is_err());
    }
    #[test]
    fn malformed_zip_never_escapes_or_registers_a_skill() {
        let root = tempfile::tempdir().unwrap();
        let zip = root.path().join("bad.zip");
        archive(&zip, &[("../escape.md", "invalid")]);
        assert!(scan_zip(&zip).err().unwrap().contains("越界"));
        assert!(!root.path().join("escape.md").exists());
        archive(&zip, &[("fixture/README.md", "no SKILL.md")]);
        assert!(scan_zip(&zip).is_err());
    }
    #[test]
    fn custom_key_reuses_existing_secret_name_and_can_be_cleared_without_exposure() {
        let root = tempfile::tempdir().unwrap();
        let secrets = Arc::new(deepagent_app_core::MemorySecretStore::new());
        let skills = NativeSkills::new(root.path(), secrets.clone()).unwrap();
        assert!(skills.save_key(Some("  ".into())).is_err());
        skills
            .save_key(Some(" fixture-not-a-real-key ".into()))
            .unwrap();
        assert_eq!(skills.key_source().unwrap(), ApiKeySource::User);
        assert_eq!(
            secrets.get("skillsmp_api_key").unwrap().as_deref(),
            Some("fixture-not-a-real-key")
        );
        skills.save_key(None).unwrap();
        assert!(secrets.get("skillsmp_api_key").unwrap().is_none());
        assert_ne!(skills.key_source().unwrap(), ApiKeySource::User);
    }
    #[test]
    fn workspace_switch_replaces_projection_and_builtin_uninstall_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let builtin = root.path().join("resources/skills/builtin");
        std::fs::create_dir_all(&builtin).unwrap();
        std::fs::write(
            builtin.join("SKILL.md"),
            "---\nname: builtin\ndescription: protected\n---\nBuiltin body",
        )
        .unwrap();
        let mut s = Services::open().unwrap();
        s.skills = NativeSkills::new(
            root.path(),
            Arc::new(deepagent_app_core::MemorySecretStore::new()),
        )
        .unwrap();
        assert!(uninstall(&s, "builtin").is_err());
        for id in ["first", "second"] {
            let project = root.path().join(id);
            let skill = project.join(".deepagent/skills").join(id);
            std::fs::create_dir_all(&skill).unwrap();
            std::fs::write(
                skill.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: project skill\n---\n{id}"),
            )
            .unwrap();
            let path = project.to_str().unwrap();
            s.ext.projects.add_project(path).unwrap();
            s.ext.projects.set_active(path).unwrap();
            let items = list(&s, false).unwrap();
            assert!(items.iter().any(|s| s.id == id && s.origin == "workspace"));
            assert_eq!(items.iter().filter(|s| s.origin == "workspace").count(), 1);
            assert!(activate(&s, "builtin").is_ok());
        }
    }
}
