use crate::backend::files::{FileEndpoint, FilePanelEntry};
use serde::{Deserialize, Serialize};

pub fn endpoint_key(e: &FileEndpoint) -> String {
    match e {
        FileEndpoint::Local => "local".into(),
        FileEndpoint::Ssh { connection_id } => format!("ssh:{connection_id}"),
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    Size,
    Modified,
}
impl Sort {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Modified => "modified",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "size" => Self::Size,
            "modified" => Self::Modified,
            _ => Self::Name,
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Saved {
    pub paths: Vec<String>,
    pub index: usize,
    pub favorites: Vec<String>,
    pub sort: Sort,
}
impl Saved {
    pub fn validate(&mut self) {
        self.paths.retain(|p| !p.contains('\0') && p.len() < 32768);
        self.paths.truncate(100);
        self.index = self.index.min(self.paths.len().saturating_sub(1));
        self.favorites
            .retain(|p| !p.contains('\0') && p.len() < 32768);
        self.favorites.truncate(50);
    }
    pub fn path(&self) -> Option<&str> {
        self.paths.get(self.index).map(String::as_str)
    }
    pub fn visit(&mut self, path: String, step: Option<usize>) {
        if let Some(i) = step.filter(|i| *i < self.paths.len()) {
            self.index = i;
            self.paths[i] = path;
            return;
        }
        if self.path() == Some(&path) {
            return;
        }
        self.paths.truncate(if self.paths.is_empty() {
            0
        } else {
            self.index + 1
        });
        self.paths.push(path);
        if self.paths.len() > 100 {
            self.paths.remove(0);
        }
        self.index = self.paths.len() - 1;
    }
    pub fn favorite(&mut self, path: String) {
        if let Some(i) = self.favorites.iter().position(|p| p == &path) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(path);
            if self.favorites.len() > 50 {
                self.favorites.remove(0);
            }
        }
    }
}
pub fn ordered(entries: &[FilePanelEntry], query: &str, sort: Sort) -> Vec<usize> {
    let query = query.to_lowercase();
    let mut out: Vec<_> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name.to_lowercase().contains(&query))
        .map(|(i, _)| i)
        .collect();
    out.sort_by(|&a, &b| {
        let (a, b) = (&entries[a], &entries[b]);
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| match sort {
                Sort::Name => std::cmp::Ordering::Equal,
                Sort::Size => size(b).cmp(&size(a)),
                Sort::Modified => b.modified_ms.cmp(&a.modified_ms),
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}
fn size(e: &FilePanelEntry) -> u64 {
    e.size_bytes
        .as_deref()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_branch_limits_and_favorites_are_bounded() {
        let mut s = Saved::default();
        for i in 0..110 {
            s.visit(format!("/{i}"), None);
        }
        assert_eq!(s.paths.len(), 100);
        assert_eq!(s.path(), Some("/109"));
        s.visit("/back".into(), Some(20));
        s.visit("/branch".into(), None);
        assert_eq!(s.paths.len(), 22);
        assert_eq!(s.path(), Some("/branch"));
        for i in 0..55 {
            s.favorite(format!("/{i}"));
        }
        assert_eq!(s.favorites.len(), 50);
        s.favorite("/54".into());
        assert_eq!(s.favorites.len(), 49);
    }
    #[test]
    fn filter_and_exact_u64_sort_keep_directories_first() {
        let e = |name: &str, dir, size: &str| FilePanelEntry {
            name: name.into(),
            path: name.into(),
            is_dir: dir,
            is_symlink: false,
            size_bytes: Some(size.into()),
            modified_ms: None,
        };
        let rows = vec![
            e("中文.txt", false, "18446744073709551615"),
            e("目录", true, "0"),
            e("Alpha", false, "9007199254740993"),
            e("beta", false, "9007199254740992"),
        ];
        assert_eq!(ordered(&rows, "", Sort::Size), vec![1, 0, 2, 3]);
        assert_eq!(ordered(&rows, "ALP", Sort::Name), vec![2]);
        assert_eq!(ordered(&rows, "中", Sort::Name), vec![0]);
    }
}
