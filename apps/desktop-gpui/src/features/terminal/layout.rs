//! Native projection of terminalLayout.ts. This owns topology, not divider motion or sessions.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_TABS: usize = 24;
pub const MAX_PANES: usize = 8;
pub const MAX_SAVED_BYTES: usize = 64 * 1024;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Horizontal,
    Vertical,
}
#[derive(Clone, Copy)]
pub enum Direction {
    Left,
    Right,
    Top,
    Bottom,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Pane {
        id: String,
        tabs: Vec<String>,
        active: String,
    },
    Split {
        id: String,
        axis: Axis,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TabSpec {
    pub id: String,
    pub connection_id: String,
    pub name: String,
    pub cwd: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub version: u8,
    pub tabs: Vec<TabSpec>,
    pub layout: Node,
}
pub fn identity() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
impl Node {
    pub fn empty() -> Self {
        Self::Pane {
            id: identity(),
            tabs: vec![],
            active: String::new(),
        }
    }
    pub fn pane(tab: String) -> Self {
        Self::Pane {
            id: identity(),
            active: tab.clone(),
            tabs: vec![tab],
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Pane { id, .. } | Self::Split { id, .. } => id,
        }
    }
    pub fn panes(&self) -> Vec<&Self> {
        match self {
            Self::Pane { .. } => vec![self],
            Self::Split { first, second, .. } => {
                let mut p = first.panes();
                p.extend(second.panes());
                p
            }
        }
    }
    pub fn pane_for(&self, tab: &str) -> Option<&str> {
        self.panes().into_iter().find_map(|p| match p {
            Self::Pane { id, tabs, .. } if tabs.iter().any(|t| t == tab) => Some(id.as_str()),
            _ => None,
        })
    }
    pub fn active_tabs(&self) -> Vec<&str> {
        self.panes()
            .into_iter()
            .filter_map(|p| match p {
                Self::Pane { active, .. } if !active.is_empty() => Some(active.as_str()),
                _ => None,
            })
            .collect()
    }
    pub fn activate(&mut self, tab: &str) -> bool {
        match self {
            Self::Pane { tabs, active, .. } => {
                if tabs.iter().any(|t| t == tab) {
                    *active = tab.into();
                    true
                } else {
                    false
                }
            }
            Self::Split { first, second, .. } => first.activate(tab) || second.activate(tab),
        }
    }
    pub fn append(&mut self, pane: &str, tab: String) -> bool {
        match self {
            Self::Pane { id, tabs, active } if id == pane => {
                *active = tab.clone();
                tabs.push(tab);
                true
            }
            Self::Split { first, second, .. } => {
                first.append(pane, tab.clone()) || second.append(pane, tab)
            }
            _ => false,
        }
    }
    pub fn split(&mut self, pane: &str, direction: Direction, tab: String) -> Result<(), String> {
        if self.panes().len() >= MAX_PANES {
            return Err("最多同时显示 8 个终端分栏".into());
        }
        fn replace(n: &mut Node, pane: &str, d: Direction, tab: &str) -> bool {
            if matches!(n,Node::Pane{id,..} if id==pane) {
                let next = Node::pane(tab.into());
                let old = std::mem::replace(n, next.clone());
                let before = matches!(d, Direction::Left | Direction::Top);
                *n = Node::Split {
                    id: identity(),
                    axis: if matches!(d, Direction::Left | Direction::Right) {
                        Axis::Horizontal
                    } else {
                        Axis::Vertical
                    },
                    ratio: 0.5,
                    first: Box::new(if before { next.clone() } else { old.clone() }),
                    second: Box::new(if before { old } else { next }),
                };
                true
            } else if let Node::Split { first, second, .. } = n {
                replace(first, pane, d, tab) || replace(second, pane, d, tab)
            } else {
                false
            }
        }
        if replace(self, pane, direction, &tab) {
            Ok(())
        } else {
            Err("终端分栏已更换".into())
        }
    }
    pub fn remove(self, tab: &str) -> Option<Self> {
        match self {
            Self::Pane {
                id,
                mut tabs,
                active,
            } => {
                tabs.retain(|t| t != tab);
                if tabs.is_empty() {
                    None
                } else {
                    let active = if tabs.contains(&active) {
                        active
                    } else {
                        tabs[0].clone()
                    };
                    Some(Self::Pane { id, tabs, active })
                }
            }
            Self::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => match (first.remove(tab), second.remove(tab)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (left, right) => left.or(right),
            },
        }
    }
    pub fn move_tab(
        &self,
        tab: &str,
        destination: &str,
        before: Option<&str>,
    ) -> Result<Self, String> {
        let source = self.pane_for(tab).ok_or("终端已关闭")?;
        if !self.panes().iter().any(|p| p.id() == destination) {
            return Err("目标分栏已关闭".into());
        }
        if before == Some(tab) {
            return Ok(self.clone());
        }
        if source == destination {
            fn reorder(n: &mut Node, tab: &str, destination: &str, before: Option<&str>) {
                match n {
                    Node::Pane { id, tabs, active } if id == destination => {
                        tabs.retain(|t| t != tab);
                        let i = before
                            .and_then(|b| tabs.iter().position(|t| t == b))
                            .unwrap_or(tabs.len());
                        tabs.insert(i, tab.into());
                        *active = tab.into();
                    }
                    Node::Split { first, second, .. } => {
                        reorder(first, tab, destination, before);
                        reorder(second, tab, destination, before);
                    }
                    _ => {}
                }
            }
            let mut result = self.clone();
            reorder(&mut result, tab, destination, before);
            return Ok(result);
        }
        let mut result = self.clone().remove(tab).ok_or("目标分栏不存在")?;
        if !result.append(destination, tab.into()) {
            return Err("目标分栏已更换".into());
        }
        if before.is_some() {
            result.move_tab(tab, destination, before)
        } else {
            Ok(result)
        }
    }
    pub fn ratio(&mut self, id: &str, ratio: f32) -> bool {
        match self {
            Self::Split {
                id: node,
                ratio: r,
                first,
                second,
                ..
            } => {
                if node == id && ratio.is_finite() {
                    *r = ratio.clamp(0.15, 0.85);
                    true
                } else {
                    first.ratio(id, ratio) || second.ratio(id, ratio)
                }
            }
            _ => false,
        }
    }
}
impl Saved {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.tabs.len() > MAX_TABS {
            return Err("终端布局版本或标签数量无效".into());
        }
        if self.tabs.is_empty() {
            return if matches!(&self.layout, Node::Pane {id, tabs, active} if !id.is_empty() && id.len() <= 100 && tabs.is_empty() && active.is_empty())
            {
                Ok(())
            } else {
                Err("空终端布局无效".into())
            };
        }
        let mut specs = BTreeSet::new();
        for tab in &self.tabs {
            if tab.id.is_empty()
                || tab.id.len() > 100
                || !specs.insert(tab.id.as_str())
                || tab.name.len() > 160
                || tab.connection_id.is_empty()
                || tab.connection_id.len() > 256
                || tab.connection_id.contains('\0')
                || tab.cwd.len() > 16 * 1024
                || tab.cwd.chars().any(char::is_control)
            {
                return Err("终端布局中的标签或路径无效".into());
            }
        }
        fn read(
            n: &Node,
            depth: usize,
            nodes: &mut BTreeSet<String>,
            tabs: &mut BTreeSet<String>,
        ) -> Result<(), String> {
            if depth > 8
                || nodes.len() >= 15
                || n.id().is_empty()
                || n.id().len() > 100
                || !nodes.insert(n.id().into())
            {
                return Err("终端布局过深或存在重复分栏".into());
            }
            match n {
                Node::Pane {
                    tabs: ids, active, ..
                } => {
                    if ids.is_empty() || !ids.contains(active) {
                        return Err("终端分栏缺少活动标签".into());
                    }
                    for id in ids {
                        if id.len() > 100 || !tabs.insert(id.clone()) {
                            return Err("终端标签重复".into());
                        }
                    }
                }
                Node::Split {
                    ratio,
                    first,
                    second,
                    ..
                } => {
                    if !ratio.is_finite() || !(0.15..=0.85).contains(ratio) {
                        return Err("终端分栏比例无效".into());
                    }
                    read(first, depth + 1, nodes, tabs)?;
                    read(second, depth + 1, nodes, tabs)?;
                }
            }
            Ok(())
        }
        let mut ids = BTreeSet::new();
        read(&self.layout, 0, &mut BTreeSet::new(), &mut ids)?;
        if self.layout.panes().len() > MAX_PANES
            || specs != ids.iter().map(String::as_str).collect()
        {
            return Err("终端标签与分栏不一致".into());
        }
        if serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > MAX_SAVED_BYTES {
            return Err("终端布局超过 64 KiB".into());
        }
        Ok(())
    }
    pub fn remap(&self) -> Self {
        let ids = self
            .tabs
            .iter()
            .map(|t| (t.id.clone(), identity()))
            .collect::<BTreeMap<_, _>>();
        fn node(n: &Node, ids: &BTreeMap<String, String>) -> Node {
            match n {
                Node::Pane { tabs, active, .. } => Node::Pane {
                    id: identity(),
                    tabs: tabs.iter().map(|id| ids[id].clone()).collect(),
                    active: if active.is_empty() {
                        String::new()
                    } else {
                        ids[active].clone()
                    },
                },
                Node::Split {
                    axis,
                    ratio,
                    first,
                    second,
                    ..
                } => Node::Split {
                    id: identity(),
                    axis: *axis,
                    ratio: *ratio,
                    first: Box::new(node(first, ids)),
                    second: Box::new(node(second, ids)),
                },
            }
        }
        Self {
            version: 1,
            tabs: self
                .tabs
                .iter()
                .map(|t| TabSpec {
                    id: ids[&t.id].clone(),
                    ..t.clone()
                })
                .collect(),
            layout: node(&self.layout, &ids),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn spec(id: &str) -> TabSpec {
        TabSpec {
            id: id.into(),
            connection_id: "fixture".into(),
            name: id.into(),
            cwd: "/home/fixture".into(),
        }
    }
    #[test]
    fn terminal_layout_roundtrip_split_move_collapse_and_new_restore_identity() {
        let mut n = Node::pane("a".into());
        let left = n.id().to_string();
        n.append(&left, "b".into());
        n.split(&left, Direction::Right, "c".into()).unwrap();
        let right = n.pane_for("c").unwrap().to_string();
        let moved = n.move_tab("a", &right, None).unwrap();
        assert_eq!(moved.pane_for("a"), moved.pane_for("c"));
        assert_ne!(moved.pane_for("a"), moved.pane_for("b"));
        let moved = moved.move_tab("b", &right, None).unwrap();
        assert_eq!(moved.panes().len(), 1);
        let saved = Saved {
            version: 1,
            tabs: vec![spec("a"), spec("b"), spec("c")],
            layout: moved,
        };
        saved.validate().unwrap();
        let json = serde_json::to_string(&saved).unwrap();
        let parsed: Saved = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, saved);
        let restored = saved.remap();
        restored.validate().unwrap();
        assert!(restored
            .tabs
            .iter()
            .all(|t| !saved.tabs.iter().any(|old| old.id == t.id)));
        assert_ne!(restored.layout.id(), saved.layout.id());
        assert_eq!(restored.tabs[0].connection_id, "fixture");
        assert!(!json.contains("lease"));
        assert!(!json.contains("generation"));
    }
    #[test]
    fn terminal_layout_rejects_duplicate_unknown_active_missing_tab_invalid_ratio_and_limits() {
        let mut saved = Saved {
            version: 1,
            tabs: vec![spec("a")],
            layout: Node::pane("a".into()),
        };
        saved.validate().unwrap();
        saved.tabs.push(spec("a"));
        assert!(saved.validate().is_err());
        saved.tabs.pop();
        if let Node::Pane { active, .. } = &mut saved.layout {
            *active = "missing".into();
        }
        assert!(saved.validate().is_err());
        saved.layout = Node::pane("missing".into());
        assert!(saved.validate().is_err());
        saved.layout = Node::pane("a".into());
        saved.tabs[0].cwd = "/bad\npath".into();
        assert!(saved.validate().is_err());
        saved.tabs[0].cwd.clear();
        for i in 1..MAX_PANES {
            let pane = saved.layout.panes()[0].id().to_string();
            let id = format!("t{i}");
            saved
                .layout
                .split(&pane, Direction::Bottom, id.clone())
                .unwrap();
            saved.tabs.push(spec(&id));
        }
        saved.validate().unwrap();
        let pane = saved.layout.panes()[0].id().to_string();
        assert!(saved
            .layout
            .split(&pane, Direction::Left, "excess".into())
            .is_err());
        if let Node::Split { ratio, .. } = &mut saved.layout {
            *ratio = f32::NAN;
        }
        assert!(saved.validate().is_err());
    }
    #[test]
    fn terminal_layout_reorders_within_pane_and_rejects_cross_workspace_drag() {
        let mut n = Node::pane("a".into());
        let pane = n.id().to_string();
        n.append(&pane, "b".into());
        n.append(&pane, "c".into());
        let moved = n.move_tab("c", &pane, Some("a")).unwrap();
        assert!(matches!(&moved,Node::Pane{tabs,..} if tabs==&["c","a","b"]));
        let mut moved = moved.move_tab("c", &pane, None).unwrap();
        assert!(matches!(&moved,Node::Pane{tabs,..} if tabs==&["a","b","c"]));
        moved.split(&pane, Direction::Right, "d".into()).unwrap();
        let right = moved.pane_for("d").unwrap().to_string();
        let moved = moved.move_tab("a", &right, Some("d")).unwrap();
        assert!(matches!(moved.panes()[1],Node::Pane{tabs,..} if tabs==&["a","d"]));
        assert!(moved.move_tab("external", &pane, None).is_err());
        assert!(moved.move_tab("a", "missing", None).is_err());
    }
    #[test]
    fn terminal_layout_accepts_only_one_empty_root_without_orphan_tabs() {
        let mut saved = Saved {
            version: 1,
            tabs: vec![],
            layout: Node::empty(),
        };
        saved.validate().unwrap();
        assert!(saved.layout.active_tabs().is_empty());
        saved.remap().validate().unwrap();
        saved
            .layout
            .append(saved.layout.id().to_string().as_str(), "orphan".into());
        assert!(saved.validate().is_err());
    }
}
