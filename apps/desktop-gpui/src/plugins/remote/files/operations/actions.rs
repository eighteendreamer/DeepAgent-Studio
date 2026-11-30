use super::*;
use crate::backend::file_ops::{self, Admission};
use deepagent_app_core::{
    external_editor::EditorOpenRequest,
    file_transfer_service::{TransferKind, TransferRequest},
};
use deepagent_ssh::FileTransferRequest;
impl OperationDialog {
    pub fn preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.busy = true;
        self.error = None;
        self.plan = None;
        let action = self.action.clone();
        let conflict = self.conflict;
        let method = self.method;
        let destination = self.destination.read(cx).value().to_string();
        let mode = self.mode.read(cx).value().to_string();
        let recursive = self.recursive;
        let local = self.local.read(cx).value().to_string();
        let remote = self.remote.read(cx).value().to_string();
        let directory = self.directory;
        backend::run(
            w,
            cx,
            move |s| match action {
                Action::Copy {
                    source,
                    destination,
                } => file_ops::copy(s, source, destination, conflict, method),
                Action::Properties(t) => {
                    let mode = u32::from_str_radix(mode.trim(), 8)
                        .map_err(|_| "请输入有效八进制权限".to_string())?;
                    file_ops::chmod(s, t, mode, recursive)
                }
                Action::Extract { target, .. } => {
                    file_ops::archive(s, target, destination, conflict)
                }
                Action::Transfer { target, direction } => {
                    s.async_runtime.block_on(file_ops::validate(s, &target))?;
                    if !std::path::Path::new(&local).is_absolute() || !remote.starts_with('/') {
                        return Err("请填写本地绝对路径和远程绝对路径".into());
                    }
                    Ok(Plan {
                        details: vec![format!("{local} ↔ {remote}")],
                        items: vec![Admission::Transfer(TransferRequest {
                            connection_id: target.id.clone(),
                            kind: if directory {
                                TransferKind::Directory
                            } else {
                                TransferKind::File
                            },
                            directory_conflict: file_ops::directory_policy(conflict),
                            transfer: FileTransferRequest {
                                direction,
                                local_path: local,
                                remote_path: remote,
                                conflict,
                            },
                        })],
                        guards: vec![target],
                        blocked: false,
                    })
                }
                Action::Editor(_) => Err("外部编辑使用独立确认入口".into()),
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(plan) => p.plan = Some(plan),
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    pub fn confirm(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.open {
            return;
        }
        let Some(plan) = self.plan.clone().filter(|p| !p.blocked) else {
            return;
        };
        if self.submitted >= plan.items.len() {
            crate::feedback::success(format!("已加入 {} 个任务", self.submitted), w, cx);
            self.close(w, cx);
            return;
        }
        self.busy = true;
        let index = self.submitted;
        backend::run(
            w,
            cx,
            move |s| file_ops::submit(s, &plan, index),
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(_) => {
                        p.submitted += 1;
                        p.confirm(w, cx);
                    }
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    pub fn resolve_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.open {
            return;
        }
        let Some(t) = self.target() else {
            return;
        };
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| file_ops::realpath(s, t),
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(path) => p.canonical = Some(path),
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    pub fn probe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Action::Copy {
            source,
            destination,
        } = &self.action
        else {
            return;
        };
        let (a, b) = (source.clone(), destination.clone());
        self.busy = true;
        self.plan = None;
        self.method = ServerCopyMethod::Relay;
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime.block_on(async {
                    let a = a.target()?;
                    let b = b.target()?;
                    file_ops::validate(s, &a).await?;
                    file_ops::validate(s, &b).await?;
                    Ok(s.ext
                        .ssh()
                        .probe_direct_copy(&a.id, &b.id, tokio_util::sync::CancellationToken::new())
                        .await)
                })
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(probe) => p.probe = Some(probe),
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    pub fn launch_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Action::Editor(t) = self.action.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let executable = self.executable.read(cx).value().to_string();
        let auto = self.auto_upload;
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime.block_on(async {
                    file_ops::validate(s, &t).await?;
                    s.ext
                        .files()?
                        .editor
                        .open(EditorOpenRequest {
                            connection_id: t.id,
                            remote_path: t.path,
                            executable: executable.clone(),
                            arguments: vec![],
                            auto_upload: auto,
                        })
                        .await?;
                    Ok::<(), String>(())
                })?;
                Ok(
                    s.save_ui_preferences("remote.editor.executable", &executable)
                        .err(),
                )
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(warning) => {
                        if let Some(e) = warning {
                            crate::feedback::error(
                                format!("编辑器已打开，但记住编辑器路径失败：{e}"),
                                w,
                                cx,
                            );
                        }
                        p.close(w, cx);
                    }
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    pub fn choose(&mut self, editor: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if !editor
            && matches!(
                self.action,
                Action::Transfer {
                    direction: FileTransferDirection::Download,
                    ..
                }
            )
            && !self.directory
        {
            let name = self
                .remote
                .read(cx)
                .value()
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("download")
                .to_string();
            let directory = std::path::PathBuf::from(self.local.read(cx).value().to_string());
            let pick = cx.prompt_for_new_path(
                directory
                    .parent()
                    .filter(|p| p.is_absolute())
                    .unwrap_or(std::path::Path::new("")),
                Some(&name),
            );
            cx.spawn_in(w, async move |p, cx| {
                let result = pick.await;
                let _ = p.update_in(cx, |p, w, cx| match result {
                    Ok(Ok(Some(path))) => p.local.update(cx, |i, cx| {
                        i.set_value(path.to_string_lossy().into_owned(), w, cx)
                    }),
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => p.fail(e.to_string(), w, cx),
                    Err(e) => p.fail(e.to_string(), w, cx),
                });
            })
            .detach();
            return;
        }
        let field = if editor {
            self.executable.clone()
        } else {
            self.local.clone()
        };
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: editor || !self.directory,
            directories: !editor && self.directory,
            multiple: false,
            prompt: Some(
                if editor {
                    "选择编辑器"
                } else {
                    "选择本地路径"
                }
                .into(),
            ),
        });
        cx.spawn_in(w, async move |p, cx| {
            let result = pick.await;
            let _ = p.update_in(cx, |p, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        let mut path = path.clone();
                        if !editor
                            && matches!(
                                p.action,
                                Action::Transfer {
                                    direction: FileTransferDirection::Download,
                                    ..
                                }
                            )
                            && p.directory
                        {
                            let name = p
                                .remote
                                .read(cx)
                                .value()
                                .rsplit('/')
                                .find(|s| !s.is_empty())
                                .unwrap_or("download")
                                .to_string();
                            match file_ops::join(
                                &crate::backend::files::FileEndpoint::Local,
                                &path.to_string_lossy(),
                                &name,
                            ) {
                                Ok(joined) => path = joined.into(),
                                Err(e) => {
                                    p.fail(e, w, cx);
                                    return;
                                }
                            }
                        }
                        field.update(cx, |i, cx| {
                            i.set_value(path.to_string_lossy().into_owned(), w, cx)
                        });
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => p.fail(e.to_string(), w, cx),
                Err(e) => p.fail(e.to_string(), w, cx),
            });
        })
        .detach();
    }
}
