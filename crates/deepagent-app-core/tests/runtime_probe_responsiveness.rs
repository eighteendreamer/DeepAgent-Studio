//! Broken SDK wrappers must not be retried by every request or block cached SDKs.
use deepagent_app_core::{
    RuntimeKind, RuntimePreference, RuntimeRequirement, RuntimeService, UnavailableDownloader,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn fixture() -> &'static tempfile::TempDir {
    static FIXTURE: OnceLock<tempfile::TempDir> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("probe.rs");
        std::fs::write(&source, r#"
use std::{fs,io::Write};
fn main(){let exe=std::env::current_exe().unwrap();
let mut calls=fs::OpenOptions::new().create(true).append(true).open(exe.with_extension("calls")).unwrap();writeln!(calls,"called").unwrap();drop(calls);
let mode=fs::read_to_string(exe.with_extension("mode")).unwrap();
if mode=="hang" {std::thread::sleep(std::time::Duration::from_secs(30));}
if mode=="broken" {eprintln!("Node 24.18.1 is not installed");std::process::exit(1);}
println!("v24.22.0");}
"#).unwrap();
        assert!(std::process::Command::new("rustc").args(["--edition=2021"])
            .arg(&source).arg("-o").arg(root.path().join(binary("probe")))
            .status().unwrap().success());
        root
    })
}

fn binary(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}
fn place(root: &Path, name: &str, mode: &str) -> PathBuf {
    let exe = root.join(binary(name));
    std::fs::copy(fixture().path().join(binary("probe")), &exe).unwrap();
    std::fs::write(exe.with_extension("mode"), mode).unwrap();
    exe
}
fn service(root: &Path) -> RuntimeService {
    RuntimeService::with_registry(&[], Arc::new(UnavailableDownloader), vec![])
        .with_state_root(root)
}
fn resolve(service: &RuntimeService, exe: &Path) -> bool {
    service
        .resolve_runtime(
            &RuntimeRequirement {
                kind: RuntimeKind::Node,
                version: None,
                preference: RuntimePreference::LocalOnly,
            },
            None,
            Some(exe),
        )
        .is_ok_and(|resolved| {
            resolved.executable.canonicalize().unwrap() == exe.canonicalize().unwrap()
        })
}
fn count(exe: &Path) -> usize {
    std::fs::read_to_string(exe.with_extension("calls"))
        .unwrap()
        .lines()
        .count()
}

#[test]
fn failed_probe_is_reused_across_calls_and_restart_until_retry_expiry() {
    let root = tempfile::tempdir().unwrap();
    let exe = place(root.path(), "broken", "broken");
    let first = service(root.path());
    assert!(!resolve(&first, &exe));
    for _ in 0..5 {
        assert!(!resolve(&first, &exe));
    }
    let restarted = service(root.path());
    assert!(!resolve(&restarted, &exe));
    assert_eq!(count(&exe), 1);
    for entry in std::fs::read_dir(root.path().join("cache/runtime-probes")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        record["failed_at"] = serde_json::to_value(std::time::UNIX_EPOCH).unwrap();
        std::fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    assert!(!resolve(&service(root.path()), &exe));
    assert_eq!(count(&exe), 2);
}

#[test]
fn timed_out_probe_does_not_block_cached_other_runtime_or_leave_the_probe_running() {
    let root = tempfile::tempdir().unwrap();
    let good = place(root.path(), "good", "ok");
    let slow = place(root.path(), "slow", "hang");
    let service = Arc::new(service(root.path()));
    assert!(resolve(&service, &good));
    let worker = service.clone();
    let slow_clone = slow.clone();
    let started = Instant::now();
    let probe = std::thread::spawn(move || assert!(!resolve(&worker, &slow_clone)));
    while !slow.with_extension("calls").exists() {
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    let cached = Instant::now();
    assert!(resolve(&service, &good));
    assert!(cached.elapsed() < Duration::from_millis(200));
    probe.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(6));
    assert_eq!(count(&good), 1);
    assert!(!resolve(&service, &slow));
    assert_eq!(count(&slow), 1);
}
