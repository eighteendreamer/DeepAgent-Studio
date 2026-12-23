#![allow(dead_code)]
//! Fixed reviewed DeepAgent build; no PATH fallback or first-use trust for executable code.
use super::*;
use crate::runtime_service::RuntimeEntry;
// Published archive was re-downloaded and matched the reviewed release hash.
pub const DECLARATION_ID: &str = "cua-driver-0-69-0";
pub const ID: &str = "computer-control_builtin-135864abe389__cua-driver-0-69-0";
pub const VERSION: &str = "0.69.0+deepagent.p2.1";
const FILES: &[(&str, &str)] = &[
    (
        "cua-driver.exe",
        "8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896",
    ),
    (
        "cua-cursor-theme.exe",
        "a049150f51ee1a16143e45e199534e59bb5b21df6fdb646612850f43193351a9",
    ),
    (
        "cua-driver-uia.exe",
        "f47d055f46eddc0356e6e0a53a3ec96bab9a1b002bcd57e302b04bafbfec7e40",
    ),
];

/// Compatibility fixture for computer-control tests. Production runtime
/// registration is derived from the enabled plugin contribution snapshot.
pub fn entry() -> RuntimeEntry {
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../apps/desktop/src-tauri/resources/plugins/computer-control/.codex-plugin/plugin.json"
    ))
    .expect("bundled computer-control manifest is valid JSON");
    let declaration = manifest["extensions"]["com.deepagent.studio"]["contributions"]
        .as_array()
        .and_then(|contributions| {
            contributions.iter().find(|contribution| {
                contribution["kind"] == "download_resource" && contribution["id"] == DECLARATION_ID
            })
        })
        .cloned()
        .expect("bundled computer-control resource declaration exists");
    let declaration: crate::plugin::contributions::PluginContribution =
        serde_json::from_value(declaration)
            .expect("bundled computer-control resource declaration is valid");
    let projection = crate::plugin_runtime::PluginRuntimeProjection {
        contributions: vec![crate::plugin_runtime::PluginContributionEntry {
            plugin_id: crate::computer_control::PLUGIN_ID.into(),
            origin: crate::plugin_loader::PluginOrigin::BuiltIn.as_str().into(),
            contract_version: 1,
            declaration,
        }],
        ..Default::default()
    };
    crate::runtime_service::RuntimeService::plugin_resource_entries(&projection)
        .into_iter()
        .next()
        .expect("bundled computer-control resource declaration exists")
}

pub fn verify(binary: &Path) -> Result<()> {
    if binary
        .file_name()
        .is_none_or(|name| name != "cua-driver.exe")
    {
        return Err(CoreError::invalid("invalid managed Driver executable"));
    }
    let root = binary
        .parent()
        .ok_or_else(|| CoreError::invalid("missing Driver root"))?;
    for entry in std::fs::read_dir(root)
        .map_err(|e| CoreError::other(format!("Driver directory inspection: {e}")))?
    {
        let entry =
            entry.map_err(|e| CoreError::other(format!("Driver directory inspection: {e}")))?;
        if !FILES.iter().any(|(name, _)| entry.file_name() == *name) {
            return Err(CoreError::invalid(
                "unexpected file in the managed Driver directory; repair the resource",
            ));
        }
    }
    for (name, expected) in FILES {
        let path = root.join(name);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|e| CoreError::invalid(format!("Driver resource incomplete ({name}): {e}")))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || file_hash(&path)? != *expected
        {
            return Err(CoreError::invalid(format!(
                "Driver integrity mismatch: {name}; repair the resource"
            )));
        }
    }
    Ok(())
}
