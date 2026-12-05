use deepagent_workspace::git_sdk::{ensure_repository, DiffScope, GitRepository, WriteRequest};
use std::{fs, path::Path, process::Command};

const FILE: &str = "中文 [space].txt";

fn execute(root: &Path, request: WriteRequest) {
    request.execute(root).unwrap();
}
fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    ensure_repository(root.path()).unwrap();
    for (key, value) in [
        ("user.name", "Hunk Fixture"),
        ("user.email", "fixture@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "disabled-hooks"),
        ("core.autocrlf", "false"),
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["config", key, value])
            .status()
            .unwrap()
            .success());
    }
    root
}
fn stage(root: &Path) {
    execute(root, WriteRequest::Stage { paths: None });
}
fn commit(root: &Path) {
    execute(
        root,
        WriteRequest::Commit {
            message: "fixture".into(),
            paths: None,
        },
    );
}
fn baseline(root: &Path) -> String {
    let text = (0..45).map(|n| format!("line {n}\n")).collect::<String>();
    fs::write(root.join(FILE), &text).unwrap();
    stage(root);
    commit(root);
    text
}
fn diff(root: &Path, path: &str, scope: DiffScope) -> String {
    GitRepository::discover(root)
        .unwrap()
        .unwrap()
        .diff(scope, Some(path), 96000)
        .unwrap()
        .text
}
// Same wire shape as GitDiffViewer::buildSingleHunkPatch, independent of SDK parsing.
fn one_hunk(text: &str, selected: usize) -> String {
    let mut header = Vec::new();
    let mut hunks: Vec<Vec<&str>> = Vec::new();
    for line in text.trim_end_matches('\n').split('\n') {
        if line.starts_with("@@") {
            hunks.push(vec![line]);
        } else if let Some(hunk) = hunks.last_mut() {
            hunk.push(line);
        } else {
            header.push(line);
        }
    }
    format!("{}\n{}\n", header.join("\n"), hunks[selected].join("\n"))
}
fn request(path: &str, patch: String, reverse: bool) -> WriteRequest {
    WriteRequest::ApplyHunk {
        path: path.into(),
        patch,
        reverse,
    }
}

#[test]
fn git_sdk_hunks_selective_roundtrip_preserves_other_hunks_and_workdir() {
    let root = fixture();
    let path = root.path();
    let text = baseline(path);
    let changed = text
        .replace("line 2\n", "early changed\nextra line\n")
        .replace("line 35\n", "later changed\n");
    fs::write(path.join(FILE), &changed).unwrap();
    let patch = one_hunk(&diff(path, FILE, DiffScope::Unstaged), 1);
    execute(path, request(FILE, patch, false));
    let staged = diff(path, FILE, DiffScope::Staged);
    assert!(staged.contains("+later changed"));
    assert!(!staged.contains("+early changed"));
    stage(path);
    fs::write(path.join("other.txt"), "other\n").unwrap();
    stage(path);
    let patch = one_hunk(&diff(path, FILE, DiffScope::Staged), 1);
    execute(path, request(FILE, patch, true));
    let staged = diff(path, FILE, DiffScope::Staged);
    assert!(!staged.contains("+later changed"));
    assert!(staged.contains("+early changed"));
    assert!(diff(path, "other.txt", DiffScope::Staged).contains("+other"));
    assert_eq!(fs::read_to_string(path.join(FILE)).unwrap(), changed);
}

#[test]
fn git_sdk_hunks_reject_stale_cross_file_metadata_and_incomplete_patches_atomically() {
    let root = fixture();
    let path = root.path();
    let text = baseline(path);
    fs::write(path.join(FILE), text.replace("line 2", "changed")).unwrap();
    stage(path);
    let stale = diff(path, FILE, DiffScope::Staged);
    fs::write(path.join(FILE), text.replace("line 2", "different")).unwrap();
    stage(path);
    let before = fs::read(path.join(".git/index")).unwrap();
    assert!(request(FILE, stale, true).execute(path).is_err());
    let patch = diff(path, FILE, DiffScope::Staged);
    for invalid in [
        request("../outside", patch.clone(), true),
        request(".git/config", patch.clone(), true),
        request("wrong.txt", patch.clone(), true),
        request(FILE, format!("{patch}{patch}"), true),
        request(FILE, "diff --git a/x b/x\n".into(), false),
    ] {
        assert!(invalid.execute(path).is_err());
        assert_eq!(fs::read(path.join(".git/index")).unwrap(), before);
    }
}

#[test]
fn git_sdk_hunks_handle_unborn_new_and_deleted_files_without_final_newline() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join(FILE), "new text without newline").unwrap();
    let patch = diff(path, FILE, DiffScope::Worktree);
    execute(path, request(FILE, patch, false));
    let patch = diff(path, FILE, DiffScope::Staged);
    execute(path, request(FILE, patch, true));
    assert!(diff(path, FILE, DiffScope::Staged).is_empty());
    assert_eq!(
        fs::read_to_string(path.join(FILE)).unwrap(),
        "new text without newline"
    );
    stage(path);
    commit(path);
    fs::remove_file(path.join(FILE)).unwrap();
    let patch = diff(path, FILE, DiffScope::Unstaged);
    execute(path, request(FILE, patch, false));
    let patch = diff(path, FILE, DiffScope::Staged);
    execute(path, request(FILE, patch, true));
    assert!(diff(path, FILE, DiffScope::Staged).is_empty());
    assert!(!path.join(FILE).exists());
}

#[test]
fn git_sdk_hunks_failed_later_hunk_does_not_partly_write_index() {
    let root = fixture();
    let path = root.path();
    let text = baseline(path);
    fs::write(
        path.join(FILE),
        text.replace("line 2\n", "changed\n")
            .replace("line 35\n", "later\n"),
    )
    .unwrap();
    let patch = diff(path, FILE, DiffScope::Unstaged).replace("-line 35\n", "-wrong old line\n");
    let before = fs::read(path.join(".git/index")).unwrap();
    assert!(request(FILE, patch, false).execute(path).is_err());
    assert_eq!(fs::read(path.join(".git/index")).unwrap(), before);
}

#[test]
fn git_sdk_hunks_keep_crlf_workdir_and_lf_index_unchanged_outside_selection() {
    let root = fixture();
    let path = root.path();
    fs::write(path.join(".gitattributes"), "*.txt text eol=crlf\n").unwrap();
    fs::write(path.join(FILE), "one\r\ntwo\r\n").unwrap();
    stage(path);
    commit(path);
    fs::write(path.join(FILE), "one\r\nchanged\r\n").unwrap();
    let patch = diff(path, FILE, DiffScope::Unstaged);
    execute(path, request(FILE, patch, false));
    assert_eq!(fs::read(path.join(FILE)).unwrap(), b"one\r\nchanged\r\n");
    let patch = diff(path, FILE, DiffScope::Staged);
    assert!(patch.contains("+changed\n"));
    assert!(!patch.contains('\r'));
    execute(path, request(FILE, patch, true));
    assert!(diff(path, FILE, DiffScope::Staged).is_empty());
    assert_eq!(fs::read(path.join(FILE)).unwrap(), b"one\r\nchanged\r\n");
}
