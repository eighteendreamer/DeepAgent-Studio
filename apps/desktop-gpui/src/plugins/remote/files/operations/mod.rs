mod actions;
mod view;
use crate::backend::{
    self,
    file_ops::{Plan, Selection, Target},
};
use deepagent_ssh::{FileConflictPolicy, FileTransferDirection, ServerCopyMethod};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
#[derive(Clone)]
pub enum Action {
    Copy {
        source: Selection,
        destination: Selection,
    },
    Properties(Target),
    Extract {
        target: Target,
        directory: String,
    },
    Editor(Target),
    Transfer {
        target: Target,
        direction: FileTransferDirection,
    },
}
pub struct Closed;
pub(super) struct OperationDialog {
    pub action: Action,
    pub destination: Entity<InputState>,
    pub local: Entity<InputState>,
    pub remote: Entity<InputState>,
    pub executable: Entity<InputState>,
    pub mode: Entity<InputState>,
    pub conflict: FileConflictPolicy,
    pub method: ServerCopyMethod,
    pub recursive: bool,
    pub auto_upload: bool,
    pub directory: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub plan: Option<Plan>,
    pub submitted: usize,
    pub focus: FocusHandle,
    pub open: bool,
    pub metadata: Option<deepagent_ssh::RemoteFileMetadata>,
    pub canonical: Option<String>,
    pub probe: Option<deepagent_ssh::DirectCopyProbe>,
}
impl EventEmitter<Closed> for OperationDialog {}
impl OperationDialog {
    pub fn new(action: Action, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |value: String, w: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(w, cx).default_value(value))
        };
        let destination = match &action {
            Action::Extract { directory, .. } => directory.clone(),
            _ => String::new(),
        };
        let remote = match &action {
            Action::Transfer { target, .. } => target.path.clone(),
            _ => String::new(),
        };
        let mut p = Self {
            action,
            destination: input(destination, w, cx),
            local: input(String::new(), w, cx),
            remote: input(remote, w, cx),
            executable: input(String::new(), w, cx),
            mode: input("0644".into(), w, cx),
            conflict: FileConflictPolicy::Ask,
            method: ServerCopyMethod::Relay,
            recursive: false,
            auto_upload: false,
            directory: false,
            busy: false,
            open: true,
            error: None,
            plan: None,
            submitted: 0,
            focus: cx.focus_handle(),
            metadata: None,
            canonical: None,
            probe: None,
        };
        for field in [&p.destination, &p.local, &p.remote, &p.mode] {
            cx.subscribe(field, |p, _, e, cx| {
                if matches!(e, InputEvent::Change) {
                    p.plan = None;
                    cx.notify();
                }
            })
            .detach();
        }
        p.focus.focus(w, cx);
        if let Action::Properties(target) = p.action.clone() {
            p.busy = true;
            backend::run(
                w,
                cx,
                move |s| backend::file_ops::metadata(s, target),
                |p, r, w, cx| {
                    p.busy = false;
                    match r {
                        Ok(m) => {
                            p.mode.update(cx, |i, cx| {
                                i.set_value(
                                    format!("{:04o}", m.permissions.unwrap_or(0o644) & 0o7777),
                                    w,
                                    cx,
                                )
                            });
                            p.metadata = Some(m);
                        }
                        Err(e) => p.fail(e, w, cx),
                    }
                },
            );
        }
        if matches!(p.action, Action::Editor(_)) {
            backend::run(
                w,
                cx,
                |s| s.ui_preferences::<String>("remote.editor.executable"),
                |p, r, w, cx| match r {
                    Ok(v) => {
                        if p.executable.read(cx).value().is_empty() {
                            p.executable.update(cx, |i, cx| i.set_value(v, w, cx));
                        }
                    }
                    Err(e) => p.fail(e, w, cx),
                },
            );
        }
        p
    }
    pub fn fail(&mut self, e: String, w: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(e.clone());
        crate::feedback::error(e, w, cx);
        cx.notify();
    }
    pub fn title(&self) -> &'static str {
        match self.action {
            Action::Copy { .. } => "复制文件",
            Action::Properties(_) => "文件属性",
            Action::Extract { .. } => "安全解压",
            Action::Editor(_) => "外部编辑",
            Action::Transfer {
                direction: FileTransferDirection::Upload,
                ..
            } => "上传",
            Action::Transfer { .. } => "下载",
        }
    }
    pub fn locked(&self) -> bool {
        self.busy || self.submitted > 0 || !self.open
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.open {
            return;
        }
        self.open = false;
        use arc_gpui::tokens::ActiveArcTheme as _;
        let delay = cx.arc_theme().motion.duration.fast;
        cx.spawn_in(w, async move |p, cx| {
            cx.background_executor().timer(delay).await;
            let _ = p.update(cx, |_, cx| cx.emit(Closed));
        })
        .detach();
        cx.notify();
    }
    pub fn target(&self) -> Option<Target> {
        match &self.action {
            Action::Properties(t)
            | Action::Editor(t)
            | Action::Transfer { target: t, .. }
            | Action::Extract { target: t, .. } => Some(t.clone()),
            _ => None,
        }
    }
}
