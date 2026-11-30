//! Native host adapter over the same AppCore services used by Tauri.
//! No command-name emulation, second store, agent runtime or credential cache.
use std::sync::{Arc, Mutex};

use deepagent_app_core::{secret_store::*, ArchiveService, SettingsService};
use deepagent_models::ReqwestTransport;
use deepagent_persistence::Database;
use gpui_kit::{Context, Global, Window};
pub mod approvals;
mod archive;
pub mod automation;
pub mod connections;
pub mod environment;
mod extensions;
pub mod file_ops;
pub mod files;
pub mod forwarding;
pub mod hooks;
pub mod knowledge;
pub mod mcp;
pub mod plugins;
mod preferences;
pub mod resources;
#[cfg(test)]
mod settings_tests;
pub mod skills;
pub mod terminal;
pub mod terminal_layout;

pub type Result<T> = std::result::Result<T, String>;

pub struct Services {
    pub settings: Arc<SettingsService>,
    pub archives: ArchiveService,
    pub costs: Arc<deepagent_app_core::CostService>,
    pub knowledge: Arc<deepagent_app_core::KnowledgeService>,
    pub trust: deepagent_app_core::TrustService,
    pub session_state: deepagent_app_core::session_state_service::SessionStateService,
    pub models: deepagent_app_core::harness_model_service::HarnessModelService,
    pub chat: Arc<deepagent_app_core::ChatService>,
    pub automation: automation::Lifecycle,
    pub skills: skills::NativeSkills,
    pub async_runtime: tokio::runtime::Runtime,
    pub ext: extensions::Extensions,
    pub(super) db: Arc<Database>,
}

impl Services {
    fn open() -> Result<Self> {
        #[cfg(test)]
        let (db, secrets): (Arc<Database>, Arc<dyn SecretStore>) = (
            Arc::new(Database::open_in_memory().map_err(|e| e.to_string())?),
            Arc::new(MemorySecretStore::new()),
        );
        #[cfg(not(test))]
        let (db, secrets): (Arc<Database>, Arc<dyn SecretStore>) = {
            let path = deepagent_app_core::data_root::resolve_database_path()
                .map_err(|e| format!("解析共享数据库路径失败：{e}"))?;
            let db =
                Arc::new(Database::open(path).map_err(|e| format!("打开共享数据库失败：{e}"))?);
            let secrets = Arc::new(SqliteSecretStore::new(
                db.clone(),
                Arc::new(KeychainStore::new(KEYCHAIN_SERVICE)),
            ));
            (db, secrets)
        };
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(ReqwestTransport::new()),
            secrets.clone(),
        ));
        let projects = Arc::new(deepagent_app_core::ProjectService::new(db.clone()));
        let costs = Arc::new(deepagent_app_core::CostService::from_settings(
            db.clone(),
            settings.clone(),
        ));
        let skills = skills::NativeSkills::new(db.data_root(), secrets.clone())?;
        let skill_registry = skills.registry.clone();
        let ext = extensions::Extensions::new(db.clone(), secrets.clone(), projects.clone())?;
        #[cfg(test)]
        let workspace_root = db.data_root().to_owned();
        #[cfg(not(test))]
        let workspace_root =
            std::env::current_dir().map_err(|e| format!("读取原自动化工作目录失败：{e}"))?;
        let knowledge = Arc::new(
            deepagent_app_core::KnowledgeService::open(&workspace_root, db.data_root())
                .map_err(|e| format!("打开共享知识库失败：{e}"))?,
        );
        knowledge.attach_personalization(settings.clone());
        let chat = Arc::new(
            deepagent_app_core::ChatService::new(
                db.clone(),
                settings.clone(),
                Arc::new(ReqwestTransport::default()),
                &workspace_root,
            )
            .with_projects(projects)
            .with_cost(costs.clone())
            .with_knowledge(knowledge.clone())
            .with_skills(skill_registry)
            .with_mcp(ext.mcp.clone())
            .with_plugins(ext.plugins()?),
        );
        let async_runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("异步服务初始化失败：{e}"))?;
        let (chat, automation) =
            automation::Lifecycle::attach(chat, &workspace_root, &async_runtime, !cfg!(test));
        // Reuse the shared observer and readiness publisher. Tests never start
        // plugin processes, connect MCP, or inspect the user's plugin trees.
        #[cfg(not(test))]
        {
            let _enter = async_runtime.enter();
            let revision = ext.plugin_revision.clone();
            chat.start_plugin_preparation(Arc::new(move || {
                revision.fetch_add(1, std::sync::atomic::Ordering::Release);
            }));
        }
        Ok(Self {
            ext,
            models: deepagent_app_core::harness_model_service::HarnessModelService::new(
                db.clone(),
                secrets,
                Arc::new(ReqwestTransport::default()),
            ),
            chat,
            automation,
            skills,
            async_runtime,
            costs,
            knowledge,
            trust: deepagent_app_core::TrustService::new(db.clone()),
            session_state: deepagent_app_core::session_state_service::SessionStateService::new(
                db.clone(),
            ),
            settings,
            archives: ArchiveService::new(db.clone()),
            db,
        })
    }

    pub fn reset_memories(&self) -> Result<usize> {
        self.knowledge
            .reset_conversation_memories()
            .map_err(|e| e.to_string())
    }
}

/// Forward a service's events to the native UI without blocking its event loop.
/// The channel is also the lifetime boundary: an undeliverable approval is denied.
pub fn stream<V: 'static, E: Send + 'static, T: Send + 'static>(
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(&Services, async_channel::Sender<E>) -> Result<T> + Send + 'static,
    event: impl Fn(&mut V, E, &mut Window, &mut Context<V>) + 'static,
    apply: impl FnOnce(&mut V, Result<T>, &mut Window, &mut Context<V>) + 'static,
) {
    let (send, receive) = async_channel::unbounded();
    if !cx.has_global::<Backend>() {
        cx.set_global(Backend::default());
    }
    let backend = cx.global::<Backend>().clone();
    let task = cx.background_executor().spawn(async move {
        let services = backend.services()?;
        work(&services, send)
    });
    cx.spawn_in(window, async move |view, cx| {
        while let Ok(value) = receive.recv().await {
            if view
                .update_in(cx, |v, w, cx| {
                    event(v, value, w, cx);
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        }
        let result = task.await;
        let _ = view.update_in(cx, |v, w, cx| {
            apply(v, result, w, cx);
            cx.notify();
        });
    })
    .detach();
}

#[derive(Clone, Default)]
struct Backend(Arc<Mutex<Option<Arc<Services>>>>);
impl Global for Backend {}

pub fn init(cx: &mut gpui_kit::App) {
    cx.on_app_quit(|cx| {
        if let Some(backend) = cx.try_global::<Backend>() {
            let services = match backend.0.lock() {
                Ok(slot) => slot.clone(),
                Err(error) => {
                    eprintln!("native backend lock poisoned during shutdown: {error}");
                    error.into_inner().clone()
                }
            };
            if let Some(services) = services {
                if let Err(error) = services.ext.shutdown_files(&services.async_runtime) {
                    eprintln!("native file operations shutdown unresolved: {error}");
                }
                if let Err(error) = services.ext.shutdown_terminals(&services.async_runtime) {
                    eprintln!("native terminal shutdown unresolved: {error}");
                }
                if let Err(error) = services.automation.shutdown(&services.async_runtime) {
                    eprintln!("native automation shutdown unresolved: {error}");
                }
            }
        }
        async {}
    })
    .detach();
}

impl Backend {
    fn services(&self) -> Result<Arc<Services>> {
        let mut slot = self.0.lock().map_err(|_| "后端初始化锁已损坏".to_owned())?;
        if slot.is_none() {
            *slot = Some(Arc::new(Services::open()?));
        }
        Ok(slot.as_ref().expect("initialized service").clone())
    }
}

#[cfg(test)]
pub(crate) fn test_services(cx: &mut gpui_kit::App) -> Arc<Services> {
    if !cx.has_global::<Backend>() {
        cx.set_global(Backend::default());
    }
    cx.global::<Backend>().services().unwrap()
}

/// Disk/network work runs off the GPUI event thread. A failed call stays an error;
/// pages must keep their previous saved state and offer retry.
pub fn run<V: 'static, T: Send + 'static>(
    window: &Window,
    cx: &mut Context<V>,
    work: impl FnOnce(&Services) -> Result<T> + Send + 'static,
    apply: impl FnOnce(&mut V, Result<T>, &mut Window, &mut Context<V>) + 'static,
) {
    if !cx.has_global::<Backend>() {
        cx.set_global(Backend::default());
    }
    let backend = cx.global::<Backend>().clone();
    let task = cx.background_executor().spawn(async move {
        let services = backend.services()?;
        work(&services)
    });
    cx.spawn_in(window, async move |view, cx| {
        let result = task.await;
        let _ = view.update_in(cx, |view, window, cx| {
            apply(view, result, window, cx);
            cx.notify();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_app_core::settings::{BrowserSettings, PersonalizationPatch};
    #[test]
    fn native_calls_reuse_settings_validation_and_preserve_failed_writes() {
        let s = Services::open().unwrap();
        let browser = BrowserSettings {
            blocked_domains: vec![" EXAMPLE.com. ".into(), "example.com".into()],
            ..BrowserSettings::default()
        };
        let saved = s.settings.set_browser_settings(browser).unwrap();
        assert_eq!(saved.blocked_domains, vec!["example.com"]);
        for bad in [
            "https://example.com",
            "example.com:443",
            "user@example.com",
            "*.example.com",
            "127.0.0.999",
            "a/b",
        ] {
            let mut invalid = saved.clone();
            invalid.allowed_domains = vec![bad.into()];
            assert!(s.settings.set_browser_settings(invalid).is_err(), "{bad}");
            assert_eq!(s.settings.browser_settings().unwrap(), saved);
        }
        s.settings
            .update_personalization(PersonalizationPatch {
                custom_instructions: Some("保留".into()),
                ..Default::default()
            })
            .unwrap();
        assert!(s
            .settings
            .update_personalization(PersonalizationPatch {
                custom_instructions: Some("字".repeat(8001)),
                ..Default::default()
            })
            .is_err());
        assert_eq!(
            s.settings.personalization().unwrap().custom_instructions,
            "保留"
        );
    }
    #[test]
    fn ui_preferences_share_the_database_without_replacing_runtime_settings() {
        let s = Services::open().unwrap();
        s.settings.set_welcome_name("native fixture").unwrap();
        let value = serde_json::json!({"branchPrefix":"feature/"});
        s.save_ui_preferences("git", &value).unwrap();
        assert_eq!(s.ui_preferences::<serde_json::Value>("git").unwrap(), value);
        assert_eq!(s.settings.welcome_name().unwrap(), "native fixture");
        assert!(s.archives.list().unwrap().is_empty());
    }
    #[test]
    fn usage_reads_existing_ledger_and_does_not_add_cached_input_twice() {
        let s = Services::open().unwrap();
        s.db.with_conn(|conn| {
            conn.execute("INSERT INTO sessions (id,title,mode,created_at,updated_at) VALUES ('native-usage-fixture','fixture','normal',0,0)", [])
                .map(|_|()).map_err(|e|deepagent_core::error::CoreError::Persistence(e.to_string()))
        }).unwrap();
        s.costs
            .record(deepagent_app_core::cost_service::CostRecordRequest {
                session_id: "native-usage-fixture".into(),
                model: "unknown-fixture".into(),
                input_tokens: 100,
                output_tokens: 20,
                cache_hit_tokens: 80,
                cache_miss_tokens: 20,
                total_tokens: 120,
            })
            .unwrap();
        let now = jiff::Timestamp::now().as_millisecond();
        let rows = s
            .costs
            .daily_usage(now - 86400000, now + 86400000, "UTC")
            .unwrap();
        let totals = rows
            .iter()
            .find_map(|d| d.models.get("unknown-fixture"))
            .unwrap();
        assert_eq!(totals.input + totals.output, 120);
        assert_eq!(totals.cache_read, 80);
        assert_eq!(totals.unpriced_requests, 1);
    }
    #[test]
    fn reset_uses_existing_memory_service_and_records_the_reset_watermark() {
        let s = Services::open().unwrap();
        assert_eq!(s.reset_memories().unwrap(), 0);
        assert!(s
            .settings
            .load()
            .unwrap()
            .unwrap()
            .conversation_memory_reset_at
            .is_some());
    }
}
