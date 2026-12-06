//! Disposable actual-SDK fixtures for check-git-settings.native.cjs.
use deepagent_workspace::git_sdk::ManagedWorktrees;
use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature};
use serde_json::json;
use std::{fs, path::Path};

const TEXT: &str = "first\n1\n2\n3\n4\n5\n6\nlast\n";
fn commit(repo: &Repository) -> String {
    let mut index = repo.index().unwrap();
    index.add_all(["*"], IndexAddOption::DEFAULT, None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("P3 Desktop Fixture", "fixture@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "synthetic acceptance",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap()
    .to_string()
}
fn init(path: &Path) -> Repository {
    assert!(!path.exists(), "never replace an existing fixture");
    let repo = Repository::init_opts(
        path,
        RepositoryInitOptions::new()
            .initial_head("main")
            .external_template(false),
    )
    .unwrap();
    let mut config = repo.config().unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    config.set_str("user.name", "P3 Desktop Fixture").unwrap();
    config
        .set_str("user.email", "fixture@example.invalid")
        .unwrap();
    fs::write(repo.path().join("info").join("exclude"), ".deepagent/\n").unwrap();
    fs::write(path.join("shared.txt"), TEXT).unwrap();
    commit(&repo);
    repo
}
fn main() {
    let root_arg = std::env::args()
        .nth(2)
        .expect("provide a disposable fixture root");
    let root = Path::new(&root_arg);
    let path = root.join("p3-native-main");
    let mode = std::env::args().nth(1).unwrap_or_else(|| "inspect".into());
    if matches!(mode.as_str(), "create" | "create-verify") {
        let repo = init(&path);
        init(&root.join("p3-native-other"));
        let manager = ManagedWorktrees::new(&path, ManagedWorktrees::dag_base(&path));
        let baseline = manager.baseline_state().unwrap();
        let mut outputs = serde_json::Map::new();
        for (name, text) in [
            ("agent-a", TEXT.replace("first", "agent-a")),
            ("agent-b", TEXT.replace("last", "agent-b")),
            (
                "agent-conflict",
                TEXT.replace("first", "conflicting-reason"),
            ),
        ] {
            let source = manager.create(name, &baseline.revision, &[]).unwrap();
            fs::write(source.join("shared.txt"), text).unwrap();
            if mode == "create-verify" && name == "agent-a" {
                fs::write(source.join("Cargo.toml"), "[package]\nname='desktop-verification-fixture'\nversion='0.0.0'\nedition='2021'\n[workspace]\n").unwrap();
                fs::create_dir(source.join("src")).unwrap();
                fs::write(source.join("src/lib.rs"), "pub fn answer() -> u8 { 42 }\n").unwrap();
                fs::write(source.join(".gitignore"), "/target/\n/Cargo.lock\n").unwrap();
            }
            outputs.insert(
                name.into(),
                json!({"source":source,"revision":manager.snapshot(name,&source).unwrap()}),
            );
        }
        let metadata = json!({"root":path,"other":root.join("p3-native-other"),"baseline":baseline,"outputs":outputs});
        fs::write(
            root.join("fixture.json"),
            serde_json::to_vec_pretty(&metadata).unwrap(),
        )
        .unwrap();
        println!("{metadata}");
        drop(repo);
        return;
    }
    assert!(
        root.join("fixture.json").is_file(),
        "requires fixture metadata"
    );
    let repo = Repository::open(&path).unwrap();
    match mode.as_str() {
        "advance" => {
            fs::write(path.join("main-only.txt"), "keep newer main commit\n").unwrap();
            commit(&repo);
        }
        "other" => {
            if repo.find_branch("other", git2::BranchType::Local).is_err() {
                repo.branch(
                    "other",
                    &repo.head().unwrap().peel_to_commit().unwrap(),
                    false,
                )
                .unwrap();
            }
            repo.set_head("refs/heads/other").unwrap();
        }
        "main" => {
            repo.set_head("refs/heads/main").unwrap();
        }
        "source-edit" => {
            let source = ManagedWorktrees::dag_base(&path).join("agent-a");
            fs::write(
                source.join("shared.txt"),
                "later source edits are not part of delivery\n",
            )
            .unwrap();
            repo.find_reference("refs/deepagent/dag-output/agent-a")
                .unwrap()
                .delete()
                .unwrap();
        }
        "inspect" => (),
        _ => panic!("unknown fixture action"),
    }
    println!(
        "{}",
        json!({"head":repo.head().unwrap().target().unwrap().to_string(),
        "branch":repo.head().unwrap().name().unwrap(),
        "content":fs::read_to_string(path.join("shared.txt")).unwrap(),
        "mainOnly":fs::read_to_string(path.join("main-only.txt")).ok(),
        "queuePins":repo.references_glob("refs/deepagent/integration/*").unwrap().count()})
    );
}
