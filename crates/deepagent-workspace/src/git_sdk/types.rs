//! Owned query results shared across UI and tool projections.
#[derive(Debug, Clone, Copy)]
pub enum DiffScope {
    Staged,
    Unstaged,
    Worktree,
}

#[derive(Debug, Clone)]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub line_stats: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
pub struct Head {
    pub branch: Option<String>,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub merge: bool,
    pub rebase: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    pub full_name: String,
    pub remote: bool,
    pub current: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub commit: Option<String>,
    pub subject: Option<String>,
    pub worktree_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Worktree {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
}

#[derive(Debug, Clone)]
pub struct Commit {
    pub hash: String,
    pub full_hash: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub date: String,
    pub refs: Vec<String>,
    pub subject: String,
    pub files: Vec<ChangedFile>,
}

#[derive(Debug, Clone)]
pub struct DiffText {
    pub text: String,
    pub truncated: bool,
}
