//! Bounded history projection, with file statistics only when requested.
use super::*;

impl GitRepository {
    pub fn log(&self, limit: usize) -> Result<Vec<Commit>, Error> {
        self.history(limit, true)
    }

    pub fn log_summaries(&self, limit: usize) -> Result<Vec<Commit>, Error> {
        self.history(limit, false)
    }

    fn history(&self, limit: usize, with_files: bool) -> Result<Vec<Commit>, Error> {
        match self.repo.head() {
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(Vec::new()),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let mut refs: HashMap<Oid, Vec<String>> = HashMap::new();
        if with_files {
            let head = self.repo.head()?;
            let active = (!self.repo.head_detached()?)
                .then(|| head.name().map(str::to_owned))
                .transpose()?;
            for r in self.repo.references()? {
                let r = r?;
                let name = r.name()?;
                if !name.starts_with("refs/heads/")
                    && !name.starts_with("refs/remotes/")
                    && !name.starts_with("refs/tags/")
                {
                    continue;
                }
                if let Ok(commit) = r.peel_to_commit() {
                    let label = if active.as_deref() == Some(name) {
                        format!("HEAD -> {}", r.shorthand()?)
                    } else if name.starts_with("refs/tags/") {
                        format!("tag: {}", r.shorthand()?)
                    } else {
                        r.shorthand()?.to_owned()
                    };
                    refs.entry(commit.id()).or_default().push(label);
                }
            }
            if active.is_none() {
                if let Some(id) = head.target() {
                    refs.entry(id).or_default().insert(0, "HEAD".into());
                }
            }
        }
        let mut walk = self.repo.revwalk()?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
        walk.push_head()?;
        let mut out = Vec::new();
        for oid in walk.take(limit.clamp(1, 1000)) {
            let c = self.repo.find_commit(oid?)?;
            out.push(self.describe_commit(
                &c,
                with_files,
                refs.remove(&c.id()).unwrap_or_default(),
            )?);
        }
        Ok(out)
    }

    pub(super) fn describe_commit(
        &self,
        c: &git2::Commit<'_>,
        with_files: bool,
        refs: Vec<String>,
    ) -> Result<Commit, Error> {
        let author = c.author();
        let when = author.when();
        let offset = time::UtcOffset::from_whole_seconds(when.offset_minutes() * 60)
            .map_err(|e| Error::from_str(&e.to_string()))?;
        let date = time::OffsetDateTime::from_unix_timestamp(when.seconds())
            .map_err(|e| Error::from_str(&e.to_string()))?
            .to_offset(offset)
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| Error::from_str(&e.to_string()))?;
        let tree = c.tree()?;
        // Match ordinary `git log --numstat`: merge commits omit file stats.
        let files = if !with_files || c.parent_count() > 1 {
            Vec::new()
        } else {
            let parent = if c.parent_count() == 1 {
                Some(c.parent(0)?.tree()?)
            } else {
                None
            };
            let mut diff = self.repo.diff_tree_to_tree(
                parent.as_ref(),
                Some(&tree),
                Some(&mut diff_options(false)),
            )?;
            diff.find_similar(Some(git2::DiffFindOptions::new().renames(true)))?;
            diff_files(&diff)?
        };
        Ok(Commit {
            hash: short_id(&self.repo, c.id())?,
            full_hash: c.id().to_string(),
            parents: c.parent_ids().map(|id| id.to_string()).collect(),
            author_name: author.name()?.into(),
            author_email: author.email()?.into(),
            date,
            refs,
            subject: c.summary()?.unwrap_or("").into(),
            files,
        })
    }
}
