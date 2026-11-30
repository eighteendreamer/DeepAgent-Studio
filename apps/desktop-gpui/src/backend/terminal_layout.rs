//! Layout documents use the same native UI preference namespace; no terminal/session store.
use super::{Result, Services};
use crate::features::terminal::layout::{Saved, MAX_SAVED_BYTES};
use deepagent_core::clock::{Clock, SystemClock};
use deepagent_persistence::document_store::{DocumentBodyChange, DocumentStore};
const COLLECTION: &str = "native_ui_preferences_v1";
fn key(scope: &str) -> Result<String> {
    if scope.is_empty() || scope.len() > 256 || scope.contains('\0') {
        return Err("终端布局连接无效".into());
    }
    Ok(format!("remote.terminal.layout:{scope}"))
}
pub struct Loaded {
    pub saved: Option<Saved>,
    pub body: Option<String>,
}
pub fn load(s: &Services, scope: String) -> Result<Loaded> {
    let body = DocumentStore::new(&s.db)
        .get(COLLECTION, &key(&scope)?)
        .map_err(|e| e.to_string())?
        .map(|d| d.body);
    let saved = body
        .as_ref()
        .map(|body| -> Result<Saved> {
            if body.len() > MAX_SAVED_BYTES {
                return Err("终端布局超过 64 KiB".into());
            }
            let saved: Saved =
                serde_json::from_str(body).map_err(|e| format!("终端布局格式错误：{e}"))?;
            saved.validate()?;
            Ok(saved)
        })
        .transpose()?;
    Ok(Loaded { saved, body })
}
pub fn save(s: &Services, scope: String, saved: Saved, expected: Option<String>) -> Result<String> {
    saved.validate()?;
    let id = key(&scope)?;
    let body = serde_json::to_string(&saved).map_err(|e| e.to_string())?;
    let changed = DocumentStore::new(&s.db)
        .compare_exchange_bodies(
            &[DocumentBodyChange {
                collection: COLLECTION,
                id: &id,
                expected: expected.as_deref(),
                body: &body,
            }],
            SystemClock.now(),
        )
        .map_err(|e| e.to_string())?;
    if !changed {
        return Err("布局已由其他窗口更新，请重新打开页面后再保存".into());
    }
    Ok(body)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::terminal::layout::{Node, TabSpec};
    #[test]
    fn terminal_layout_storage_is_scoped_and_rejects_stale_writers() {
        let s = Services::open().unwrap();
        let snapshot = Saved {
            version: 1,
            tabs: vec![TabSpec {
                id: "a".into(),
                connection_id: "fixture".into(),
                name: "终端".into(),
                cwd: String::new(),
            }],
            layout: Node::pane("a".into()),
        };
        assert!(load(&s, "fixture".into()).unwrap().saved.is_none());
        let body = save(&s, "fixture".into(), snapshot.clone(), None).unwrap();
        assert!(save(&s, "fixture".into(), snapshot.clone(), None).is_err());
        let loaded = load(&s, "fixture".into()).unwrap();
        assert_eq!(loaded.saved, Some(snapshot.clone()));
        save(&s, "fixture".into(), snapshot, Some(body)).unwrap();
        assert!(load(&s, "other".into()).unwrap().saved.is_none());
    }
}
