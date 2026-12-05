use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationCandidate {
    pub name: String,
    pub path: PathBuf,
    pub branch: String,
    pub baseline: String,
    pub revision: String,
    pub inputs: Vec<String>,
}

impl ManagedWorktrees {
    /// Prepare a reviewable detached candidate, never modifying the user's tree.
    pub fn prepare_integration(
        &self,
        name: &str,
        inputs: &[String],
    ) -> Result<IntegrationCandidate, Error> {
        self.prepare_candidate(name, inputs, None)
    }

    pub fn prepare_frozen_integration(
        &self,
        name: &str,
        frozen: &FrozenIntegration,
    ) -> Result<IntegrationCandidate, Error> {
        self.prepare_candidate(name, &frozen.inputs, Some(frozen))
    }

    fn prepare_candidate(
        &self,
        name: &str,
        inputs: &[String],
        frozen: Option<&FrozenIntegration>,
    ) -> Result<IntegrationCandidate, Error> {
        if inputs.is_empty() || inputs.len() > 128 {
            return Err(Error::from_str(
                "integration requires 1..128 published outputs",
            ));
        }
        let path = self.path(name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        if let Some(frozen) = frozen {
            frozen.validate(repo)?;
        }
        super::super::network::clean_checkout(&repository)
            .map_err(|e| Error::from_str(&e.to_string()))?;
        writes::ensure_commit_policy(repo)?;
        let head = repo.head()?;
        let branch = head.name()?.to_owned();
        let baseline = head.peel_to_commit()?.id();
        let mut revision = baseline;
        for input in inputs {
            operation.check()?;
            let oid = Oid::from_str(input)?;
            // Require a still-pinned immutable publication, not an arbitrary object.
            let mut published = frozen.is_some();
            for reference in repo.references_glob("refs/deepagent/dag-output/*")? {
                if reference?.target() == Some(oid) {
                    published = true;
                    break;
                }
            }
            if !published {
                return Err(Error::from_str(
                    "integration input is not a published output",
                ));
            }
            revision = snapshots::merge(repo, revision, oid)?;
        }
        self.provision(repo, name, path.clone(), revision, None, &operation)?;
        Ok(IntegrationCandidate {
            name: name.into(),
            path,
            branch,
            baseline: baseline.to_string(),
            revision: revision.to_string(),
            inputs: inputs.to_vec(),
        })
    }

    /// Read-only preflight for verification. Apply repeats these same checks
    /// while holding target reference locks; a preflight is not a write grant.
    pub fn check_integration(&self, candidate: &IntegrationCandidate) -> Result<(), Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        self.check_candidate(&repository, candidate)
    }

    fn check_candidate(
        &self,
        repository: &GitRepository,
        candidate: &IntegrationCandidate,
    ) -> Result<(), Error> {
        let repo = &repository.repo;
        super::super::network::clean_checkout(repository)
            .map_err(|e| Error::from_str(&e.to_string()))?;
        let (child, marker, worktree) = self.open(repo, &candidate.name, Some(&candidate.path))?;
        unlocked(&worktree)?;
        let target = Oid::from_str(&candidate.revision)?;
        let previous = Oid::from_str(&candidate.baseline)?;
        if marker.initial != candidate.revision
            || child.head()?.target() != Some(target)
            || !GitRepository::discover(&candidate.path)?
                .unwrap()
                .status()?
                .is_empty()
        {
            return Err(Error::from_str(
                "integration candidate changed; review and validate again",
            ));
        }
        let head = repo.head()?;
        if head.name()? != candidate.branch || head.target() != Some(previous) {
            return Err(Error::from_str(
                "integration baseline changed; rebuild and review candidate",
            ));
        }
        if target != previous && !repo.graph_descendant_of(target, previous)? {
            return Err(Error::from_str("integration is not a fast-forward"));
        }
        Ok(())
    }

    /// A human review applies to one exact candidate. No boolean "tests passed"
    /// supplied by a model or frontend can substitute for automated validation.
    pub fn apply_integration(
        &self,
        candidate: &IntegrationCandidate,
        reviewed_revision: &str,
    ) -> Result<(), Error> {
        if reviewed_revision != candidate.revision {
            return Err(Error::from_str(
                "reviewed revision does not match candidate",
            ));
        }
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let mut transaction = repo.transaction()?;
        transaction.lock_ref("HEAD")?;
        transaction.lock_ref(&candidate.branch)?;
        self.check_candidate(&repository, candidate)?;
        let _mutation = crate::GitContextMutation::new(&repository.root());
        super::super::checkout::apply(
            repo,
            &candidate.branch,
            Oid::from_str(&candidate.baseline)?,
            Oid::from_str(&candidate.revision)?,
            transaction,
            &[],
        )
    }

    /// Explicit reachability-checked collection; never discard unmerged work.
    pub fn collect_output(&self, name: &str, expected: &str) -> Result<(), Error> {
        let path = self.path(name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        if path.exists() || repo.find_worktree(name).is_ok() {
            return Err(Error::from_str(
                "remove the recoverable source worktree before output collection",
            ));
        }
        let oid = Oid::from_str(expected)?;
        let head = repo.head()?.peel_to_commit()?.id();
        if head != oid && !repo.graph_descendant_of(head, oid)? {
            return Err(Error::from_str(
                "output is not integrated into the current branch; retained",
            ));
        }
        remove_bridge(repo, &output_ref(name), oid)
    }
}
