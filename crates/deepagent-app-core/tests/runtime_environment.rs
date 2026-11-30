//! Resolve real synthetic executables, then launch children with the shared
//! environment. PATH changes stay inside isolated test processes.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use deepagent_app_core::{
    default_registry, Platform, RuntimeBroker, RuntimeKind, RuntimePreference, RuntimeRequirement,
    RuntimeService, RuntimeSource, UnavailableDownloader,
};

const CHILD_ROOT: &str = "DEEPAGENT_RUNTIME_ENV_FIXTURE_ROOT";

fn binary(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn kinds() -> [(RuntimeKind, &'static str, &'static str, &'static str); 3] {
    [
        (RuntimeKind::Node, "node", "node-24", "24.21.0"),
        (RuntimeKind::Python, "python", "python-3.11", "3.11.9"),
        (RuntimeKind::Java, "java", "jdk-17", "17.0.20"),
    ]
}

fn place(fixture: &Path, dir: &Path, name: &str, version: &str, broken: bool) {
    std::fs::create_dir_all(dir).unwrap();
    let executable = dir.join(binary(name));
    std::fs::copy(fixture, &executable).unwrap();
    std::fs::write(
        executable.with_extension("fixture"),
        format!("{}\n{version}", if broken { "broken" } else { "ok" }),
    )
    .unwrap();
}

fn broker(root: &Path) -> RuntimeBroker {
    let mut registry = default_registry();
    registry.retain(|entry| kinds().iter().any(|(_, _, id, _)| entry.id == *id));
    for entry in &mut registry {
        let (_, command, _, _) = kinds()
            .into_iter()
            .find(|(_, _, id, _)| entry.id == *id)
            .unwrap();
        let template = entry.artifacts.values().next().unwrap().clone();
        let artifact = entry
            .artifacts
            .entry(Platform::current())
            .or_insert(template);
        artifact.dest_subdir = format!("managed/{}", entry.id);
        artifact.probe = Some(binary(command));
        entry.probe = binary(command);
        entry.system_probe_paths.clear();
    }
    RuntimeBroker::new(Arc::new(
        RuntimeService::with_registry(
            &[root.to_path_buf()],
            Arc::new(UnavailableDownloader),
            registry,
        )
        .with_state_root(root),
    ))
}

fn requirement(kind: RuntimeKind) -> RuntimeRequirement {
    let version = match kind {
        RuntimeKind::Node => ">=20.19",
        RuntimeKind::Python => ">=3.11",
        RuntimeKind::Java => ">=17",
    };
    RuntimeRequirement::prefer_local(kind, version)
}

fn execute(environment: &BTreeMap<String, String>, name: &str) -> std::process::Output {
    // A shell must actually search the injected PATH; an absolute runtime
    // variable alone would miss the npm/npx-style failure being reproduced.
    #[cfg(windows)]
    let mut command = {
        let mut command =
            Command::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()));
        command.args(["/d", "/c", &format!("{name} --version")]);
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &format!("{name} --version")]);
        command
    };
    command.envs(environment).output().unwrap()
}

#[test]
fn global_runtime_fallback_drives_real_child_commands() {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let mode = std::env::var("DEEPAGENT_RUNTIME_ENV_FIXTURE_MODE").unwrap();
        if mode == "legacy-cache" {
            let initial = broker(&root);
            for (kind, command, _, version) in kinds() {
                let path = root.join("broken").join(binary(command));
                initial
                    .resolve(&requirement(kind), None, Some(&path))
                    .unwrap();
                // The wrapper itself is unchanged, but its external target
                // disappears. Recreate v1's cached positive result.
                std::fs::write(path.with_extension("fixture"), format!("broken\n{version}"))
                    .unwrap();
            }
            for entry in std::fs::read_dir(root.join("cache/runtime-probes")).unwrap() {
                let path = entry.unwrap().path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "json")
                {
                    let mut record: serde_json::Value =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    record["schema_version"] = 1.into();
                    std::fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
                }
            }
        }
        let broker = broker(&root);
        let original_path = std::env::var_os("PATH");
        let environment = broker.build_process_environment(None);
        let managed = mode == "managed" || mode == "legacy-cache";
        let expected_source = if managed {
            RuntimeSource::Managed
        } else {
            RuntimeSource::Local
        };
        for (kind, command, id, version) in kinds() {
            let found = broker.resolve(&requirement(kind), None, None).unwrap();
            assert_eq!(found.source, expected_source, "{mode}: {command}");
            let expected_dir = if managed {
                root.join("managed").join(id)
            } else {
                root.join("local")
            };
            assert_eq!(
                std::fs::canonicalize(&found.executable).unwrap(),
                std::fs::canonicalize(expected_dir.join(binary(command))).unwrap(),
                "{mode}: {command}"
            );
            let output = execute(&environment, command);
            assert!(
                output.status.success(),
                "{mode}: {command}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let expected_version = if !managed && command == "node" {
                "24.22.0"
            } else {
                version
            };
            assert!(
                String::from_utf8_lossy(&output.stdout).contains(expected_version),
                "{mode}: {command}"
            );
            if managed {
                assert!(broker
                    .resolve(
                        &RuntimeRequirement {
                            preference: RuntimePreference::LocalOnly,
                            ..requirement(kind)
                        },
                        None,
                        None
                    )
                    .is_err());
            }
        }
        for companion in ["npm", "npx", "pip", "javac"] {
            let result = execute(&environment, companion);
            assert!(result.status.success(), "{mode}: {companion}");
            if mode == "user-companions" {
                assert!(
                    String::from_utf8_lossy(&result.stdout).contains("24.22.0"),
                    "prefer usable user companion: {companion}"
                );
            }
        }
        assert_eq!(
            std::env::var_os("PATH"),
            original_path,
            "broker must not mutate the parent environment"
        );
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("fixture.rs");
    std::fs::write(
        &source,
        r#"
fn main() {
    let executable = std::env::current_exe().unwrap();
    let text = std::fs::read_to_string(executable.with_extension("fixture")).unwrap();
    let mut lines = text.lines();
    let broken = lines.next() == Some("broken");
    let version = lines.next().unwrap();
    if broken {
        eprintln!("Runtime v{version} is not installed or cannot be found.");
        std::process::exit(1);
    }
    println!("runtime {version}");
}
"#,
    )
    .unwrap();
    let fixture = root.path().join(binary("fixture"));
    let compiled = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(&source)
        .arg("-o")
        .arg(&fixture)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    for mode in [
        "managed",
        "local",
        "broken-then-local",
        "later-compatible-local",
        "injected-managed-before-local",
        "legacy-cache",
        "local-without-companions",
        "user-companions",
    ] {
        let case_root = root.path().join(mode);
        for (_, name, id, version) in kinds() {
            place(
                &fixture,
                &case_root.join("broken"),
                name,
                if mode == "later-compatible-local" {
                    "1.0.0"
                } else {
                    version
                },
                mode != "later-compatible-local" && mode != "legacy-cache",
            );
            place(
                &fixture,
                &case_root.join("managed").join(id),
                name,
                version,
                false,
            );
            if mode != "managed" && mode != "legacy-cache" {
                place(
                    &fixture,
                    &case_root.join("local"),
                    name,
                    if name == "node" { "24.22.0" } else { version },
                    false,
                );
            }
        }
        for (companion, id) in [
            ("npm", "node-24"),
            ("npx", "node-24"),
            ("pip", "python-3.11"),
            ("javac", "jdk-17"),
        ] {
            place(
                &fixture,
                &case_root.join("broken"),
                companion,
                "24.18.1",
                true,
            );
            place(
                &fixture,
                &case_root.join("managed").join(id),
                companion,
                "24.21.0",
                false,
            );
            if mode == "user-companions" {
                place(
                    &fixture,
                    &case_root.join("user-tools"),
                    companion,
                    "24.22.0",
                    false,
                );
            } else if mode != "managed"
                && mode != "legacy-cache"
                && mode != "local-without-companions"
            {
                place(
                    &fixture,
                    &case_root.join("local"),
                    companion,
                    "24.22.0",
                    false,
                );
            }
        }
        let mut paths = if mode == "local" {
            vec![case_root.join("local"), case_root.join("broken")]
        } else {
            vec![case_root.join("broken"), case_root.join("local")]
        };
        if mode == "injected-managed-before-local" {
            paths.splice(
                0..0,
                kinds()
                    .into_iter()
                    .map(|(_, _, id, _)| case_root.join("managed").join(id)),
            );
        }
        if mode == "user-companions" {
            paths.push(case_root.join("user-tools"));
        }
        let path = std::env::join_paths(paths).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "global_runtime_fallback_drives_real_child_commands",
                "--nocapture",
            ])
            .env(CHILD_ROOT, &case_root)
            .env("DEEPAGENT_RUNTIME_ENV_FIXTURE_MODE", mode)
            .env("PATH", path)
            .env("PATHEXT", ".EXE")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
