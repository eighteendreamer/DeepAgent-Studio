//! Native adapter; projects and environment definitions share the original registry/database.
use super::{Result, Services};
use deepagent_app_core::dto::ProjectDto;
use std::path::Path;

pub fn add_project(s: &Services, path: &Path) -> Result<Vec<ProjectDto>> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("请选择存在的项目文件夹".into());
    }
    let path = path.to_str().ok_or("项目路径不是有效的UTF-8")?;
    s.ext
        .projects
        .add_project(path)
        .map_err(|e| format!("添加项目失败：{e}"))?;
    s.knowledge
        .activate_project(Path::new(path))
        .map_err(|e| format!("项目已添加，更新知识库项目失败：{e}"))?;
    s.ext.plugins()?;
    s.ext
        .projects
        .list()
        .map_err(|e| format!("读取项目列表失败：{e}"))
}
