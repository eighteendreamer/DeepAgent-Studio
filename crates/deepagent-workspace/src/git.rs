//! Git context detection (gap-closure spec, Phase 2A).
//!
//! Uses the shared Rust Git SDK boundary. A non-repository returns None;
//! inspection failures are logged and remain unknown rather than clean.

use std::path::Path;

/// A one-line summary of a commit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommitSummary {
    /// Abbreviated commit hash.
    pub hash: String,
    /// Commit subject (first line of the message).
    pub subject: String,
}

/// A compact snapshot of the repository state at a workspace root.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GitContext {
    /// Current branch name (or a detached-HEAD short hash).
    pub branch: String,
    /// Whether the working tree has uncommitted changes (staged or unstaged).
    pub has_uncommitted: bool,
    /// Paths (relative to the repo root) with uncommitted changes, capped.
    pub changed_files: Vec<String>,
    /// The most recent commits (newest first), capped.
    pub recent_commits: Vec<CommitSummary>,
}

/// A single entry from `git status --porcelain=v1 -z`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatusEntry {
    /// The two-column porcelain status (for example, ` M` or `??`).
    pub status: String,
    /// The current path, relative to the repository root.
    pub path: String,
    /// The previous path for a rename or copy entry, when Git reports one.
    pub old_path: Option<String>,
}

/// Parsed Git status facts shared by UI and model-context projections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatusSnapshot {
    /// Whether Git reported any status record, independent of display limits.
    pub has_uncommitted: bool,
    /// The status records parsed from the NUL-delimited output.
    pub entries: Vec<GitStatusEntry>,
}

/// Max changed files / recent commits surfaced (keeps the prompt block small).
const MAX_CHANGED_FILES: usize = 10;
const MAX_RECENT_COMMITS: usize = 3;

/// Best-effort prompt projection over the same SDK queries used by Desktop.
pub fn detect_git_context(root: &Path) -> Option<GitContext> {
    let result = (|| {
        let Some(repo) = crate::git_sdk::GitRepository::discover(root)? else {
            return Ok(None);
        };
        let head = repo.head()?;
        let files = repo.status()?;
        let recent_commits = repo
            .log_summaries(MAX_RECENT_COMMITS)?
            .into_iter()
            .map(|c| CommitSummary {
                hash: c.hash,
                subject: c.subject,
            })
            .collect();
        Ok::<_, git2::Error>(Some(GitContext {
            branch: head.branch.unwrap_or_else(|| "(unknown)".into()),
            has_uncommitted: !files.is_empty(),
            changed_files: files
                .into_iter()
                .take(MAX_CHANGED_FILES)
                .map(|f| f.path)
                .collect(),
            recent_commits,
        }))
    })();
    match result {
        Ok(context) => context,
        Err(error) => {
            tracing::warn!(code = ?error.code(), class = ?error.class(), "Git context inspection failed");
            None
        }
    }
}

/// Parse NUL-delimited porcelain v1 status without trimming the status column.
pub fn parse_git_status_porcelain_z(output: &str) -> GitStatusSnapshot {
    let has_uncommitted = !output.is_empty();
    let mut entries = output
        .split('\0')
        .filter(|entry| !entry.is_empty())
        .peekable();

    let mut parsed = Vec::new();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 || entry.as_bytes()[2] != b' ' {
            continue;
        }

        let status = entry[..2].to_string();
        let path = entry[3..].to_string();
        let old_path = if status.contains('R') || status.contains('C') {
            entries.next().map(str::to_string)
        } else {
            None
        };
        parsed.push(GitStatusEntry {
            status,
            path,
            old_path,
        });
    }

    GitStatusSnapshot {
        has_uncommitted,
        entries: parsed,
    }
}

impl GitContext {
    /// Render a compact prompt block describing the git state, suitable for
    /// appending to the system prompt's DYNAMIC section. Returns an empty
    /// string only when there is genuinely nothing to say (never the case once
    /// a branch is known).
    pub fn to_prompt_block(&self) -> String {
        let mut s = String::from("# Git\n");
        s.push_str(&format!("- Branch: {}\n", self.branch));
        s.push_str(&format!(
            "- Working tree: {}\n",
            if self.has_uncommitted {
                "uncommitted changes present"
            } else {
                "clean"
            }
        ));
        if !self.changed_files.is_empty() {
            s.push_str("- Changed files:\n");
            for f in &self.changed_files {
                s.push_str(&format!("  - {f}\n"));
            }
        }
        if !self.recent_commits.is_empty() {
            s.push_str("- Recent commits:\n");
            for c in &self.recent_commits {
                s.push_str(&format!("  - {} {}\n", c.hash, c.subject));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Run a git command in `dir`, asserting success (test setup only).
    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "git {args:?} failed");
    }

    /// Whether `git` is available on PATH (CI/dev boxes have it; skip if not).
    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn init_repo(dir: &Path) {
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.email", "t@t.dev"]);
        git(dir, &["config", "user.name", "Tester"]);
        // Ensure a deterministic default branch name across git versions.
        git(dir, &["checkout", "-q", "-b", "main"]);
    }

    #[test]
    fn non_repo_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        // A fresh temp dir is not a git repo (unless the temp root itself is one,
        // which is not the case on CI). Skip if git is missing.
        if !git_available() {
            return;
        }
        assert!(detect_git_context(dir.path()).is_none());
    }

    #[test]
    fn detects_branch_changes_and_commits() {
        if !git_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        init_repo(root);

        std::fs::write(root.join("a.txt"), "hello").unwrap();
        git(root, &["add", "a.txt"]);
        git(root, &["commit", "-q", "-m", "first commit"]);

        // Now make an uncommitted change.
        std::fs::write(root.join("b.txt"), "world").unwrap();

        let ctx = detect_git_context(root).expect("should detect repo");
        assert_eq!(ctx.branch, "main");
        assert!(ctx.has_uncommitted);
        assert!(ctx.changed_files.iter().any(|f| f.contains("b.txt")));
        assert_eq!(ctx.recent_commits.len(), 1);
        assert_eq!(ctx.recent_commits[0].subject, "first commit");

        let block = ctx.to_prompt_block();
        assert!(block.contains("Branch: main"));
        assert!(block.contains("first commit"));
    }

    #[test]
    fn clean_tree_has_no_changes() {
        if !git_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        init_repo(root);
        std::fs::write(root.join("a.txt"), "hello").unwrap();
        git(root, &["add", "a.txt"]);
        git(root, &["commit", "-q", "-m", "only commit"]);

        let ctx = detect_git_context(root).expect("repo");
        assert!(!ctx.has_uncommitted);
        assert!(ctx.changed_files.is_empty());
    }

    #[test]
    fn context_includes_the_branch_before_the_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        init_repo(dir.path());
        let context = detect_git_context(dir.path()).unwrap();
        assert_eq!(context.branch, "main");
        assert!(context.recent_commits.is_empty());
        assert!(!context.has_uncommitted);
    }

    #[test]
    fn detached_context_and_renamed_paths_are_preserved_from_a_subdirectory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        init_repo(root);
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join("old.txt"), "fixture").unwrap();
        git(root, &["add", "old.txt"]);
        git(root, &["commit", "-q", "-m", "baseline"]);
        git(root, &["checkout", "-q", "--detach"]);
        git(root, &["mv", "old.txt", "中文 renamed.txt"]);
        std::fs::write(root.join("nested/untracked file.txt"), "fixture").unwrap();
        let context = detect_git_context(&root.join("nested")).unwrap();
        assert_eq!(
            context.branch,
            String::from_utf8(
                Command::new("git")
                    .current_dir(root)
                    .args(["rev-parse", "--short", "HEAD"])
                    .output()
                    .unwrap()
                    .stdout
            )
            .unwrap()
            .trim()
        );
        assert!(context.has_uncommitted);
        assert_eq!(
            context.changed_files,
            ["中文 renamed.txt", "nested/untracked file.txt"]
        );
        assert_eq!(context.recent_commits[0].subject, "baseline");
    }

    #[test]
    fn parses_porcelain_status_without_losing_leading_state_or_paths() {
        let snapshot = parse_git_status_porcelain_z(
            " M a\0 D src/main.rs\0?? 中文 空格.txt\0R  new name.rs\0old name.rs\0",
        );

        assert!(snapshot.has_uncommitted);
        assert_eq!(
            snapshot.entries,
            vec![
                GitStatusEntry {
                    status: " M".to_string(),
                    path: "a".to_string(),
                    old_path: None,
                },
                GitStatusEntry {
                    status: " D".to_string(),
                    path: "src/main.rs".to_string(),
                    old_path: None,
                },
                GitStatusEntry {
                    status: "??".to_string(),
                    path: "中文 空格.txt".to_string(),
                    old_path: None,
                },
                GitStatusEntry {
                    status: "R ".to_string(),
                    path: "new name.rs".to_string(),
                    old_path: Some("old name.rs".to_string()),
                },
            ]
        );
    }

    #[test]
    fn porcelain_status_empty_is_clean() {
        let snapshot = parse_git_status_porcelain_z("");
        assert!(!snapshot.has_uncommitted);
        assert!(snapshot.entries.is_empty());
    }
}
