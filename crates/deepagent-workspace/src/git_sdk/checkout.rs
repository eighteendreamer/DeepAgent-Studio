//! One durable boundary for pull and reviewed integration checkouts.
use super::{writes::WriteLock, GitRepository};
use git2::{build::CheckoutBuilder, Error, Oid, Repository, Transaction};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, time::Duration};

const JOURNAL: &str = "deepagent-checkout.json";
mod reference_locks;

#[derive(Debug, Serialize, Deserialize)]
pub struct CheckoutRecovery {
    pub branch: String,
    pub previous: String,
    pub target: String,
    #[serde(default)]
    locks: Vec<reference_locks::OwnedLock>,
}

pub(super) fn apply(
    repo: &Repository,
    branch: &str,
    previous: Oid,
    target: Oid,
    transaction: Transaction<'_>,
    additional_locks: &[&str],
) -> Result<(), Error> {
    apply_with(
        repo,
        branch,
        previous,
        target,
        transaction,
        additional_locks,
        |_| Ok(()),
    )
}

fn apply_with(
    repo: &Repository,
    branch: &str,
    previous: Oid,
    target: Oid,
    mut transaction: Transaction<'_>,
    additional_locks: &[&str],
    mut checkpoint: impl FnMut(u8) -> Result<(), Error>,
) -> Result<(), Error> {
    let tree = repo.find_commit(target)?.tree()?;
    super::network::checkout_attributes(repo, &tree)
        .map_err(|e| Error::from_str(&e.to_string()))?;
    repo.checkout_tree(
        tree.as_object(),
        Some(CheckoutBuilder::new().dry_run().overwrite_ignored(false)),
    )?;
    transaction.set_target(branch, target, None, "DeepAgent reviewed fast-forward")?;
    let journal = CheckoutRecovery {
        branch: branch.into(),
        previous: previous.to_string(),
        target: target.to_string(),
        locks: reference_locks::capture(repo, branch, additional_locks)?,
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(repo.path().join(JOURNAL))
        .map_err(io)?;
    file.write_all(&serde_json::to_vec(&journal).map_err(|e| Error::from_str(&e.to_string()))?)
        .map_err(io)?;
    file.sync_all().map_err(io)?;
    drop(file);
    checkpoint(1)?;
    // A failure deliberately retains the journal. No timeout kills this local operation.
    repo.checkout_tree(
        tree.as_object(),
        Some(CheckoutBuilder::new().safe().overwrite_ignored(false)),
    )?;
    checkpoint(2)?;
    transaction.commit()?;
    checkpoint(3)?;
    fs::remove_file(repo.path().join(JOURNAL)).map_err(io)
}

impl GitRepository {
    pub fn checkout_recovery(&self) -> Result<Option<CheckoutRecovery>, Error> {
        let path = self.repo.path().join(JOURNAL);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(value) => value,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io(e)),
        };
        if metadata.file_type().is_symlink() || metadata.len() > 4096 {
            return Err(Error::from_str("invalid checkout recovery journal"));
        }
        serde_json::from_slice(&fs::read(path).map_err(io)?)
            .map(Some)
            .map_err(|_| Error::from_str("invalid checkout recovery journal"))
    }

    /// Reconcile only complete old/new states. Mixed checkout or user edits need
    /// manual inspection; recovery never resets files or deletes user changes.
    pub fn recover_checkout(&self) -> Result<String, Error> {
        let repo = &self.repo;
        let _lock = WriteLock::acquire_recovery(repo, Duration::ZERO)?;
        let pending = self
            .checkout_recovery()?
            .ok_or_else(|| Error::from_str("no pending checkout"))?;
        let old = Oid::from_str(&pending.previous)?;
        let new = Oid::from_str(&pending.target)?;
        reference_locks::retire(repo, &pending.locks, new)?;
        let mut transaction = repo.transaction()?;
        transaction.lock_ref("HEAD")?;
        transaction.lock_ref(&pending.branch)?;
        let head = repo.head()?;
        if head.name()? != pending.branch
            || ![Some(old), Some(new)].contains(&head.target())
            || repo.state() != git2::RepositoryState::Clean
            || (old != new && !repo.graph_descendant_of(new, old)?)
        {
            return Err(Error::from_str(
                "checkout recovery HEAD changed; files retained",
            ));
        }
        let at_new = matches_tree(repo, new)?;
        let at_old = matches_tree(repo, old)?;
        let final_oid = if at_new {
            new
        } else if at_old && head.target() == Some(old) {
            old
        } else {
            return Err(Error::from_str(
                "checkout recovery has mixed files or user edits; inspect manually",
            ));
        };
        transaction.set_target(
            &pending.branch,
            final_oid,
            None,
            "DeepAgent checkout recovery",
        )?;
        transaction.commit()?;
        fs::remove_file(repo.path().join(JOURNAL)).map_err(io)?;
        let _mutation = crate::GitContextMutation::new(&self.root());
        Ok(final_oid.to_string())
    }
}

fn matches_tree(repo: &Repository, oid: Oid) -> Result<bool, Error> {
    let tree = repo.find_commit(oid)?.tree()?;
    let index = repo.index()?;
    Ok(!index.has_conflicts()
        && repo
            .diff_tree_to_index(Some(&tree), Some(&index), None)?
            .deltas()
            .len()
            == 0
        && repo
            .diff_index_to_workdir(Some(&index), None)?
            .deltas()
            .len()
            == 0)
}
fn io(e: std::io::Error) -> Error {
    Error::from_str(&format!("checkout journal: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Repository, Oid, Oid, String) {
        let root = tempfile::tempdir().unwrap();
        let repo = Repository::init(root.path()).unwrap();
        repo.config()
            .unwrap()
            .set_str("core.hooksPath", "disabled-fixture-hooks")
            .unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        fs::write(root.path().join("file"), "old\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("file")).unwrap();
        index.write().unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let old = repo
            .commit(Some("HEAD"), &sig, &sig, "old", &tree, &[])
            .unwrap();
        let mut builder = repo.treebuilder(Some(&tree)).unwrap();
        builder
            .insert("file", repo.blob(b"new\n").unwrap(), 0o100644)
            .unwrap();
        let target = repo
            .commit(
                None,
                &sig,
                &sig,
                "new",
                &repo.find_tree(builder.write().unwrap()).unwrap(),
                &[&repo.find_commit(old).unwrap()],
            )
            .unwrap();
        let branch = repo.head().unwrap().name().unwrap().to_owned();
        drop(builder);
        drop(tree);
        (root, repo, old, target, branch)
    }
    #[test]
    fn git_checkout_recovery_reconciles_each_durable_boundary_without_resetting_edits() {
        for stage in 1..=3 {
            let (root, repo, old, target, branch) = fixture();
            let mut tx = repo.transaction().unwrap();
            tx.lock_ref("HEAD").unwrap();
            tx.lock_ref(&branch).unwrap();
            assert!(
                apply_with(&repo, &branch, old, target, tx, &[], |at| if at == stage {
                    Err(Error::from_str("injected fault"))
                } else {
                    Ok(())
                })
                .is_err()
            );
            assert!(WriteLock::acquire(&repo).is_err());
            let sdk = GitRepository::discover(root.path()).unwrap().unwrap();
            let original = fs::read(root.path().join("file")).unwrap();
            fs::write(root.path().join("file"), "user edits\n").unwrap();
            assert!(sdk.recover_checkout().is_err());
            assert_eq!(
                fs::read_to_string(root.path().join("file")).unwrap(),
                "user edits\n"
            );
            fs::write(root.path().join("file"), original).unwrap();
            let expected = if stage == 1 { old } else { target };
            assert_eq!(sdk.recover_checkout().unwrap(), expected.to_string());
            assert!(sdk.checkout_recovery().unwrap().is_none());
            assert!(WriteLock::acquire(&repo).is_ok());
        }
    }

    #[cfg(windows)]
    #[test]
    fn git_checkout_recovers_after_process_exit_without_destructors() {
        if let Some(root) = std::env::var_os("DEEPAGENT_CHECKOUT_CRASH_ROOT") {
            let repo = Repository::open(root).unwrap();
            let branch = repo.head().unwrap().name().unwrap().to_owned();
            let old = repo.head().unwrap().target().unwrap();
            let target =
                Oid::from_str(&std::env::var("DEEPAGENT_CHECKOUT_CRASH_TARGET").unwrap()).unwrap();
            let stage: u8 = std::env::var("DEEPAGENT_CHECKOUT_CRASH_STAGE")
                .unwrap()
                .parse()
                .unwrap();
            let mut tx = repo.transaction().unwrap();
            tx.lock_ref("HEAD").unwrap();
            tx.lock_ref(&branch).unwrap();
            apply_with(&repo, &branch, old, target, tx, &[], |at| {
                if at == stage {
                    std::process::exit(23);
                }
                Ok(())
            })
            .unwrap();
            panic!("fault checkpoint not reached");
        }
        for stage in 1..=3 {
            let (root, _repo, old, target, _branch) = fixture();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "git_sdk::checkout::tests::git_checkout_recovers_after_process_exit_without_destructors"])
                .env("DEEPAGENT_CHECKOUT_CRASH_ROOT", root.path())
                .env("DEEPAGENT_CHECKOUT_CRASH_TARGET", target.to_string())
                .env("DEEPAGENT_CHECKOUT_CRASH_STAGE", stage.to_string()).output().unwrap();
            assert_eq!(
                child.status.code(),
                Some(23),
                "{}",
                String::from_utf8_lossy(&child.stderr)
            );
            let sdk = GitRepository::discover(root.path()).unwrap().unwrap();
            if stage == 2 {
                let lock = sdk.repo.path().join("HEAD.lock");
                let retained = sdk.repo.path().join("HEAD.retained-test-lock");
                fs::rename(&lock, &retained).unwrap();
                fs::write(&lock, "").unwrap();
                assert!(sdk
                    .recover_checkout()
                    .unwrap_err()
                    .to_string()
                    .contains("identity changed"));
                assert!(
                    lock.exists(),
                    "never delete a replacement lock, even with identical bytes"
                );
                fs::remove_file(&lock).unwrap();
                fs::rename(&retained, &lock).unwrap();
            }
            assert_eq!(
                sdk.recover_checkout().unwrap(),
                if stage == 1 { old } else { target }.to_string()
            );
        }
    }
}
