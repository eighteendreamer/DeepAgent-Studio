use crate::backend;
use deepagent_app_core::{
    dto::ProjectDto,
    project_service::{
        ActionIcon, ActionPlatform, EnvironmentAction, EnvironmentScripts, EnvironmentSnapshot,
        ProjectEnvironment,
    },
};
use gpui_kit::{
    component::input::{InputEvent, InputState, TextareaState},
    *,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Route {
    List,
    Detail,
    Edit,
}
pub(super) struct ActionEditor {
    pub id: String,
    icon: ActionIcon,
    platform: ActionPlatform,
    pub name: Entity<InputState>,
    pub script: Entity<TextareaState>,
}
pub struct EnvironmentPage {
    pub(super) route: Route,
    pub(super) projects: Vec<ProjectDto>,
    pub(super) selected: Option<ProjectDto>,
    pub(super) snapshot: EnvironmentSnapshot,
    pub(super) busy: bool,
    pub(super) loaded: bool,
    pub(super) error: Option<String>,
    pub(super) name: Entity<InputState>,
    pub(super) scripts: [[Entity<TextareaState>; 4]; 2],
    pub(super) platform: [usize; 2],
    pub(super) actions: Vec<ActionEditor>,
}
impl EnvironmentPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            route: Route::List,
            projects: Vec::new(),
            selected: None,
            snapshot: EnvironmentSnapshot::default(),
            busy: false,
            loaded: false,
            error: None,
            name: cx.new(|cx| InputState::new(w, cx)),
            scripts: std::array::from_fn(|_| {
                std::array::from_fn(|index| {
                    cx.new(|cx| {
                        TextareaState::new(w, cx)
                            .rows(5)
                            .soft_wrap(true)
                            .placeholder(if index == 0 {
                                ""
                            } else {
                                "输入此平台的专用脚本"
                            })
                    })
                })
            }),
            platform: [0; 2],
            actions: Vec::new(),
        };
        cx.subscribe(&p.name, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        for states in &p.scripts {
            for state in states {
                cx.subscribe(state, |_, _, e, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify()
                    }
                })
                .detach();
            }
        }
        p.load(w, cx);
        p
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.route == Route::Edit {
            return;
        }
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            |s| {
                s.ext
                    .projects
                    .list()
                    .map_err(|e| format!("读取项目列表失败：{e}"))
            },
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(projects) => {
                        p.projects = projects;
                        p.loaded = true;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    pub(super) fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.route = route;
        self.error = None;
        cx.notify();
    }
    pub(super) fn select(&mut self, project: ProjectDto, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let path = project.path.clone();
        self.selected = Some(project);
        self.snapshot = EnvironmentSnapshot::default();
        self.route = Route::Detail;
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| s.ext.projects.environment(&path).map_err(|e| e.to_string()),
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(value) => p.snapshot = value,
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    pub(super) fn begin_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() {
            return;
        }
        let Some(project) = self.selected.as_ref() else {
            return;
        };
        let value = self
            .snapshot
            .value
            .clone()
            .unwrap_or_else(|| ProjectEnvironment {
                name: project.name.clone(),
                ..Default::default()
            });
        self.name.update(cx, |s, cx| s.set_value(value.name, w, cx));
        for (kind, scripts) in [value.setup, value.cleanup].into_iter().enumerate() {
            for (i, text) in [
                scripts.default,
                scripts.macos,
                scripts.linux,
                scripts.windows,
            ]
            .into_iter()
            .enumerate()
            {
                self.scripts[kind][i].update(cx, |s, cx| s.set_value(text, w, cx));
            }
        }
        self.actions = value
            .actions
            .into_iter()
            .map(|a| Self::action_editor(a, w, cx))
            .collect();
        self.platform = [0; 2];
        self.route = Route::Edit;
        cx.notify();
    }
    pub(super) fn draft(&self, cx: &App) -> ProjectEnvironment {
        let scripts = |kind: usize| EnvironmentScripts {
            default: self.scripts[kind][0].read(cx).value().to_string(),
            macos: self.scripts[kind][1].read(cx).value().to_string(),
            linux: self.scripts[kind][2].read(cx).value().to_string(),
            windows: self.scripts[kind][3].read(cx).value().to_string(),
        };
        ProjectEnvironment {
            name: self.name.read(cx).value().to_string(),
            setup: scripts(0),
            cleanup: scripts(1),
            actions: self
                .actions
                .iter()
                .map(|a| EnvironmentAction {
                    id: a.id.clone(),
                    icon: a.icon,
                    platform: a.platform,
                    name: a.name.read(cx).value().to_string(),
                    script: a.script.read(cx).value().to_string(),
                })
                .collect(),
        }
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        let Some(saved) = &self.snapshot.value else {
            return true;
        };
        if self.name.read(cx).value().as_ref() != saved.name
            || self.actions.len() != saved.actions.len()
        {
            return true;
        }
        for (kind, scripts) in [&saved.setup, &saved.cleanup].into_iter().enumerate() {
            for (index, text) in [
                &scripts.default,
                &scripts.macos,
                &scripts.linux,
                &scripts.windows,
            ]
            .into_iter()
            .enumerate()
            {
                if self.scripts[kind][index].read(cx).value().as_ref() != text {
                    return true;
                }
            }
        }
        self.actions
            .iter()
            .zip(&saved.actions)
            .any(|(draft, saved)| {
                draft.id != saved.id
                    || draft.name.read(cx).value().as_ref() != saved.name
                    || draft.script.read(cx).value().as_ref() != saved.script
            })
    }
    pub(super) fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.changed(cx) {
            return;
        }
        let Some(project) = self.selected.as_ref() else {
            return;
        };
        let path = project.path.clone();
        let revision = self.snapshot.revision;
        let value = self.draft(cx);
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| {
                s.ext
                    .projects
                    .save_environment(&path, revision, value)
                    .map_err(|e| e.to_string())
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(snapshot) => {
                        p.snapshot = snapshot;
                        p.route = Route::Detail;
                        crate::feedback::success("环境配置已保存", w, cx);
                    }
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                    }
                }
            },
        );
        cx.notify();
    }
    fn action_editor(
        action: EnvironmentAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> ActionEditor {
        let name = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("操作名称")
                .default_value(action.name)
        });
        let script = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(3)
                .soft_wrap(true)
                .placeholder("输入操作脚本")
                .default_value(action.script)
        });
        cx.subscribe(&name, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        cx.subscribe(&script, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        ActionEditor {
            id: action.id,
            icon: action.icon,
            platform: action.platform,
            name,
            script,
        }
    }
    pub(super) fn add_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.actions.push(Self::action_editor(
            EnvironmentAction::new(String::new(), String::new()),
            w,
            cx,
        ));
        cx.notify();
    }
}
