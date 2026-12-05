use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use git2::{Error, IndexAddOption, Oid, Repository, Signature, Status, StatusOptions, Tree};

pub const BASE: &str = "first\nline2\nline3\nline4\nline5\nline6\nline7\nlast\n";

pub struct Fixture {
    pub repo: Repository,
    pub base: Oid,
    // Drop the libgit2 handle before removing its disposable directory on Windows.
    _temp: tempfile::TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repo = Repository::init(temp.path().join("repo")).unwrap();
        let mut config = repo.config().unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        config
            .set_str("core.hooksPath", "disabled-probe-hooks")
            .unwrap();
        let root = repo.workdir().unwrap();
        fs::write(root.join("shared.txt"), BASE).unwrap();
        fs::write(root.join("deleted.txt"), "delete me\n").unwrap();
        fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        let base = commit_all(&repo, "fixture");
        Self {
            _temp: temp,
            repo,
            base,
        }
    }

    pub fn root(&self) -> &Path {
        self.repo.workdir().unwrap()
    }
    pub fn write(&self, path: &str, content: &str) {
        fs::write(self.root().join(path), content).unwrap();
    }
    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(&self.repo)
    }
    pub fn child(&self, name: &str, base: Oid) -> Repository {
        let commit = self.repo.find_commit(base).unwrap();
        let branch = self
            .repo
            .branch(&format!("probe/{name}"), &commit, false)
            .unwrap();
        let mut options = git2::WorktreeAddOptions::new();
        options.reference(Some(branch.get()));
        let path = self._temp.path().join(format!("worktree-{name}"));
        self.repo
            .worktree(&format!("agent-{name}"), &path, Some(&options))
            .unwrap();
        Repository::open(path).unwrap()
    }
    pub fn cli_out(&self, args: &[&str]) -> Output {
        cli_out(self.root(), args)
    }
    pub fn cli(&self, args: &[&str]) -> String {
        let out = self.cli_out(args);
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

// Git is an independent oracle only. Fixture setup and mutations use the SDK.
pub fn cli_out(root: &Path, args: &[&str]) -> Output {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .output()
        .expect("Git CLI required as independent P0 oracle")
}

pub fn stage(repo: &Repository, path: &str) {
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(path)).unwrap();
    index.write().unwrap();
}

pub fn commit_all(repo: &Repository, message: &str) -> Oid {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], IndexAddOption::DEFAULT, None).unwrap();
    index.update_all(["*"], None).unwrap();
    let tree_id = index.write_tree().unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<_> = parent.iter().collect();
    let sig = signature();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
        .unwrap()
}

pub fn signature() -> Signature<'static> {
    Signature::now("SDK Probe", "probe@example.invalid").unwrap()
}
pub fn read(repo: &Repository, path: &str) -> String {
    fs::read_to_string(repo.workdir().unwrap().join(path)).unwrap()
}
pub fn blob(repo: &Repository, tree: &Tree<'_>, path: &str) -> String {
    let entry = tree.get_path(Path::new(path)).unwrap();
    String::from_utf8(repo.find_blob(entry.id()).unwrap().content().to_vec()).unwrap()
}

pub fn status(repo: &Repository) -> BTreeMap<String, Status> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true);
    repo.statuses(Some(&mut opts))
        .unwrap()
        .iter()
        .map(|e| (e.path().unwrap().to_owned(), e.status()))
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fingerprint {
    head: Oid,
    index: Vec<u8>,
    status: BTreeMap<String, Status>,
}
pub fn fingerprint(repo: &Repository) -> Fingerprint {
    Fingerprint {
        head: repo.head().unwrap().target().unwrap(),
        index: fs::read(repo.path().join("index")).unwrap(),
        status: status(repo),
    }
}

pub fn assert_status_matches_cli(repo: &Repository) {
    let out = cli_out(
        repo.workdir().unwrap(),
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    );
    assert!(out.status.success());
    let raw = String::from_utf8(out.stdout).unwrap();
    let paths: Vec<_> = raw
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(|s| s[3..].to_owned())
        .collect();
    assert_eq!(
        paths.into_iter().collect::<std::collections::BTreeSet<_>>(),
        status(repo).into_keys().collect()
    );
}

// Dedicated handle and index: never replace the live repository handle's index.
pub fn snapshot(repo: &Repository, reference: &str) -> Result<Oid, Error> {
    if repo.index()?.has_conflicts() {
        return Err(Error::from_str("resolve index conflicts before publishing"));
    }
    let isolated = Repository::open(
        repo.workdir()
            .ok_or_else(|| Error::from_str("bare repository"))?,
    )?;
    let temp = tempfile::tempdir().map_err(|e| Error::from_str(&e.to_string()))?;
    let mut index = git2::Index::open(&temp.path().join("snapshot-index"))?;
    isolated.set_index(&mut index)?;
    let parent = isolated.head()?.peel_to_commit()?;
    index.read_tree(&parent.tree()?)?;
    index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    let tree_id = index.write_tree()?;
    let tree = isolated.find_tree(tree_id)?;
    let sig = signature();
    let oid = isolated.commit(None, &sig, &sig, "P0 immutable output", &tree, &[&parent])?;
    // Create-only CAS: a zero expected OID means the output ref must be absent.
    // libgit2 1.9.7's non-forced reference() can overwrite a shared loose ref
    // when invoked through a linked worktree; do not use it as a publication guard.
    isolated.reference_matching(reference, oid, true, Oid::ZERO_SHA1, "P0 publish output")?;
    Ok(oid)
}
pub fn merge(repo: &Repository, ours: Oid, theirs: Oid) -> Result<Oid, Error> {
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
        return Err(Error::from_str(
            "integration conflict: retain both source worktrees",
        ));
    }
    let tree_id = index.write_tree_to(repo)?;
    let tree = repo.find_tree(tree_id)?;
    let sig = signature();
    repo.commit(None, &sig, &sig, "P0 integration", &tree, &[&ours, &theirs])
}
