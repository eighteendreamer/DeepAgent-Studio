//! Native projection of the original kb_* commands. Vault/index/capture remain AppCore-owned.
use super::{Result, Services};
use deepagent_app_core::{KnowledgeDraftDto, KnowledgeDto, KnowledgeService};
use std::sync::Arc;

#[derive(Clone)]
pub struct Snapshot {
    /// A bound handle keeps an open editor on its original project after navigation.
    pub service: Arc<KnowledgeService>,
    pub entries: Vec<KnowledgeDto>,
    pub drafts: Vec<KnowledgeDto>,
    pub passive: bool,
    pub capture: bool,
}
pub fn snapshot(service: Arc<KnowledgeService>) -> Snapshot {
    Snapshot {
        entries: service.list(),
        drafts: service.list_drafts(),
        passive: service.passive_enabled(),
        capture: service.auto_capture_enabled(),
        service,
    }
}
pub fn load(s: &Services, rescan: bool) -> Result<Snapshot> {
    let root = s.ext.projects.active().map_err(|e| e.to_string())?;
    // With no active project, retain the same startup workspace used by ChatService.
    let service = match root {
        Some(root) => s.knowledge.for_project(std::path::Path::new(&root)),
        None => Ok(s.knowledge.bind_current()),
    }
    .map_err(|e| e.to_string())?;
    if rescan {
        service.reload().map_err(|e| e.to_string())?;
    }
    Ok(snapshot(service))
}
pub fn save(service: &KnowledgeService, draft: KnowledgeDraftDto) -> Result<KnowledgeDto> {
    if draft.title.trim().is_empty() {
        return Err("标题不能为空".into());
    }
    if draft.body.trim().is_empty() {
        return Err("正文不能为空".into());
    }
    // Preserve the old title/scope upsert contract rather than inventing an ID command.
    service.save(draft).map_err(|e| e.to_string())
}
