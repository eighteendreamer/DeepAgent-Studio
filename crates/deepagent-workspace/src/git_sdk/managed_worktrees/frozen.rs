//! Queue-owned references keep delivery objects reachable independently of the
//! source worktree. A failed multi-ref transaction may leave pins; retry checks
//! exact targets and repairs missing pins, never overwriting a foreign value.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenIntegration {
    pub id: String,
    pub branch: String,
    pub baseline: String,
    pub inputs: Vec<String>,
}

impl FrozenIntegration {
    fn references(&self) -> Result<Vec<(String, Oid)>, Error> {
        if self.id.len() != 64
            || !self.id.bytes().all(|c| c.is_ascii_hexdigit())
            || self.inputs.is_empty()
            || self.inputs.len() > 128
            || !self.branch.starts_with("refs/heads/")
            || !git2::Reference::is_valid_name(&self.branch)
        {
            return Err(Error::from_str("invalid frozen integration identity"));
        }
        let prefix = format!("refs/deepagent/integration/{}", self.id);
        let mut references = vec![(format!("{prefix}/baseline"), Oid::from_str(&self.baseline)?)];
        for (index, input) in self.inputs.iter().enumerate() {
            references.push((format!("{prefix}/input-{index:03}"), Oid::from_str(input)?));
        }
        Ok(references)
    }

    pub(super) fn validate(&self, repo: &Repository) -> Result<(), Error> {
        for (name, oid) in self.references()? {
            if repo.find_reference(&name)?.target() != Some(oid) {
                return Err(Error::from_str(
                    "frozen integration reference changed; retained for inspection",
                ));
            }
        }
        let head = repo.head()?;
        if head.name()? != self.branch {
            return Err(Error::from_str(
                "delivery target branch changed; switch back before integration",
            ));
        }
        let baseline = Oid::from_str(&self.baseline)?;
        let current = head.peel_to_commit()?.id();
        if current != baseline && !repo.graph_descendant_of(current, baseline)? {
            return Err(Error::from_str(
                "delivery target history was rewritten; explicit re-planning required",
            ));
        }
        Ok(())
    }
}

impl ManagedWorktrees {
    pub fn freeze_integration(
        &self,
        id: &str,
        inputs: &[String],
    ) -> Result<FrozenIntegration, Error> {
        self.freeze_integration_for(id, inputs, &self.baseline_state()?)
    }

    pub fn freeze_integration_for(
        &self,
        id: &str,
        inputs: &[String],
        target: &WorktreeBaseline,
    ) -> Result<FrozenIntegration, Error> {
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        if repo.head_detached()? {
            return Err(Error::from_str(
                "delivery requires an attached target branch",
            ));
        }
        let head = repo.head()?;
        let branch = target
            .branch
            .as_deref()
            .ok_or_else(|| Error::from_str("delivery requires an attached target branch"))?;
        if head.name()? != branch {
            return Err(Error::from_str(
                "delivery target branch changed during agent execution",
            ));
        }
        let initial = Oid::from_str(&target.revision)?;
        let current = head.peel_to_commit()?.id();
        if current != initial && !repo.graph_descendant_of(current, initial)? {
            return Err(Error::from_str(
                "delivery target history changed during agent execution",
            ));
        }
        let frozen = FrozenIntegration {
            id: id.into(),
            branch: branch.into(),
            baseline: target.revision.clone(),
            inputs: inputs.to_vec(),
        };
        let pins = frozen.references()?;
        writes::ensure_hooks_supported(repo, &["reference-transaction"])?;
        let mut transaction = repo.transaction()?;
        // Lock source publications as well: external Git cannot change their
        // targets between checking the publication and creating queue pins.
        let mut sources = std::collections::BTreeMap::new();
        let wanted = inputs
            .iter()
            .map(|value| Oid::from_str(value))
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        for reference in repo.references_glob("refs/deepagent/dag-output/*")? {
            operation.check()?;
            let reference = reference?;
            if let Some(oid) = reference.target().filter(|id| wanted.contains(id)) {
                sources.insert(reference.name()?.to_string(), oid);
            }
        }
        if wanted
            .iter()
            .any(|oid| !sources.values().any(|source| source == oid))
        {
            return Err(Error::from_str(
                "delivery input is not an immutable published output",
            ));
        }
        for name in sources.keys() {
            transaction.lock_ref(name)?;
        }
        for (name, oid) in &sources {
            if repo.find_reference(name)?.target() != Some(*oid) {
                return Err(Error::from_str("source publication changed during freeze"));
            }
        }
        for (name, oid) in pins {
            operation.check()?;
            repo.find_commit(oid)?;
            transaction.lock_ref(&name)?;
            match repo.find_reference(&name) {
                Ok(reference) if reference.target() == Some(oid) => {}
                Ok(_) => {
                    return Err(Error::from_str(
                        "existing queue pin differs; source retained",
                    ))
                }
                Err(e) if e.code() == git2::ErrorCode::NotFound => {
                    transaction.set_target(&name, oid, None, "DeepAgent freeze delivery")?;
                }
                Err(e) => return Err(e),
            }
        }
        transaction.commit()?;
        Ok(frozen)
    }

    /// Called only after durable archive publication. Removing pins never
    /// removes objects or source publications, including abandoned output.
    pub fn release_integration(&self, frozen: &FrozenIntegration) -> Result<(), Error> {
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let mut transaction = repo.transaction()?;
        for (name, oid) in frozen.references()? {
            transaction.lock_ref(&name)?;
            match repo.find_reference(&name) {
                Ok(reference) if reference.target() == Some(oid) => transaction.remove(&name)?,
                Ok(_) => {
                    return Err(Error::from_str(
                        "queue pin changed; refusing reference cleanup",
                    ))
                }
                Err(e) if e.code() == git2::ErrorCode::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        transaction.commit()
    }
}
