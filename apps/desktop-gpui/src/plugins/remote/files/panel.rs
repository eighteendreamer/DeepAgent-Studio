use super::{
    model::{self, Saved},
    OpenTerminal,
};
use crate::backend::{
    self,
    files::{FileEndpoint, Listing},
};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct FilePanel {
    pub side: &'static str,
    pub endpoint: FileEndpoint,
    pub connections: Vec<deepagent_ssh::SshConnectionDto>,
    pub address: Entity<InputState>,
    pub filter: Entity<InputState>,
    pub endpoint_search: Entity<InputState>,
    pub listing: Option<Listing>,
    pub visible: Vec<usize>,
    pub selected: BTreeSet<String>,
    pub scroll: UniformListScrollHandle,
    pub list_focus: FocusHandle,
    focused_row: Option<usize>,
    pub(super) context_row: Option<usize>,
    pub saved: BTreeMap<String, Saved>,
    pub busy: bool,
    pub error: Option<String>,
    pub ready: bool,
    revision: u64,
    retired: bool,
    saving: bool,
    dirty: bool,
    in_flight: bool,
    pending: Option<(String, Option<usize>)>,
}
impl EventEmitter<OpenTerminal> for FilePanel {}
impl EventEmitter<super::Requested> for FilePanel {}
impl EventEmitter<super::PanelInteracted> for FilePanel {}
impl FilePanel {
    pub(super) fn menu_revision(&self) -> u64 {
        self.revision
    }
    pub(super) fn context_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.retired || self.busy || self.error.is_some() {
            return;
        }
        let Some(entry) = self
            .listing
            .as_ref()
            .and_then(|l| l.files.entries.get(index))
        else {
            return;
        };
        if !self.selected.contains(&entry.path) {
            self.select(index, false, cx);
        } else {
            self.focused_row = Some(index);
            cx.emit(super::PanelInteracted);
        }
        self.context_row = Some(index);
        cx.notify();
    }
    pub fn selection(&self) -> Option<backend::file_ops::Selection> {
        if self.retired || self.busy || self.error.is_some() {
            return None;
        }
        let l = self.listing.as_ref()?;
        Some(backend::file_ops::Selection {
            endpoint: self.endpoint.clone(),
            generation: l.generation,
            cwd: l.files.path.clone(),
            entries: l
                .files
                .entries
                .iter()
                .filter(|e| self.selected.contains(&e.path))
                .map(|e| backend::file_ops::Entry {
                    name: e.name.clone(),
                    path: e.path.clone(),
                    directory: e.is_dir,
                    symlink: e.is_symlink,
                })
                .collect(),
        })
    }
    pub fn new(
        side: &'static str,
        endpoint: FileEndpoint,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let p = Self {
            side,
            endpoint,
            connections: vec![],
            address: cx.new(|cx| InputState::new(w, cx).placeholder("目录路径")),
            filter: cx.new(|cx| InputState::new(w, cx).placeholder("搜索文件")),
            endpoint_search: cx.new(|cx| InputState::new(w, cx).placeholder("搜索端点")),
            listing: None,
            visible: vec![],
            selected: BTreeSet::new(),
            scroll: UniformListScrollHandle::new(),
            list_focus: cx.focus_handle(),
            focused_row: None,
            context_row: None,
            saved: BTreeMap::new(),
            busy: true,
            error: None,
            ready: false,
            revision: 0,
            retired: false,
            saving: false,
            dirty: false,
            in_flight: false,
            pending: None,
        };
        cx.subscribe_in(&p.address, w, |p, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                p.load(p.address.read(cx).value().to_string(), None, w, cx);
            }
        })
        .detach();
        cx.subscribe(&p.filter, |p, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                p.reorder(cx);
                p.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&p.endpoint_search, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        backend::run(
            w,
            cx,
            move |s| s.ui_preferences::<BTreeMap<String, Saved>>(pref_key(side)),
            |p, result, w, cx| {
                if p.retired {
                    return;
                }
                p.ready = true;
                match result {
                    Ok(mut saved) => {
                        for state in saved.values_mut() {
                            state.validate();
                        }
                        p.saved = saved;
                    }
                    Err(e) => crate::feedback::error(e, w, cx),
                }
                let initial = p.state().path().map(str::to_string);
                match initial.or_else(|| match p.endpoint {
                    FileEndpoint::Local => None,
                    _ => Some(".".into()),
                }) {
                    Some(path) => p.load(path, None, w, cx),
                    None => p.load_initial_local(w, cx),
                }
            },
        );
        p
    }
    pub fn state(&self) -> Saved {
        self.saved
            .get(&model::endpoint_key(&self.endpoint))
            .cloned()
            .unwrap_or_default()
    }
    pub fn retire(&mut self, cx: &mut Context<Self>) {
        self.retired = true;
        self.revision += 1;
        self.busy = false;
        self.pending = None;
        cx.notify();
    }
    pub fn switch(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let endpoint = if key == "local" {
            FileEndpoint::Local
        } else if let Some(id) = key
            .strip_prefix("ssh:")
            .filter(|id| self.connections.iter().any(|c| c.id == *id))
        {
            FileEndpoint::Ssh {
                connection_id: id.into(),
            }
        } else {
            return;
        };
        if endpoint == self.endpoint {
            return;
        }
        self.endpoint = endpoint;
        self.revision += 1;
        self.listing = None;
        self.visible.clear();
        self.selected.clear();
        self.scroll = UniformListScrollHandle::new();
        self.filter.update(cx, |s, cx| s.set_value("", w, cx));
        let path = match self.state().path().map(str::to_string) {
            Some(path) => path,
            None if self.endpoint == FileEndpoint::Local => {
                self.load_initial_local(w, cx);
                return;
            }
            None => ".".into(),
        };
        self.address
            .update(cx, |s, cx| s.set_value(path.clone(), w, cx));
        self.load(path, None, w, cx);
    }
    fn load_initial_local(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.revision += 1;
        let revision = self.revision;
        self.busy = true;
        cx.notify();
        backend::run(
            w,
            cx,
            backend::files::initial_local_path,
            move |p, result, w, cx| {
                if p.retired || p.revision != revision || p.endpoint != FileEndpoint::Local {
                    return;
                }
                match result {
                    Ok(path) => p.load(path, None, w, cx),
                    Err(e) => {
                        p.busy = false;
                        p.error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
            },
        );
    }
    pub fn load(
        &mut self,
        path: String,
        step: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.retired {
            return;
        }
        self.revision += 1;
        if self.in_flight {
            self.pending = Some((path, step));
            self.busy = true;
            self.selected.clear();
            cx.notify();
            return;
        }
        self.in_flight = true;
        let revision = self.revision;
        let endpoint = self.endpoint.clone();
        let expected = endpoint.clone();
        self.busy = true;
        self.error = None;
        self.selected.clear();
        self.focused_row = None;
        cx.notify();
        backend::run(
            w,
            cx,
            move |s| backend::files::list(s, endpoint, path),
            move |p, result, w, cx| {
                p.in_flight = false;
                if p.retired {
                    return;
                }
                if p.revision != revision || p.endpoint != expected {
                    if let Some((path, step)) = p.pending.take() {
                        p.load(path, step, w, cx);
                    }
                    return;
                }
                p.busy = false;
                match result {
                    Ok(listing) => {
                        let path = listing.files.path.clone();
                        p.saved
                            .entry(model::endpoint_key(&p.endpoint))
                            .or_default()
                            .visit(path.clone(), step);
                        p.address.update(cx, |s, cx| s.set_value(path, w, cx));
                        p.listing = Some(listing);
                        p.scroll = UniformListScrollHandle::new();
                        p.reorder(cx);
                        p.persist(w, cx);
                    }
                    Err(e) => {
                        p.error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
            },
        );
    }
    pub fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let path = self
            .listing
            .as_ref()
            .map(|l| l.files.path.clone())
            .unwrap_or_else(|| self.address.read(cx).value().to_string());
        self.load(path, Some(self.state().index), w, cx);
    }
    pub fn step(&mut self, delta: isize, w: &mut Window, cx: &mut Context<Self>) {
        let s = self.state();
        let i = s.index.saturating_add_signed(delta);
        if let Some(path) = s.paths.get(i).filter(|_| i != s.index) {
            self.load(path.clone(), Some(i), w, cx);
        }
    }
    pub fn favorite(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(l) = &self.listing {
            self.saved
                .entry(model::endpoint_key(&self.endpoint))
                .or_default()
                .favorite(l.files.path.clone());
            self.persist(w, cx);
            cx.notify();
        }
    }
    pub fn sort(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.saved
            .entry(model::endpoint_key(&self.endpoint))
            .or_default()
            .sort = model::Sort::parse(key);
        self.reorder(cx);
        self.persist(w, cx);
        cx.notify();
    }
    fn reorder(&mut self, cx: &App) {
        self.context_row = None;
        self.visible = self
            .listing
            .as_ref()
            .map(|l| {
                model::ordered(
                    &l.files.entries,
                    &self.filter.read(cx).value(),
                    self.state().sort,
                )
            })
            .unwrap_or_default();
    }
    pub fn select(&mut self, index: usize, multiple: bool, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() {
            return;
        }
        let Some(e) = self
            .listing
            .as_ref()
            .and_then(|l| l.files.entries.get(index))
        else {
            return;
        };
        let path = e.path.clone();
        self.focused_row = Some(index);
        self.context_row = None;
        cx.emit(super::PanelInteracted);
        if !multiple {
            self.selected.clear();
            self.selected.insert(path);
        } else if !self.selected.remove(&path) {
            self.selected.insert(path);
        }
        cx.notify();
    }
    pub fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.list_focus.is_focused(w) || self.busy || self.error.is_some() {
            return;
        }
        let key = e.keystroke.key.as_str();
        if e.keystroke.modifiers.control && key == "a" {
            if let Some(l) = &self.listing {
                self.selected = self
                    .visible
                    .iter()
                    .map(|i| l.files.entries[*i].path.clone())
                    .collect();
            }
            cx.notify();
        } else if matches!(key, "up" | "down") {
            let current = self
                .focused_row
                .and_then(|row| self.visible.iter().position(|i| *i == row));
            let pos = match current {
                Some(pos) if key == "up" => pos.saturating_sub(1),
                Some(pos) => (pos + 1).min(self.visible.len().saturating_sub(1)),
                None => 0,
            };
            if let Some(&row) = self.visible.get(pos) {
                self.select(row, false, cx);
                self.scroll.scroll_to_item(pos, ScrollStrategy::Top);
            }
        } else if key == "space" {
            if let Some(row) = self.focused_row {
                self.select(row, true, cx);
            }
        } else if key == "enter" {
            if let Some(row) = self.focused_row {
                self.enter(row, w, cx);
            }
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
    }
    pub fn enter(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() {
            return;
        }
        if let Some(e) = self
            .listing
            .as_ref()
            .and_then(|l| l.files.entries.get(index))
            .filter(|e| e.is_dir && !e.is_symlink)
        {
            self.load(e.path.clone(), None, w, cx);
        }
    }
    pub fn copy(&self, path: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() {
            return;
        }
        if let Some(e) = self.listing.as_ref().and_then(|l| {
            l.files
                .entries
                .iter()
                .find(|e| self.selected.contains(&e.path))
        }) {
            let (text, label) = if path {
                (&e.path, "路径已复制")
            } else {
                (&e.name, "文件名已复制")
            };
            crate::feedback::copy_with_notice(text, label, w, cx);
        }
    }
    pub fn open_terminal(&self, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() {
            return;
        }
        if let (FileEndpoint::Ssh { connection_id }, Some(l)) = (&self.endpoint, &self.listing) {
            if let Some(generation) = l.generation {
                cx.emit(OpenTerminal {
                    id: connection_id.clone(),
                    generation,
                    cwd: l.files.path.clone(),
                });
            }
        }
    }
    fn persist(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dirty = true;
        if self.saving {
            return;
        }
        self.saving = true;
        self.dirty = false;
        let snapshot = self.saved.clone();
        let side = self.side;
        backend::run(
            w,
            cx,
            move |s| s.save_ui_preferences(pref_key(side), &snapshot),
            |p, result, w, cx| {
                p.saving = false;
                if let Err(e) = result {
                    crate::feedback::error(e, w, cx);
                }
                if p.dirty {
                    p.persist(w, cx);
                }
            },
        );
    }
}
fn pref_key(side: &str) -> &'static str {
    if side == "left" {
        "remote.files.left"
    } else {
        "remote.files.right"
    }
}
