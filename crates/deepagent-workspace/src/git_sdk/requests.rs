//! Typed model-tool queries; compatibility commands stay at the executor seam.
use super::{validate_path, DiffScope, DiffText, GitRepository};
use git2::Error;
use std::path::Path;

/// Typed inspection request; non-local executors can preserve their transport.
#[derive(Debug, Clone)]
pub enum ReadRequest {
    Status,
    Diff { staged: bool, path: Option<String> },
    Log { limit: usize },
}

impl ReadRequest {
    /// Presentation only: this string is never passed to a shell.
    pub fn display_command(&self) -> String {
        match self {
            Self::Status => "git status".into(),
            Self::Log { limit } => {
                format!("git log -{} --oneline --decorate", limit.clamp(&1, &50))
            }
            Self::Diff { staged, path } => {
                let base = if *staged {
                    "git diff --staged"
                } else {
                    "git diff"
                };
                path.as_ref()
                    .map_or_else(|| base.into(), |path| format!("{base} -- {path:?}"))
            }
        }
    }

    /// Shell compatibility is validated only by executors that need it.
    pub fn command(&self) -> Result<String, Error> {
        Ok(match self {
            Self::Status => "git status".into(),
            Self::Log { limit } => {
                format!("git log -{} --oneline --decorate", limit.clamp(&1, &50))
            }
            Self::Diff { staged, path } => {
                let mut command = if *staged {
                    "git diff --staged"
                } else {
                    "git diff"
                }
                .to_owned();
                if let Some(path) = path {
                    let path = path.replace('\\', "/");
                    let path = path.as_str();
                    validate_path(path)?;
                    // Remote and sandbox execution retains shell transport. Do not
                    // permit interpolation in the compatibility command string.
                    if path.contains(['"', '\'', '`', '$', '\n', '\r', '%', '!']) {
                        return Err(Error::from_str(
                            "path cannot be represented safely by the command executor",
                        ));
                    }
                    command.push_str(&format!(" -- \"{path}\""));
                }
                command
            }
        })
    }

    pub fn inspect(&self, root: &Path, limit: usize) -> Result<DiffText, Error> {
        let repo = GitRepository::discover(root)?
            .ok_or_else(|| Error::from_str("not a git repository"))?;
        match self {
            Self::Diff { staged, path } => repo.diff(
                if *staged {
                    DiffScope::Staged
                } else {
                    DiffScope::Unstaged
                },
                path.as_deref(),
                limit,
            ),
            Self::Status => {
                let head = repo.head()?;
                let files = repo.status()?;
                let mut text = format!(
                    "On branch {}\n",
                    head.branch.unwrap_or_else(|| "(unknown)".into())
                );
                for f in files {
                    text.push_str(&format!("{} {}\n", f.status, f.path));
                }
                if text.lines().count() == 1 {
                    text.push_str("nothing to commit, working tree clean\n");
                }
                Ok(bounded_text(text, limit))
            }
            Self::Log { limit: count } => {
                let text = repo
                    .log_summaries((*count).clamp(1, 50))?
                    .into_iter()
                    .map(|c| format!("{} {}\n", c.hash, c.subject))
                    .collect();
                Ok(bounded_text(text, limit))
            }
        }
    }
}

fn bounded_text(mut text: String, limit: usize) -> DiffText {
    let truncated = text.len() > limit;
    if truncated {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    DiffText { text, truncated }
}
