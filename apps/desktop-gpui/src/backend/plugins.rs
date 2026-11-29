//! Native management adapter. Registry, scans, install ledger and readiness all
//! belong to AppCore; this module only owns picker/archive lifetimes.
use super::{Result, Services};
use deepagent_app_core::{
    plugin_runtime::PluginOutputStyleEntry, plugin_security::PluginScanReportDto,
    CreatePluginDraftDto, PluginDto, PluginSummaryDto,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

pub fn list(s: &Services) -> Result<Vec<PluginSummaryDto>> {
    s.ext.plugins()?.list_summaries().map_err(|e| e.to_string())
}
pub fn detail(s: &Services, id: &str) -> Result<(PluginDto, Vec<PluginOutputStyleEntry>)> {
    let service = s.ext.plugins()?;
    let plugin = service
        .read(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("插件 {id} 已不存在，请返回列表刷新"))?;
    let styles = service
        .list_output_styles()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|style| style.plugin_id == id)
        .collect();
    Ok((plugin, styles))
}
fn publish(s: &Services) -> Result<()> {
    s.ext.plugin_revision.fetch_add(1, Ordering::Release);
    s.chat.reset_all_sent_skills();
    super::skills::list(s, false)
        .map(|_| ())
        .map_err(|e| format!("插件更改已保存，但同步技能失败：{e}"))
}
pub fn set_enabled(s: &Services, id: &str, enabled: bool) -> Result<PluginDto> {
    let _write = s.ext.plugin_mutations.lock().map_err(|e| e.to_string())?;
    let plugin = s
        .ext
        .plugins()?
        .set_enabled(id, enabled)
        .map_err(|e| e.to_string())?;
    publish(s)?;
    Ok(plugin)
}
pub fn create(s: &Services, draft: CreatePluginDraftDto) -> Result<PluginDto> {
    let _write = s.ext.plugin_mutations.lock().map_err(|e| e.to_string())?;
    let plugin = s
        .ext
        .plugins()?
        .create_plugin(draft)
        .map_err(|e| e.to_string())?;
    publish(s)?;
    Ok(plugin)
}
pub fn uninstall(s: &Services, id: &str) -> Result<()> {
    let _write = s.ext.plugin_mutations.lock().map_err(|e| e.to_string())?;
    if !s
        .ext
        .plugins()?
        .uninstall(id, false)
        .map_err(|e| e.to_string())?
    {
        return Err("插件已不存在，请刷新列表".into());
    }
    publish(s)
}
pub struct Prepared {
    pub root: PathBuf,
    pub report: PluginScanReportDto,
    // A cancelled dialog or stale asynchronous result cleans the ZIP snapshot.
    _owner: Option<tempfile::TempDir>,
}
pub fn scan(s: &Services, source: PathBuf, zip: bool) -> Result<Prepared> {
    let (root, owner) = if zip {
        if !source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Err("请选择 ZIP 插件包".into());
        }
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let root = super::archive::extract(&source, temp.path())
            .map_err(|e| format!("解压插件包失败：{e}"))?;
        (root, Some(temp))
    } else {
        (source, None)
    };
    let report = s
        .ext
        .plugins()?
        .scan_plugin(&root)
        .map_err(|e| e.to_string())?;
    Ok(Prepared {
        root,
        report,
        _owner: owner,
    })
}
pub fn high_risk(report: &PluginScanReportDto) -> bool {
    report.risks.iter().any(|r| {
        matches!(
            r.severity.to_ascii_lowercase().as_str(),
            "high" | "critical"
        )
    })
}
// Local shell policy mirrors Tauri's ensure_plugin_scan_allowed. AppCore does
// not expose that UI confirmation seam; its installer still repeats validation.
fn allowed(report: &PluginScanReportDto, confirmed: bool) -> Result<()> {
    if !report.errors.is_empty() || !report.manifest_ok {
        return Err(format!("插件扫描未通过：{}", report.errors.join("；")));
    }
    if high_risk(report) && !confirmed {
        return Err("存在高风险项，请确认后安装".into());
    }
    Ok(())
}
pub fn install(s: &Services, package: &Prepared, confirmed: bool) -> Result<PluginDto> {
    let _write = s.ext.plugin_mutations.lock().map_err(|e| e.to_string())?;
    let service = s.ext.plugins()?;
    let current = service
        .scan_plugin(Path::new(&package.root))
        .map_err(|e| e.to_string())?;
    allowed(&current, confirmed)?;
    if current != package.report {
        return Err("插件内容或扫描策略已变化，请重新扫描".into());
    }
    let plugin = service
        .install_from_dir(&package.root)
        .map_err(|e| e.to_string())?;
    publish(s)?;
    Ok(plugin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};
    fn draft(name: &str) -> CreatePluginDraftDto {
        CreatePluginDraftDto {
            name: name.into(),
            description: Some("fixture".into()),
            directory: None,
            category: None,
        }
    }
    #[test]
    fn create_toggle_and_remove_use_shared_ledger_and_preserve_data() {
        let s = Services::open().unwrap();
        let p = create(&s, draft("native-plugin-roundtrip")).unwrap();
        assert!(p.enabled);
        assert!(list(&s).unwrap().iter().any(|i| i.id == p.id));
        let data = Path::new(&p.data_dir);
        fs::create_dir_all(data).unwrap();
        fs::write(data.join("keep.txt"), "keep").unwrap();
        let disabled = set_enabled(&s, &p.id, false).unwrap();
        assert!(!disabled.enabled);
        assert!(!detail(&s, &p.id).unwrap().0.enabled);
        uninstall(&s, &p.id).unwrap();
        assert!(data.join("keep.txt").exists());
        assert!(!list(&s).unwrap().iter().any(|i| i.id == p.id));
        assert!(create(&s, draft(" ")).is_err());
        assert!(create(
            &s,
            CreatePluginDraftDto {
                directory: Some("../escape".into()),
                ..draft("bad")
            }
        )
        .is_err());
    }
    #[test]
    fn scan_zip_is_owned_blocked_or_changed_content_cannot_install() {
        let s = Services::open().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("plugin.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        zip.start_file(
            "demo/.codex-plugin/plugin.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(br#"{"name":"native-zip-fixture","version":"0.1.0","description":"test"}"#)
            .unwrap();
        zip.finish().unwrap();
        let package = scan(&s, file, true).unwrap();
        let root = package.root.clone();
        assert!(package.report.manifest_ok, "{:?}", package.report.errors);
        let p = install(&s, &package, true).unwrap();
        assert!(list(&s).unwrap().iter().any(|i| i.id == p.id));
        fs::write(root.join("extra.txt"), "changed").unwrap();
        assert!(install(&s, &package, true).unwrap_err().contains("变化"));
        drop(package);
        assert!(!root.exists());
        let empty = scan(&s, temp.path().to_owned(), false).unwrap();
        assert!(install(&s, &empty, true).is_err());
        let mut report = empty.report;
        report.errors.clear();
        report.manifest_ok = true;
        report
            .risks
            .push(deepagent_app_core::plugin_security::PluginRiskItemDto {
                severity: "high".into(),
                category: "test".into(),
                title: "fixture".into(),
                detail: "test".into(),
                path: None,
            });
        assert!(allowed(&report, false).is_err());
        assert!(allowed(&report, true).is_ok());
    }
    #[test]
    fn builtin_seed_and_workspace_scope_use_existing_storage_and_protect_removal() {
        let s = Services::open().unwrap();
        let source = tempfile::tempdir().unwrap();
        let p = source.path().join("fixture/.codex-plugin");
        fs::create_dir_all(&p).unwrap();
        fs::write(
            p.join("plugin.json"),
            r#"{"name":"fixture","version":"0.1.0","interface":{"logo":"./logo.svg"}}"#,
        )
        .unwrap();
        fs::write(
            source.path().join("fixture/logo.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"/>"#,
        )
        .unwrap();
        let paths = deepagent_app_core::data_root::UserPaths::under(s.db.data_root());
        deepagent_app_core::plugin_storage::prepare_builtin_plugins(&paths, Some(source.path()))
            .unwrap();
        assert!(list(&s).unwrap().iter().any(|p| p.id == "fixture@builtin"));
        let builtin = detail(&s, "fixture@builtin").unwrap().0;
        assert!(Path::new(builtin.logo_path.as_ref().unwrap()).is_file());
        assert!(uninstall(&s, "fixture@builtin").is_err());
        for name in ["one", "two"] {
            let project = source.path().join(name);
            let manifest = project
                .join(".deepagent/plugins")
                .join(name)
                .join(".codex-plugin");
            fs::create_dir_all(&manifest).unwrap();
            fs::write(
                manifest.join("plugin.json"),
                format!(r#"{{"name":"{name}","version":"0.1.0"}}"#),
            )
            .unwrap();
            s.ext
                .projects
                .add_project(project.to_str().unwrap())
                .unwrap();
            s.ext
                .projects
                .set_active(project.to_str().unwrap())
                .unwrap();
            let rows = list(&s).unwrap();
            assert_eq!(rows.iter().filter(|p| p.origin == "workspace").count(), 1);
            assert!(rows.iter().any(|p| p.id == format!("{name}@workspace")));
            assert!(uninstall(&s, &format!("{name}@workspace")).is_err());
        }
    }
    #[test]
    fn shared_chat_preparation_publishes_plugin_skills_and_disable_removes_them() {
        let s = Services::open().unwrap();
        let p = create(&s, draft("native-skill-owner")).unwrap();
        let skill = Path::new(p.path.as_ref().unwrap()).join("skills/native-shared");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "---\nname: native-shared\ndescription: native plugin shared registry fixture\n---\nFixture").unwrap();
        s.async_runtime.block_on(async {
            s.chat.start_plugin_preparation(std::sync::Arc::new(|| {}));
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    if s.skills
                        .registry
                        .lock()
                        .unwrap()
                        .list()
                        .iter()
                        .any(|p| p.description == "native plugin shared registry fixture")
                    {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
        });
        set_enabled(&s, &p.id, false).unwrap();
        assert!(!s
            .skills
            .registry
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|p| p.description == "native plugin shared registry fixture"));
    }
}
