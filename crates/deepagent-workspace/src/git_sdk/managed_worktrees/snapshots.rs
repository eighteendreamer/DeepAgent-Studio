use super::*;
use git2::{Index, IndexAddOption, Signature};

fn signature() -> Result<Signature<'static>, Error> {
    Signature::now("DeepAgent DAG", "dag@deepagent.invalid")
}

pub(super) fn merge(repo: &Repository, ours: Oid, theirs: Oid) -> Result<Oid, Error> {
    if ours == theirs || repo.graph_descendant_of(ours, theirs)? {
        return Ok(ours);
    }
    if repo.graph_descendant_of(theirs, ours)? {
        return Ok(theirs);
    }
    let ours = repo.find_commit(ours)?;
    let theirs = repo.find_commit(theirs)?;
    let mut index = repo.merge_commits(&ours, &theirs, None)?;
    if index.has_conflicts() {
        let mut paths = Vec::new();
        for conflict in index.conflicts()?.take(32) {
            let conflict = conflict?;
            if let Some(entry) = conflict.our.or(conflict.their).or(conflict.ancestor) {
                paths.push(String::from_utf8_lossy(&entry.path).into_owned());
            }
        }
        return Err(Error::from_str(&format!(
            "dependency edits conflict; both sources retained (up to 32 paths): {}",
            paths.join(", ")
        )));
    }
    let tree = repo.find_tree(index.write_tree_to(repo)?)?;
    let sig = signature()?;
    repo.commit(
        None,
        &sig,
        &sig,
        "DeepAgent DAG dependency integration",
        &tree,
        &[&ours, &theirs],
    )
}

/// Separate handle/index: never replace the caller's live index.
fn current_tree(repo: &Repository) -> Result<Oid, Error> {
    if repo.index()?.has_conflicts() {
        return Err(Error::from_str(
            "resolve index conflicts before publication or cleanup",
        ));
    }
    writes::ensure_no_external_filters(repo)?;
    let isolated = Repository::open(repo.path())?;
    let mut index = Index::new()?;
    index.read_tree(&isolated.head()?.peel_to_tree()?)?;
    isolated.set_index(&mut index)?;
    index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    index.write_tree_to(&isolated)
}

pub(super) fn publish(
    repo: &Repository,
    marker: &Ownership,
    name: &str,
    operation: &Operation,
) -> Result<Oid, Error> {
    writes::ensure_commit_policy(repo)?;
    if repo.find_reference(&output_ref(name)).is_ok() {
        return Err(Error::from_str(
            "output reference already exists; publication is immutable",
        ));
    }
    let parent = repo.head()?.peel_to_commit()?;
    let tree = repo.find_tree(current_tree(repo)?)?;
    check_tree(repo, &tree, operation)?;
    let initial = repo.find_commit(Oid::from_str(&marker.initial)?)?;
    writes::ensure_safe_tree_change(repo, Some(&initial.tree()?), &tree)?;
    operation.check()?;
    let sig = signature()?;
    let revision = repo.commit(
        None,
        &sig,
        &sig,
        "DeepAgent DAG output snapshot",
        &tree,
        &[&parent],
    )?;
    repo.reference_matching(
        &output_ref(name),
        revision,
        false,
        Oid::ZERO_SHA1,
        "DeepAgent publish immutable output",
    )?;
    tracing::info!(worktree = name, revision = %revision, "published native DAG output");
    Ok(revision)
}

/// Checkout cannot silently omit external filters or submodule content.
pub(super) fn check_tree(
    repo: &Repository,
    tree: &git2::Tree<'_>,
    operation: &Operation,
) -> Result<(), Error> {
    let isolated = Repository::open(repo.path())?;
    let mut index = Index::new()?;
    index.read_tree(tree)?;
    isolated.set_index(&mut index)?;
    for entry in index.iter() {
        operation.check()?;
        if entry.mode == 0o160000 {
            return Err(Error::from_str(
                "managed worktrees do not yet support submodules",
            ));
        }
        let path = std::str::from_utf8(&entry.path).map_err(|e| Error::from_str(&e.to_string()))?;
        let attr =
            isolated.get_attr(Path::new(path), "filter", git2::AttrCheckFlags::INDEX_ONLY)?;
        if matches!(
            git2::AttrValue::from_string(attr),
            git2::AttrValue::String(_) | git2::AttrValue::True
        ) {
            return Err(Error::from_str(
                "managed worktree checkout requires an unsupported external filter/LFS",
            ));
        }
    }
    Ok(())
}

pub(super) fn check_removal(
    repo: &Repository,
    marker: &Ownership,
    name: &str,
    operation: &Operation,
) -> Result<(), Error> {
    let mut status = git2::StatusOptions::new();
    status
        .include_ignored(true)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .recurse_ignored_dirs(true)
        .update_index(false);
    let statuses = repo.statuses(Some(&mut status))?;
    if statuses
        .iter()
        .any(|e| e.status().contains(git2::Status::IGNORED))
    {
        return Err(Error::from_str(
            "worktree contains ignored files; explicit user cleanup required",
        ));
    }
    let head = repo.head()?.peel_to_commit()?;
    let recoverable = match repo.find_reference(&output_ref(name)) {
        Ok(reference) => {
            let oid = reference
                .target()
                .ok_or_else(|| Error::from_str("output reference is symbolic; cleanup refused"))?;
            if oid != head.id() && !repo.graph_descendant_of(oid, head.id())? {
                return Err(Error::from_str(
                    "worktree has commits absent from its published output",
                ));
            }
            repo.find_commit(oid)?.tree_id()
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => {
            if head.id().to_string() != marker.initial || !statuses.is_empty() {
                return Err(Error::from_str(
                    "worktree has unpublished changes or commits",
                ));
            }
            head.tree_id()
        }
        Err(e) => return Err(e),
    };
    operation.check()?;
    let index_tree = repo.index()?.write_tree_to(repo)?;
    if index_tree != head.tree_id() && index_tree != recoverable {
        return Err(Error::from_str(
            "staged content is not recoverable from HEAD or output",
        ));
    }
    if current_tree(repo)? != recoverable {
        return Err(Error::from_str(
            "worktree contains changes after publication",
        ));
    }
    check_tree(repo, &repo.find_tree(recoverable)?, operation)
}
