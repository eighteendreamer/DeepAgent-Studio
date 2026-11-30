use super::*;
use crate::backend::terminal::State;
use crate::features::terminal::layout::{Direction, MAX_TABS};
impl Workspace {
    pub fn add(&mut self, direction: Option<Direction>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = self.specs.iter().find(|s| s.id == self.focused).cloned() else {
            if self.tabs.is_empty() {
                self.add_at(
                    self.default_connection.0.clone(),
                    self.default_connection.1,
                    String::new(),
                    None,
                    w,
                    cx,
                );
            }
            return;
        };
        let Some(generation) = self.generations.get(&self.focused).copied() else {
            return;
        };
        self.add_at(spec.connection_id, generation, spec.cwd, direction, w, cx);
    }
    pub fn add_at(
        &mut self,
        connection_id: String,
        generation: u64,
        cwd: String,
        direction: Option<Direction>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.retired || self.prompt.is_some() {
            return;
        }
        if !self.ready {
            self.fail("终端布局尚未读取成功，请稍后重试".into(), w, cx);
            return;
        }
        if self.tabs.len() >= MAX_TABS {
            self.fail("最多打开 24 个终端标签".into(), w, cx);
            return;
        }
        let id = layout::identity();
        let pane = self
            .layout
            .pane_for(&self.focused)
            .unwrap_or(self.layout.panes()[0].id())
            .to_string();
        let mut next = self.layout.clone();
        let result = if let Some(direction) = direction {
            next.split(&pane, direction, id.clone())
        } else if next.append(&pane, id.clone()) {
            Ok(())
        } else {
            Err("终端分栏已更换".into())
        };
        if let Err(e) = result {
            self.fail(e, w, cx);
            return;
        }
        let spec = TabSpec {
            id: id.clone(),
            connection_id,
            name: format!("终端 {}", self.specs.len() + 1),
            cwd,
        };
        let view = self.mount(&spec, generation, w, cx);
        self.specs.push(spec);
        self.tabs.insert(id.clone(), view);
        self.generations.insert(id.clone(), generation);
        self.layout = next;
        self.focused = id;
        self.changed(w, cx);
    }
    fn mount(
        &self,
        spec: &TabSpec,
        generation: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<LiveTerminal> {
        let view = cx.new(|cx| {
            LiveTerminal::new_at(
                spec.connection_id.clone(),
                generation,
                spec.cwd.clone(),
                w,
                cx,
            )
        });
        view.update(cx, |p, cx| p.workspace_visibility(false, false, w, cx));
        self.observe_terminal(spec.id.clone(), &view, w, cx);
        view
    }
    pub fn focus_tab(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.retired || self.busy || !self.tabs.contains_key(id) || self.prompt.is_some() {
            return;
        }
        self.focused = id.into();
        self.layout.activate(id);
        self.changed(w, cx);
    }
    pub fn move_tab(
        &mut self,
        id: &str,
        pane: &str,
        before: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.retired || !self.ready || self.prompt.is_some() {
            return;
        }
        match self.layout.move_tab(id, pane, before) {
            Ok(layout) => {
                self.layout = layout;
                self.focused = id.into();
                self.changed(w, cx);
            }
            Err(e) => self.fail(e, w, cx),
        }
    }
    pub fn reopen(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.retired || self.prompt.is_some() {
            return;
        }
        let Some(view) = self.tabs.get(id).filter(|v| v.read(cx).stopped()) else {
            return;
        };
        view.update(cx, |p, cx| p.close(w, cx));
        let Some(spec) = self.specs.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let generation = self.generations[id];
        let view = self.mount(&spec, generation, w, cx);
        self.tabs.insert(id.into(), view);
        self.focused = id.into();
        self.layout.activate(id);
        self.sync_visibility(w, cx);
        cx.notify();
    }
    pub fn request_close(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.contains_key(&id) || self.busy || self.retired {
            return;
        }
        self.open_prompt(Prompt::Close(id), w, cx);
    }
    pub fn confirm_close(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.contains_key(id) {
            return;
        }
        let layout = self.layout.clone().remove(id).unwrap_or_else(Node::empty);
        if let Some(view) = self.tabs.remove(id) {
            view.update(cx, |p, cx| p.close(w, cx));
        }
        self.generations.remove(id);
        self.specs.retain(|s| s.id != id);
        self.layout = layout;
        if self.focused == id {
            self.focused = self
                .layout
                .active_tabs()
                .first()
                .copied()
                .unwrap_or_default()
                .into();
        }
        self.changed(w, cx);
    }
    pub fn restore(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self.retired
            || !self.ready
            || self
                .tabs
                .values()
                .any(|v| v.read(cx).state() == State::Locked)
        {
            return;
        }
        let Some(saved) = self.saved.clone() else {
            return;
        };
        if let Err(e) = saved.validate() {
            self.fail(e, w, cx);
            return;
        }
        self.busy = true;
        let requested = saved.remap();
        let specs = requested.tabs.clone();
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime.block_on(async {
                    let mut generations = BTreeMap::new();
                    for spec in specs {
                        let details = s
                            .ext
                            .ssh()
                            .connection_details(&spec.connection_id)
                            .await
                            .map_err(|e| format!("{}：{e}", spec.name))?;
                        generations.insert(spec.id, details.transport_generation);
                    }
                    Ok(generations)
                })
            },
            move |p, result, w, cx| {
                p.busy = false;
                if p.retired {
                    return;
                }
                match result {
                    Ok(generations) => {
                        if p.tabs.values().any(|v| v.read(cx).state() == State::Locked) {
                            p.fail("请先解锁所有终端，再恢复布局".into(), w, cx);
                            return;
                        }
                        for view in p.tabs.values() {
                            view.update(cx, |p, cx| p.close(w, cx));
                        }
                        p.tabs.clear();
                        p.splits.clear();
                        p.generations = generations;
                        p.layout = requested.layout;
                        p.specs = requested.tabs;
                        p.focused = p
                            .layout
                            .active_tabs()
                            .first()
                            .copied()
                            .unwrap_or_default()
                            .into();
                        p.saved = None;
                        for spec in &p.specs {
                            let view = p.mount(spec, p.generations[&spec.id], w, cx);
                            p.tabs.insert(spec.id.clone(), view);
                        }
                        p.close_prompt(w, cx);
                        p.changed(w, cx);
                    }
                    Err(e) => p.fail(e, w, cx),
                }
            },
        );
    }
}
