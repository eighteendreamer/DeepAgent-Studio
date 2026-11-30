//! One retained terminal per tab. Arc owns divider state; the model owns only layout topology.
mod actions;
mod dialogs;
#[cfg(test)]
mod tests;
mod view;
use crate::{
    backend,
    features::terminal::{
        layout::{self, Node, Saved, TabSpec},
        live::LiveTerminal,
    },
};
use gpui_kit::{prelude::*, *};
use std::collections::BTreeMap;
pub(super) struct Workspace {
    scope: String,
    default_connection: (String, u64),
    specs: Vec<TabSpec>,
    tabs: BTreeMap<String, Entity<LiveTerminal>>,
    generations: BTreeMap<String, u64>,
    layout: Node,
    focused: String,
    splits: BTreeMap<String, Entity<arc_resizable::ResizableState>>,
    saved: Option<Saved>,
    persisted: Option<String>,
    ready: bool,
    loading: bool,
    saving: bool,
    dirty: bool,
    save_revision: u64,
    busy: bool,
    retired: bool,
    visible: bool,
    prompt: Option<Prompt>,
    prompt_open: bool,
    prompt_revision: u64,
    prompt_focus: FocusHandle,
    error: Option<String>,
}
#[derive(Clone)]
enum Prompt {
    Close(String),
    Restore,
}
impl Workspace {
    pub fn new(key: (String, u64), w: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = layout::identity();
        let spec = TabSpec {
            id: id.clone(),
            connection_id: key.0.clone(),
            name: "终端".into(),
            cwd: String::new(),
        };
        let view = cx.new(|cx| LiveTerminal::new(key.0.clone(), key.1, w, cx));
        view.update(cx, |p, cx| p.workspace_visibility(true, true, w, cx));
        let mut p = Self {
            scope: key.0.clone(),
            default_connection: key.clone(),
            specs: vec![spec],
            tabs: BTreeMap::from([(id.clone(), view.clone())]),
            generations: BTreeMap::from([(id.clone(), key.1)]),
            layout: Node::pane(id.clone()),
            focused: id.clone(),
            splits: BTreeMap::new(),
            saved: None,
            persisted: None,
            ready: false,
            loading: false,
            saving: false,
            dirty: false,
            save_revision: 0,
            busy: false,
            retired: false,
            visible: true,
            prompt: None,
            prompt_open: false,
            prompt_revision: 0,
            prompt_focus: cx.focus_handle(),
            error: None,
        };
        p.observe_terminal(id, &view, w, cx);
        p.read_layout(w, cx);
        p
    }
    fn read_layout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.retired {
            return;
        }
        self.loading = true;
        self.ready = false;
        let scope = self.scope.clone();
        backend::run(
            w,
            cx,
            move |s| backend::terminal_layout::load(s, scope),
            |p, result, w, cx| {
                p.loading = false;
                if p.retired {
                    return;
                }
                match result {
                    Ok(loaded) => {
                        p.ready = true;
                        p.saved = loaded.saved;
                        p.persisted = loaded.body;
                        p.error = None;
                    }
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
    fn observe_terminal(
        &self,
        id: String,
        view: &Entity<LiveTerminal>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = view.read(cx).focus_handle(cx);
        let tab = id.clone();
        cx.on_focus_in(&focus, w, move |p, w, cx| {
            if !p.retired && p.tabs.contains_key(&tab) && p.focused != tab {
                p.focused = tab.clone();
                p.sync_visibility(w, cx);
                cx.notify();
            }
        })
        .detach();
        cx.observe(view, move |p, _, cx| {
            if p.visible && p.layout.active_tabs().contains(&id.as_str()) {
                cx.notify();
            }
        })
        .detach();
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        if !visible {
            self.prompt = None;
            self.prompt_open = false;
            self.prompt_revision += 1;
        }
        self.sync_visibility(w, cx);
        if visible {
            cx.notify();
        }
    }
    pub fn retire(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.retired = true;
        self.visible = false;
        self.prompt_revision += 1;
        self.save_revision += 1;
        self.prompt = None;
        for view in self.tabs.values() {
            view.update(cx, |p, cx| p.close(w, cx));
        }
    }
    fn fail(&mut self, error: String, w: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(error.clone());
        if self.visible {
            crate::feedback::error(error, w, cx);
        }
        cx.notify();
    }
    fn snapshot(&self) -> Saved {
        Saved {
            version: 1,
            tabs: self.specs.clone(),
            layout: self.layout.clone(),
        }
    }
    fn sync_visibility(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let active = self.layout.active_tabs();
        for (id, view) in &self.tabs {
            view.update(cx, |p, cx| {
                p.workspace_visibility(
                    self.visible && active.contains(&id.as_str()),
                    self.focused == *id,
                    w,
                    cx,
                )
            });
        }
    }
    fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        fn collect(node: &Node, ids: &mut std::collections::BTreeSet<String>) {
            if let Node::Split {
                id, first, second, ..
            } = node
            {
                ids.insert(id.clone());
                collect(first, ids);
                collect(second, ids);
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        collect(&self.layout, &mut ids);
        self.splits.retain(|id, _| ids.contains(id));
        self.sync_visibility(w, cx);
        self.schedule_save(w, cx);
    }
    fn schedule_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.save_revision += 1;
        let revision = self.save_revision;
        cx.spawn_in(w, async move |p, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let _ = p.update_in(cx, |p, w, cx| {
                if !p.retired && p.save_revision == revision {
                    p.persist(w, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
    fn persist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready || self.retired {
            return;
        }
        self.dirty = true;
        if self.saving {
            return;
        }
        self.saving = true;
        self.dirty = false;
        let scope = self.scope.clone();
        let saved = self.snapshot();
        let expected = self.persisted.clone();
        backend::run(
            w,
            cx,
            move |s| backend::terminal_layout::save(s, scope, saved, expected),
            |p, result, w, cx| {
                p.saving = false;
                match result {
                    Ok(body) => p.persisted = Some(body),
                    Err(e) => {
                        p.ready = false;
                        p.fail(e, w, cx);
                    }
                }
                if p.dirty && !p.retired {
                    p.persist(w, cx);
                }
            },
        );
    }
}
