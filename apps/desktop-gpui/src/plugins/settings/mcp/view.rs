use super::{
    super::{controls as ui, copy},
    editor::Editor,
};
use crate::backend::{self, mcp};
use gpui_kit::{prelude::*, *};
use std::collections::{BTreeMap, BTreeSet};
pub struct McpPage {
    pub(super) servers: Vec<mcp::Server>,
    pub(super) statuses: BTreeMap<String, mcp::Status>,
    pub(super) expanded: BTreeSet<String>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) editor: Option<Entity<Editor>>,
}
impl McpPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            servers: Vec::new(),
            statuses: BTreeMap::new(),
            expanded: BTreeSet::new(),
            busy: false,
            error: None,
            editor: None,
        };
        p.load(w, cx);
        p
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(w, cx, mcp::list, |p, r, _, _| {
            p.busy = false;
            match r {
                Ok(s) => {
                    p.servers = s;
                    p.error = None;
                }
                Err(e) => p.error = Some(e),
            }
        });
    }
    pub(super) fn open(&mut self, server: mcp::Server, w: &mut Window, cx: &mut Context<Self>) {
        let parent = cx.entity().downgrade();
        self.editor = Some(cx.new(|cx| Editor::new(server, parent, w, cx)));
        cx.notify();
    }
    pub(super) fn refresh_status(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(w, cx, mcp::status, |p, r, _, _| {
            p.busy = false;
            match r {
                Ok(s) => {
                    p.statuses = s.into_iter().map(|s| (s.name.clone(), s)).collect();
                    p.error = None;
                }
                Err(e) => p.error = Some(e),
            }
        });
        cx.notify();
    }
    pub(super) fn change(
        &mut self,
        name: String,
        enabled: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        let key = name.clone();
        backend::run(
            w,
            cx,
            move |s| {
                if let Some(on) = enabled {
                    mcp::enable(s, &name, on)?;
                } else {
                    mcp::remove(s, &name)?;
                }
                mcp::list(s)
            },
            move |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(s) => {
                        p.servers = s;
                        p.statuses.remove(&key);
                        p.error = None;
                    }
                    Err(e) => {
                        p.error = Some(e);
                        crate::feedback::error("MCP 配置未保存", w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
}
impl Render for McpPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(editor) = &self.editor {
            return div().size_full().child(editor.clone());
        }
        div().size_full().child(
            ui::page("settings-mcp", copy::text("settings.mcp.title"), cx).child(self.list(cx)),
        )
    }
}
