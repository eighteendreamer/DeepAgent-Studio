//! A version-manager executable can stay unchanged while its target disappears.
use deepagent_app_core::runtime_service::*;
use std::{path::Path, sync::Arc};

#[test]
fn unchanged_external_launcher_is_revalidated_once_per_host_without_hot_path_probes() {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let dir = tempfile::tempdir_in(scratch).unwrap();
    let program = dir
        .path()
        .join(if cfg!(windows) { "node.exe" } else { "node" });
    let source = dir.path().join("fixture.rs");
    std::fs::write(
        &source,
        r#"
fn main() {
    use std::io::Write;
    let program = std::env::current_exe().unwrap();
    let mut calls = std::fs::OpenOptions::new().create(true).append(true)
        .open(program.with_extension("calls")).unwrap();
    writeln!(calls, "probe").unwrap();
    if program.with_extension("unavailable").exists() {
        eprintln!("Node.js v999.18.1 is not installed or cannot be found.");
        std::process::exit(1);
    }
    println!("v999.18.1");
}
"#,
    )
    .unwrap();
    assert!(std::process::Command::new("rustc")
        .arg(&source)
        .args(["-o"])
        .arg(&program)
        .status()
        .unwrap()
        .success());
    let service = || {
        RuntimeService::with_registry(
            &[dir.path().join("runtimes")],
            Arc::new(UnavailableDownloader),
            vec![],
        )
        .with_state_root(dir.path())
    };
    let requirement = RuntimeRequirement {
        kind: RuntimeKind::Node,
        version: Some(">=20".into()),
        preference: RuntimePreference::LocalOnly,
    };
    let first = service();
    first
        .resolve_runtime(&requirement, None, Some(&program))
        .unwrap();
    first
        .resolve_runtime(&requirement, None, Some(&program))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(program.with_extension("calls"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    drop(first);
    std::fs::write(
        program.with_extension("unavailable"),
        "target removed; launcher unchanged",
    )
    .unwrap();
    let next = service();
    assert!(
        next.resolve_runtime(&requirement, None, Some(&program))
            .map(|found| found.executable != program)
            .unwrap_or(true),
        "persistent version text is not current executable liveness"
    );
    assert!(next
        .resolve_runtime(&requirement, None, Some(&program))
        .map(|found| found.executable != program)
        .unwrap_or(true));
    assert_eq!(
        std::fs::read_to_string(program.with_extension("calls"))
            .unwrap()
            .lines()
            .count(),
        2,
        "one fresh check per host; repeated resolutions reuse memory"
    );
    let managed = dir
        .path()
        .join("runtimes/sdk")
        .join(program.file_name().unwrap());
    std::fs::create_dir_all(managed.parent().unwrap()).unwrap();
    std::fs::copy(&program, &managed).unwrap();
    let artifact = RuntimeArtifact {
        url: "https://fixture.invalid/node.exe".into(),
        mirror_urls: vec![],
        sha256: None,
        dest_subdir: "sdk".into(),
        file_name: program.file_name().unwrap().to_string_lossy().into_owned(),
        archive: ArchiveKind::Raw,
        probe: None,
        files: vec![],
        allow_unpinned_files: false,
    };
    let service = RuntimeService::with_registry(
        &[dir.path().join("runtimes")],
        Arc::new(UnavailableDownloader),
        vec![RuntimeEntry {
            id: "node-24".into(),
            name: "fixture".into(),
            version: "999.18.1".into(),
            capability: "node".into(),
            size_bytes: 0,
            probe: artifact.file_name.clone(),
            system_probe_paths: vec![],
            artifacts: std::collections::HashMap::from([(Platform::current(), artifact)]),
        }],
    )
    .with_state_root(dir.path());
    let preferred = RuntimeRequirement::prefer_local(RuntimeKind::Node, ">=999");
    let resolved = service
        .resolve_runtime(&preferred, None, Some(&program))
        .unwrap();
    assert_eq!(resolved.source, RuntimeSource::Managed);
    assert_eq!(resolved.executable, managed);
}
