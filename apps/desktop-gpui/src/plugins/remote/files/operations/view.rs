use super::*;
use arc_controls::{Button, ButtonVariant, Select, SelectOption};
use gpui_kit::component::ActiveTheme;
impl OperationDialog {
    fn field(
        &self,
        id: &'static str,
        label: &'static str,
        input: &Entity<InputState>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label)
            .child(arc_controls::CompactInput::new(id, label, input).disabled(self.locked()))
            .into_any_element()
    }
    fn properties(&self, cx: &Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap_2();
        if let Some(m) = &self.metadata {
            for (label, value) in [
                ("路径", m.path.clone()),
                ("类型", kind(m.kind).into()),
                (
                    "大小",
                    m.size_bytes
                        .as_ref()
                        .map(|s| format!("{s} B"))
                        .unwrap_or("未知".into()),
                ),
                (
                    "权限",
                    m.permissions
                        .map(|p| format!("{:04o}", p & 0o7777))
                        .unwrap_or("未知".into()),
                ),
                (
                    "所有者",
                    m.user
                        .clone()
                        .or_else(|| m.uid.map(|i| i.to_string()))
                        .unwrap_or("未知".into()),
                ),
                (
                    "组",
                    m.group
                        .clone()
                        .or_else(|| m.gid.map(|i| i.to_string()))
                        .unwrap_or("未知".into()),
                ),
                (
                    "UID / GID",
                    format!(
                        "{} / {}",
                        m.uid.map(|v| v.to_string()).unwrap_or("未知".into()),
                        m.gid.map(|v| v.to_string()).unwrap_or("未知".into())
                    ),
                ),
                (
                    "修改时间",
                    m.modified_ms.map(timestamp).unwrap_or("未知".into()),
                ),
                (
                    "访问时间",
                    m.accessed_ms.map(timestamp).unwrap_or("未知".into()),
                ),
                (
                    "真实路径",
                    self.canonical.clone().unwrap_or("未解析".into()),
                ),
            ] {
                body = body.child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .w(px(85.))
                                .flex_shrink_0()
                                .text_color(cx.theme().muted_foreground)
                                .child(label),
                        )
                        .child(div().flex_1().min_w_0().child(value)),
                );
            }
        }
        body.child(
            Button::new("file-realpath")
                .variant(ButtonVariant::Secondary)
                .label("解析真实路径")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| p.resolve_path(w, cx))),
        )
        .child(self.field("file-mode", "权限（八进制）", &self.mode))
        .child(
            arc_gpui::ui::Checkbox::new("file-recursive")
                .label("递归目录")
                .checked(self.recursive)
                .disabled(self.locked())
                .on_checked_change(cx.listener(|p, v, _, cx| {
                    p.recursive = *v == arc_gpui::ui::CheckboxState::Checked;
                    p.plan = None;
                    cx.notify();
                })),
        )
        .into_any_element()
    }
    fn options(&self, cx: &Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap_3();
        if let Action::Copy {
            source,
            destination,
        } = &self.action
        {
            body = body.child(format!("目标：{}", destination.cwd)).children(
                source
                    .entries
                    .iter()
                    .take(16)
                    .map(|e| div().child(e.path.clone())),
            );
            if source.endpoint != crate::backend::files::FileEndpoint::Local
                && destination.endpoint != crate::backend::files::FileEndpoint::Local
                && source.endpoint != destination.endpoint
            {
                body = body
                    .child(
                        Button::new("file-direct-probe")
                            .variant(ButtonVariant::Secondary)
                            .label("检查直连复制")
                            .disabled(self.locked())
                            .on_click(cx.listener(|p, _, w, cx| p.probe(w, cx))),
                    )
                    .child(
                        Select::new("file-copy-method", "传输方式")
                            .value(match self.method {
                                ServerCopyMethod::Relay => "relay",
                                ServerCopyMethod::Scp => "scp",
                                ServerCopyMethod::Rsync => "rsync",
                            })
                            .options([
                                SelectOption::new("relay", "本机中转"),
                                SelectOption::new("scp", "SCP / SFTP").disabled(
                                    !self
                                        .probe
                                        .as_ref()
                                        .is_some_and(|p| p.authenticated && p.scp),
                                ),
                                SelectOption::new("rsync", "rsync").disabled(
                                    !self
                                        .probe
                                        .as_ref()
                                        .is_some_and(|p| p.authenticated && p.rsync),
                                ),
                            ])
                            .disabled(self.locked())
                            .on_value_change(cx.listener(|p, v: &SharedString, _, cx| {
                                p.method = match v.as_ref() {
                                    "scp" => ServerCopyMethod::Scp,
                                    "rsync" => ServerCopyMethod::Rsync,
                                    _ => ServerCopyMethod::Relay,
                                };
                                p.plan = None;
                                cx.notify();
                            })),
                    );
                if let Some(p) = &self.probe {
                    body = body.child(format!(
                        "{} · {}",
                        p.destination_fingerprint.as_deref().unwrap_or(""),
                        p.reason.as_deref().unwrap_or(if p.authenticated {
                            "直连已核验"
                        } else {
                            "无法直连"
                        })
                    ));
                }
            }
        }
        if matches!(self.action, Action::Extract { .. }) {
            body = body.child(self.field(
                "file-extract-destination",
                "解压目标目录",
                &self.destination,
            ));
        }
        if matches!(self.action, Action::Transfer { .. }) {
            body = body
                .child(
                    Select::new("file-transfer-kind", "类型")
                        .value(if self.directory { "directory" } else { "file" })
                        .options([
                            SelectOption::new("file", "文件"),
                            SelectOption::new("directory", "目录"),
                        ])
                        .disabled(self.locked())
                        .on_value_change(cx.listener(|p, v: &SharedString, w, cx| {
                            p.directory = v == "directory";
                            p.local.update(cx, |i, cx| i.set_value("", w, cx));
                            p.plan = None;
                            cx.notify();
                        })),
                )
                .child(self.field("file-transfer-remote", "远程路径", &self.remote))
                .child(self.field("file-transfer-local", "本地路径", &self.local))
                .child(
                    Button::new("file-transfer-choose")
                        .variant(ButtonVariant::Secondary)
                        .label("选择本地路径")
                        .disabled(self.locked())
                        .on_click(cx.listener(|p, _, w, cx| p.choose(false, w, cx))),
                );
        }
        let mut policies = vec![
            SelectOption::new("ask", "询问"),
            SelectOption::new("skip", "跳过"),
            SelectOption::new("replace", "覆盖"),
        ];
        if !matches!(self.action, Action::Extract { .. }) {
            policies.push(SelectOption::new("keep_both", "保留两者"));
        }
        body.child(
            Select::new("file-conflict-policy", "同名冲突")
                .value(policy_key(self.conflict))
                .options(policies)
                .disabled(self.locked())
                .on_value_change(cx.listener(|p, v: &SharedString, _, cx| {
                    p.conflict = policy(v);
                    p.plan = None;
                    cx.notify();
                })),
        )
        .into_any_element()
    }
}
impl Render for OperationDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_3().text_sm();
        if self.busy {
            body = body.child("正在处理…");
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        body = match &self.action {
            Action::Properties(_) => body.child(self.properties(cx)),
            Action::Editor(t) => body
                .child(t.path.clone())
                .child(self.field(
                    "file-editor-executable",
                    "编辑器可执行文件",
                    &self.executable,
                ))
                .child(
                    Button::new("file-choose-editor")
                        .variant(ButtonVariant::Secondary)
                        .label("选择编辑器")
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.choose(true, w, cx))),
                )
                .child(
                    arc_gpui::ui::Checkbox::new("file-auto-upload")
                        .label("保存后自动回传")
                        .checked(self.auto_upload)
                        .disabled(self.busy)
                        .on_checked_change(cx.listener(|p, v, _, cx| {
                            p.auto_upload = *v == arc_gpui::ui::CheckboxState::Checked;
                            cx.notify();
                        })),
                ),
            _ => body.child(self.options(cx)),
        };
        if let Some(plan) = &self.plan {
            body = body.children(plan.details.iter().map(|s| div().child(s.clone())));
            if plan.blocked {
                body = body.child("存在冲突，请选择冲突策略并重新预览。");
            }
        }
        if self.submitted > 0 {
            body = body.child(format!("已入队：{}", self.submitted));
        }
        let weak = cx.entity().downgrade();
        let editor = matches!(self.action, Action::Editor(_));
        let mut footer = div().flex().justify_end().gap_2().child(
            Button::new("file-operation-close")
                .variant(ButtonVariant::Secondary)
                .label("关闭")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| p.close(w, cx))),
        );
        if editor {
            footer = footer.child(
                Button::new("file-editor-launch")
                    .label("打开编辑器")
                    .disabled(self.busy || self.executable.read(cx).value().is_empty())
                    .on_click(cx.listener(|p, _, w, cx| p.launch_editor(w, cx))),
            );
        } else {
            footer = footer
                .child(
                    Button::new("file-operation-preview")
                        .variant(ButtonVariant::Secondary)
                        .label("预览")
                        .disabled(self.locked())
                        .on_click(cx.listener(|p, _, w, cx| p.preview(w, cx))),
                )
                .child(
                    Button::new("file-operation-confirm")
                        .label("确认入队")
                        .disabled(self.busy || self.plan.as_ref().is_none_or(|p| p.blocked))
                        .on_click(cx.listener(|p, _, w, cx| p.confirm(w, cx))),
                );
        }
        arc_controls::Dialog::new(
            "file-operation-dialog",
            self.title(),
            body,
            self.focus.clone(),
            move |w, cx| {
                let _ = weak.update(cx, |p, cx| p.close(w, cx));
            },
        )
        .width(640.)
        .open(self.open)
        .busy(self.busy)
        .footer(footer)
    }
}
pub(super) fn policy_key(p: FileConflictPolicy) -> &'static str {
    match p {
        FileConflictPolicy::Ask => "ask",
        FileConflictPolicy::Skip => "skip",
        FileConflictPolicy::Replace => "replace",
        FileConflictPolicy::KeepBoth => "keep_both",
    }
}
fn policy(s: &str) -> FileConflictPolicy {
    match s {
        "skip" => FileConflictPolicy::Skip,
        "replace" => FileConflictPolicy::Replace,
        "keep_both" => FileConflictPolicy::KeepBoth,
        _ => FileConflictPolicy::Ask,
    }
}
fn timestamp(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms.min(i64::MAX as u64) as i64)
        .map(|t| t.to_string())
        .unwrap_or_else(|_| "未知".into())
}
fn kind(k: deepagent_ssh::RemoteFileKind) -> &'static str {
    use deepagent_ssh::RemoteFileKind as K;
    match k {
        K::File => "文件",
        K::Directory => "目录",
        K::Symlink => "符号链接",
        K::Other => "其他",
        K::Unknown => "未知",
    }
}
