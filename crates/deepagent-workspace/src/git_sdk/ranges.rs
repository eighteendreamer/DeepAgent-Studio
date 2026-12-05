//! Revision comparisons share repository discovery, diff limits and history DTOs.
use super::*;
use std::collections::HashSet;

pub struct RangeCommit {
    pub target: bool,
    pub commit: Commit,
}
pub struct Comparison {
    pub merge_base: String,
    pub ahead: u32,
    pub behind: u32,
    pub commits: Vec<RangeCommit>,
    pub files: Vec<ChangedFile>,
}

impl GitRepository {
    pub fn has_commit(&self, revision: &str) -> bool {
        self.repo
            .revparse_single(revision)
            .and_then(|o| o.peel_to_commit())
            .is_ok()
    }

    pub fn valid_branch_name(name: &str) -> bool {
        git2::Branch::name_is_valid(name).unwrap_or(false)
    }

    pub fn range_files(&self, base: &str, target: &str) -> Result<Vec<ChangedFile>, Error> {
        diff_files(&self.range_diff(base, target, false, None)?)
    }

    pub fn range_patch(
        &self,
        base: &str,
        target: &str,
        from_merge_base: bool,
        path: Option<&str>,
        limit: usize,
    ) -> Result<DiffText, Error> {
        render_diff(
            &self.range_diff(base, target, from_merge_base, path)?,
            limit,
        )
    }

    pub fn blob_size(&self, revision: &str, path: &str) -> Result<Option<u64>, Error> {
        validate_path(path)?;
        let tree = self.repo.revparse_single(revision)?.peel_to_tree()?;
        match tree.get_path(Path::new(path)) {
            Ok(entry) => match entry.kind() {
                Some(git2::ObjectType::Blob) => {
                    Ok(Some(self.repo.find_blob(entry.id())?.size() as u64))
                }
                _ => Ok(None),
            },
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn outgoing(&self, base: &str, target: &str) -> Result<Vec<Commit>, Error> {
        self.exclusive_commits(base, target)?
            .into_iter()
            .rev()
            .map(|id| self.describe_commit(&self.repo.find_commit(id)?, false, Vec::new()))
            .collect()
    }

    pub fn compare(&self, base: &str, target: &str) -> Result<Comparison, Error> {
        let b = self.repo.revparse_single(base)?.peel_to_commit()?;
        let t = self.repo.revparse_single(target)?.peel_to_commit()?;
        let ancestor = self.repo.merge_base(b.id(), t.id())?;
        let (ahead, behind) = self.repo.graph_ahead_behind(t.id(), b.id())?;
        let left = self.exclusive_commits(target, base)?;
        let right = self.exclusive_commits(base, target)?;
        // Match --cherry-pick by suppressing equivalent patches on opposite sides.
        let left_patches = left
            .iter()
            .map(|id| self.commit_patch_id(*id))
            .collect::<Result<Vec<_>, _>>()?;
        let right_patches = right
            .iter()
            .map(|id| self.commit_patch_id(*id))
            .collect::<Result<Vec<_>, _>>()?;
        let left_set: HashSet<_> = left_patches.iter().flatten().copied().collect();
        let right_set: HashSet<_> = right_patches.iter().flatten().copied().collect();
        let mut rows = Vec::new();
        for (target, ids, patches, opposite) in [
            (false, left, left_patches, &right_set),
            (true, right, right_patches, &left_set),
        ] {
            for (id, patch) in ids.into_iter().zip(patches) {
                if patch.is_some_and(|p| opposite.contains(&p)) {
                    continue;
                }
                let c = self.repo.find_commit(id)?;
                rows.push((
                    c.time().seconds(),
                    RangeCommit {
                        target,
                        commit: self.describe_commit(&c, false, Vec::new())?,
                    },
                ));
            }
        }
        rows.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.commit.full_hash.cmp(&b.1.commit.full_hash))
        });
        Ok(Comparison {
            merge_base: ancestor.to_string(),
            ahead: count(ahead),
            behind: count(behind),
            commits: rows.into_iter().map(|(_, c)| c).collect(),
            files: diff_files(&self.range_diff(base, target, true, None)?)?,
        })
    }

    fn exclusive_commits(&self, base: &str, target: &str) -> Result<Vec<Oid>, Error> {
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
        walk.push(self.repo.revparse_single(target)?.peel_to_commit()?.id())?;
        walk.hide(self.repo.revparse_single(base)?.peel_to_commit()?.id())?;
        let ids = walk.take(2001).collect::<Result<Vec<_>, _>>()?;
        if ids.len() > 2000 {
            return Err(Error::from_str(
                "comparison exceeds 2000 commits; narrow the revision range",
            ));
        }
        Ok(ids)
    }

    fn range_diff(
        &self,
        base: &str,
        target: &str,
        from_merge_base: bool,
        path: Option<&str>,
    ) -> Result<Diff<'_>, Error> {
        let mut base = self.repo.revparse_single(base)?.peel_to_commit()?.id();
        let target = self.repo.revparse_single(target)?.peel_to_commit()?.id();
        if from_merge_base {
            base = self.repo.merge_base(base, target)?;
        }
        let bt = self.repo.find_commit(base)?.tree()?;
        let tt = self.repo.find_commit(target)?.tree()?;
        let mut opts = diff_options(false);
        if let Some(path) = path {
            validate_path(path)?;
            opts.pathspec(path).disable_pathspec_match(true);
        }
        let mut diff = self
            .repo
            .diff_tree_to_tree(Some(&bt), Some(&tt), Some(&mut opts))?;
        diff.find_similar(Some(git2::DiffFindOptions::new().renames(true)))?;
        Ok(diff)
    }

    fn commit_patch_id(&self, id: Oid) -> Result<Option<Oid>, Error> {
        let commit = self.repo.find_commit(id)?;
        if commit.parent_count() != 1 {
            return Ok(None);
        }
        let parent = commit.parent(0)?.tree()?;
        let tree = commit.tree()?;
        let diff = self.repo.diff_tree_to_tree(
            Some(&parent),
            Some(&tree),
            Some(&mut diff_options(false)),
        )?;
        Ok(Some(diff.patchid(None)?))
    }
}
