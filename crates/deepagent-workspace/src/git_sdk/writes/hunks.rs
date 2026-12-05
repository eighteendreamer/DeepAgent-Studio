use super::*;
use crate::git_sdk::{diff_options, DiffScope};
use git2::{ApplyLocation, ApplyOptions, Diff, DiffHunk, FileMode, Patch};

const MAX_PATCH_BYTES: usize = 4 * 1024 * 1024;
type Position = (u32, u32, u32, u32);

#[derive(PartialEq, Eq)]
struct Hunk {
    position: Position,
    lines: Vec<(char, Vec<u8>)>,
}

/// Parsed/validated patches and reverse diffs remain libgit2 objects. No
/// shell transport or home-grown reversal of unified patch text is needed.
pub(super) fn apply(
    repository: &GitRepository,
    path: &str,
    text: &str,
    reverse: bool,
) -> Result<String, Error> {
    validate_paths(&[path.to_owned()])?;
    if text.is_empty() || text.len() > MAX_PATCH_BYTES {
        return Err(Error::from_str(
            "hunk patch is empty or exceeds the 4 MiB budget",
        ));
    }
    let repo = &repository.repo;
    expanded_paths(repo, &repo.index()?, &[path.to_owned()])?;
    ensure_hooks_supported(repo, &["post-index-change"])?;
    ensure_no_external_filters(repo)?;
    if repo.index()?.has_conflicts() {
        return Err(Error::from_str(
            "resolve index conflicts before applying hunks",
        ));
    }
    let submitted = Diff::from_buffer(text.as_bytes())?;
    let selected = checked_patch(&submitted, path)?;
    let wanted = hunks(&selected)?;
    if wanted
        .iter()
        .map(|h| h.position)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != wanted.len()
    {
        return Err(Error::from_str("patch contains duplicate hunk positions"));
    }
    let current = repository.make_diff(
        if reverse {
            DiffScope::Staged
        } else {
            DiffScope::Unstaged
        },
        Some(path),
        true,
    )?;
    if render_diff(&current, MAX_PATCH_BYTES)?.truncated {
        return Err(Error::from_str(
            "current diff exceeds the hunk verification budget",
        ));
    }
    let mut actual = checked_patch(&current, path)?;
    let available = hunks(&actual)?;
    if wanted.iter().any(|h| !available.contains(h)) {
        return Err(Error::from_str(
            "hunk is stale or does not match the current diff; refresh changes",
        ));
    }
    if selected.delta().old_file().mode() != actual.delta().old_file().mode()
        || selected.delta().new_file().mode() != actual.delta().new_file().mode()
    {
        return Err(Error::from_str(
            "patch file modes do not match the current diff",
        ));
    }
    if !reverse {
        if repo.is_path_ignored(path)? && repo.index()?.get_path(Path::new(path), 0).is_none() {
            return Err(Error::from_str("selected file is ignored by Git"));
        }
        // Untracked diffs carry GIT_DELTA_UNTRACKED, which git_apply does not
        // treat as an added index entry. Round-trip the SDK patch bytes through
        // its parser to obtain an ordinary add delta, retaining all hunks.
        let bytes = actual.to_buf()?;
        let applicable = Diff::from_buffer(&bytes)?;
        apply_selected(
            repo,
            &applicable,
            wanted.iter().map(|h| h.position).collect(),
        )?;
    } else {
        unstage(repo, path, &wanted)?;
    }
    Ok(if reverse {
        "Hunk unstaged"
    } else {
        "Hunk staged"
    }
    .into())
}

fn checked_patch<'a>(diff: &Diff<'a>, path: &str) -> Result<Patch<'a>, Error> {
    if diff.deltas().len() != 1 {
        return Err(Error::from_str(
            "patch must affect exactly the selected file",
        ));
    }
    let patch = Patch::from_diff(diff, 0)?
        .ok_or_else(|| Error::from_str("binary or unchanged files do not support hunks"))?;
    let delta = patch.delta();
    for file in [delta.old_file(), delta.new_file()] {
        if file.path().is_some_and(|p| p != Path::new(path)) {
            return Err(Error::from_str(
                "patch path does not match the selected file",
            ));
        }
        if !matches!(
            file.mode(),
            FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
        ) {
            return Err(Error::from_str(
                "only regular text files support hunk operations",
            ));
        }
    }
    if patch.num_hunks() == 0 {
        return Err(Error::from_str("patch contains no text hunks"));
    }
    Ok(patch)
}

fn position(hunk: &DiffHunk<'_>) -> Position {
    (
        hunk.old_start(),
        hunk.old_lines(),
        hunk.new_start(),
        hunk.new_lines(),
    )
}

fn hunks(patch: &Patch<'_>) -> Result<Vec<Hunk>, Error> {
    (0..patch.num_hunks())
        .map(|i| {
            let (hunk, count) = patch.hunk(i)?;
            let mut lines: Vec<(char, Vec<u8>)> = Vec::new();
            for n in 0..count {
                let line = patch.line_in_hunk(i, n)?;
                if matches!(line.origin(), '=' | '<' | '>') {
                    // Parsed patch lines retain a serialization LF before the EOF
                    // marker; generated diff lines may already omit it. Match the
                    // actual file bytes in either representation.
                    if let Some((_, content)) = lines.last_mut() {
                        if content.last() == Some(&b'\n') {
                            content.pop();
                        }
                    }
                } else {
                    lines.push((line.origin(), line.content().to_vec()));
                }
            }
            Ok(Hunk {
                position: position(&hunk),
                lines,
            })
        })
        .collect()
}

fn unstage(repo: &Repository, path: &str, wanted: &[Hunk]) -> Result<(), Error> {
    let parent = head_commit(repo)?;
    let tree = parent.as_ref().map(|p| p.tree()).transpose()?;
    let mut options = diff_options(false);
    options
        .reverse(true)
        .pathspec(path)
        .disable_pathspec_match(true);
    let reverse = repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut options))?;
    let patch = checked_patch(&reverse, path)?;
    let positions = wanted
        .iter()
        .map(|h| {
            let (a, b, c, d) = h.position;
            (c, d, a, b)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let available = hunks(&patch)?;
    if positions.len() != wanted.len()
        || positions
            .iter()
            .any(|p| !available.iter().any(|h| &h.position == p))
    {
        return Err(Error::from_str(
            "reverse hunk mapping changed; refresh changes",
        ));
    }
    apply_selected(repo, &reverse, positions)
}

fn apply_selected(
    repo: &Repository,
    diff: &Diff<'_>,
    positions: std::collections::BTreeSet<Position>,
) -> Result<(), Error> {
    let mut options = ApplyOptions::new();
    options.hunk_callback(|hunk| hunk.is_some_and(|h| positions.contains(&position(&h))));
    // libgit2 holds its standard index writer lock and commits only after all
    // selected hunks apply; the workdir is never a patch application target.
    repo.apply(diff, ApplyLocation::Index, Some(&mut options))
}
