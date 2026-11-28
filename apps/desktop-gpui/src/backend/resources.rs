//! Adapter to the shared runtime registry, installer and cancellation lifecycle.
use super::{Result, Services};
pub use deepagent_app_core::dto::{RuntimeRootsDto as Roots, RuntimeStatusDto as Resource};
pub fn list(s: &Services) -> Result<(Vec<Resource>, Roots)> {
    let runtime = &s.ext.runtime;
    Ok((
        runtime.list(),
        Roots {
            active_root: runtime.install_root().to_string_lossy().into_owned(),
            fallback_roots: runtime
                .lookup_roots()
                .iter()
                .filter(|p| p.as_path() != runtime.install_root())
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        },
    ))
}

pub fn migrate(s: &Services) -> Result<(Vec<Resource>, Roots)> {
    let runtime = &s.ext.runtime;
    for root in runtime
        .lookup_roots()
        .iter()
        .filter(|p| p.as_path() != runtime.install_root())
    {
        deepagent_app_core::runtime_service::copy_legacy_runtime_dir(root, runtime.install_root())
            .map_err(|e| format!("迁移资源失败：{e}"))?;
    }
    list(s)
}
