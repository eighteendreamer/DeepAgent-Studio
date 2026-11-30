use crate::backend::{files::FileEndpoint, Result, Services};
use deepagent_app_core::{
    file_operations::WorkbenchOperation,
    file_transfer_service::{TransferKind, TransferRequest, TransferTask},
};
use deepagent_ssh::{
    DirectoryConflictPolicy, FileConflictPolicy, FileTransferDirection, FileTransferRequest,
    ServerCopyMethod,
};
use tokio_util::sync::CancellationToken;
#[derive(Clone, Debug)]
pub struct Target {
    pub id: String,
    pub generation: u64,
    pub path: String,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub directory: bool,
    pub symlink: bool,
}
#[derive(Clone, Debug)]
pub struct Selection {
    pub endpoint: FileEndpoint,
    pub generation: Option<u64>,
    pub cwd: String,
    pub entries: Vec<Entry>,
}
impl Selection {
    pub fn target(&self) -> Result<Target> {
        match (&self.endpoint, self.generation) {
            (FileEndpoint::Ssh { connection_id }, Some(generation)) => Ok(Target {
                id: connection_id.clone(),
                generation,
                path: self.cwd.clone(),
            }),
            _ => Err("请选择已连接的 SSH 端点".into()),
        }
    }
}
#[derive(Clone)]
pub enum Admission {
    Transfer(TransferRequest),
    Operation(WorkbenchOperation),
}
#[derive(Clone)]
pub struct Plan {
    pub items: Vec<Admission>,
    pub details: Vec<String>,
    pub blocked: bool,
    pub guards: Vec<Target>,
}
pub async fn validate(s: &Services, target: &Target) -> Result<()> {
    let current = s
        .ext
        .ssh()
        .connection_details(&target.id)
        .await
        .map_err(|e| e.to_string())?;
    if current.transport_generation != target.generation {
        return Err("SSH 连接已更换，请重新预览".into());
    }
    Ok(())
}
pub fn join(endpoint: &FileEndpoint, parent: &str, name: &str) -> Result<String> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['\0', '/'])
        || (endpoint == &FileEndpoint::Local && name.contains(['\\', ':']))
    {
        return Err("无效目标文件名".into());
    }
    let sep = if endpoint == &FileEndpoint::Local && parent.contains('\\') {
        "\\"
    } else {
        "/"
    };
    Ok(format!(
        "{}{sep}{name}",
        parent.trim_end_matches(['\\', '/'])
    ))
}
pub fn copy(
    s: &Services,
    source: Selection,
    destination: Selection,
    conflict: FileConflictPolicy,
    method: ServerCopyMethod,
) -> Result<Plan> {
    if source.entries.is_empty() || source.entries.len() > 16 {
        return Err("每批请选择 1～16 项".into());
    }
    if source.entries.iter().any(|e| e.symlink) {
        return Err("复制不自动跟随符号链接".into());
    }
    if source.endpoint == FileEndpoint::Local && destination.endpoint == FileEndpoint::Local {
        return Err("请选择至少一个 SSH 端点".into());
    }
    s.async_runtime.block_on(async {
        let mut guards = vec![];
        for selection in [&source, &destination] {
            if selection.endpoint != FileEndpoint::Local {
                let t = selection.target()?;
                validate(s, &t).await?;
                guards.push(t);
            }
        }
        let mut plan = Plan {
            items: vec![],
            details: vec![],
            blocked: false,
            guards,
        };
        for e in &source.entries {
            let path = join(&destination.endpoint, &destination.cwd, &e.name)?;
            match (&source.endpoint, &destination.endpoint) {
                (
                    FileEndpoint::Ssh { connection_id: a },
                    FileEndpoint::Ssh { connection_id: b },
                ) => {
                    let p = s
                        .ext
                        .ssh()
                        .preview_server_copy(
                            deepagent_ssh::ServerCopySpec {
                                source_connection_id: a.clone(),
                                destination_connection_id: b.clone(),
                                source_path: e.path.clone(),
                                destination_path: path.clone(),
                                conflict,
                                method,
                            },
                            CancellationToken::new(),
                        )
                        .await
                        .map_err(|e| e.to_string())?;
                    plan.blocked |= conflict == FileConflictPolicy::Ask && p.conflicts > 0;
                    plan.details.push(format!(
                        "{} → {} · {} 文件 · {} B · {} 冲突",
                        e.path, path, p.total_files, p.total_bytes, p.conflicts
                    ));
                    plan.items
                        .push(Admission::Operation(WorkbenchOperation::Copy {
                            request: (&p).into(),
                        }));
                }
                _ => {
                    let upload = source.endpoint == FileEndpoint::Local;
                    let remote = if upload { &destination } else { &source };
                    let t = remote.target()?;
                    plan.details.push(format!("{} → {}", e.path, path));
                    plan.items.push(Admission::Transfer(TransferRequest {
                        connection_id: t.id,
                        kind: if e.directory {
                            TransferKind::Directory
                        } else {
                            TransferKind::File
                        },
                        directory_conflict: directory_policy(conflict),
                        transfer: FileTransferRequest {
                            direction: if upload {
                                FileTransferDirection::Upload
                            } else {
                                FileTransferDirection::Download
                            },
                            local_path: if upload { e.path.clone() } else { path.clone() },
                            remote_path: if upload { path } else { e.path.clone() },
                            conflict,
                        },
                    }));
                }
            }
        }
        for t in &plan.guards {
            validate(s, t).await?;
        }
        Ok(plan)
    })
}
pub fn directory_policy(p: FileConflictPolicy) -> DirectoryConflictPolicy {
    match p {
        FileConflictPolicy::Ask => DirectoryConflictPolicy::Ask,
        FileConflictPolicy::Skip => DirectoryConflictPolicy::Skip,
        FileConflictPolicy::Replace => DirectoryConflictPolicy::Merge,
        FileConflictPolicy::KeepBoth => DirectoryConflictPolicy::KeepBoth,
    }
}
pub fn submit(s: &Services, plan: &Plan, index: usize) -> Result<TransferTask> {
    if plan.blocked {
        return Err("存在冲突，请选择策略并重新预览".into());
    }
    s.async_runtime.block_on(async {
        for t in &plan.guards {
            validate(s, t).await?;
        }
        let queue = &s.ext.files()?.queue;
        match plan.items.get(index).ok_or("预览任务不存在")? {
            Admission::Transfer(r) => queue.submit(r.clone()).await,
            Admission::Operation(op) => queue.submit_operation(op.clone()).await,
        }
        .map_err(|e| e.to_string())
    })
}
pub fn metadata(s: &Services, t: Target) -> Result<deepagent_ssh::RemoteFileMetadata> {
    s.async_runtime.block_on(async {
        validate(s, &t).await?;
        let m = s
            .ext
            .ssh()
            .file_metadata(
                &deepagent_ssh::SshServiceHandle::new(&t.id, &t.id, 80, 24),
                &t.path,
                false,
            )
            .await
            .map_err(|e| e.to_string())?;
        validate(s, &t).await?;
        if m.connection_id != t.id || m.path != t.path || m.followed_symlinks {
            return Err("属性端点或路径不一致".into());
        }
        Ok(m)
    })
}
pub fn realpath(s: &Services, t: Target) -> Result<String> {
    s.async_runtime.block_on(async {
        validate(s, &t).await?;
        let m = s
            .ext
            .ssh()
            .realpath(
                &deepagent_ssh::SshServiceHandle::new(&t.id, &t.id, 80, 24),
                &t.path,
            )
            .await
            .map_err(|e| e.to_string())?;
        validate(s, &t).await?;
        if m.connection_id != t.id || m.path != t.path {
            return Err("真实路径身份不一致".into());
        }
        Ok(m.canonical_path)
    })
}
pub fn chmod(s: &Services, t: Target, mode: u32, recursive: bool) -> Result<Plan> {
    s.async_runtime.block_on(async {
        validate(s, &t).await?;
        let p = s
            .ext
            .ssh()
            .preview_chmod(
                &t.id,
                &t.path,
                mode,
                recursive,
                deepagent_ssh::DirectoryWalkLimits::default(),
                CancellationToken::new(),
            )
            .await
            .map_err(|e| e.to_string())?;
        validate(s, &t).await?;
        Ok(Plan {
            details: vec![format!(
                "{:04o} · {} 项 · {} 文件 · {} 目录 · {} 链接",
                p.mode, p.total_entries, p.total_files, p.total_directories, p.total_symlinks
            )],
            items: vec![Admission::Operation(WorkbenchOperation::Chmod {
                request: (&p).into(),
            })],
            guards: vec![t],
            blocked: false,
        })
    })
}
pub fn archive(
    s: &Services,
    t: Target,
    destination: String,
    conflict: FileConflictPolicy,
) -> Result<Plan> {
    s.async_runtime.block_on(async {
        validate(s, &t).await?;
        let p = s
            .ext
            .ssh()
            .preview_archive(
                deepagent_ssh::ArchiveSpec {
                    connection_id: t.id.clone(),
                    archive_path: t.path.clone(),
                    destination_path: destination,
                    conflict,
                },
                CancellationToken::new(),
            )
            .await
            .map_err(|e| e.to_string())?;
        validate(s, &t).await?;
        let conflicts = p.details["conflicts"]
            .as_u64()
            .ok_or("解压预览缺少冲突数量")?;
        let blocked = conflict == FileConflictPolicy::Ask && conflicts > 0;
        let details = archive_details(&p.details)?;
        Ok(Plan {
            details,
            items: vec![Admission::Operation(WorkbenchOperation::Extract {
                request: deepagent_ssh::ArchiveRequest {
                    version: p.version,
                    connection_generation: p.connection_generation,
                    spec: p.spec,
                    fingerprint: p.fingerprint,
                },
            })],
            guards: vec![t],
            blocked,
        })
    })
}
pub fn archive_details(value: &serde_json::Value) -> Result<Vec<String>> {
    let entries = value["entries"].as_array().ok_or("解压预览缺少条目")?;
    let mut details = vec![
        format!(
            "格式：{} · {} 项 · {} B · {} 冲突",
            value["format"].as_str().ok_or("解压格式缺失")?,
            entries.len(),
            value["totalBytes"].as_str().ok_or("解压大小缺失")?,
            value["conflicts"].as_u64().ok_or("解压冲突数量缺失")?
        ),
        format!(
            "安全配额：最多 {} 项 / {} B",
            value["maxEntries"].as_u64().ok_or("解压配额缺失")?,
            value["maxBytes"].as_str().ok_or("解压配额缺失")?
        ),
    ];
    for e in entries.iter().take(50) {
        details.push(format!(
            "{}{} · {} B",
            e["path"].as_str().ok_or("解压条目路径缺失")?,
            if e["directory"].as_bool().ok_or("解压条目类型缺失")? {
                "/"
            } else {
                ""
            },
            e["sizeBytes"].as_str().ok_or("解压条目大小缺失")?
        ));
    }
    if entries.len() > 50 {
        details.push(format!("预览前 50 项，共 {} 项", entries.len()));
    }
    Ok(details)
}
