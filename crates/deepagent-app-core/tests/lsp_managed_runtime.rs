use async_trait::async_trait;
use deepagent_app_core::runtime_service::{
    default_registry, ArchiveKind, Downloader, Platform, ProgressFn, RuntimeArtifact, RuntimeEntry,
    RuntimeService, UnavailableDownloader,
};
use deepagent_core::{CoreError, Result};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path, sync::Arc};
use tokio_util::sync::CancellationToken;

#[test]
fn four_languages_are_pinned_in_the_shared_resource_catalog() {
    let entries = default_registry();
    for id in [
        "lsp-rust",
        "lsp-typescript",
        "lsp-python",
        "lsp-java",
        "jdk-25",
    ] {
        let entry = entries
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("missing managed language resource {id}"));
        assert!(entry.size_bytes > 0);
        let artifact = entry.artifacts.get(&Platform::WindowsX64).unwrap();
        assert!(
            artifact.sha256.is_some()
                || (!artifact.files.is_empty()
                    && artifact.files.iter().all(|f| f.sha256.is_some()))
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let service = RuntimeService::new(&[dir.path().to_owned()], Arc::new(UnavailableDownloader));
    assert!(
        !service.status("lsp-typescript").unwrap().installed,
        "catalog construction must not install or launch anything"
    );
}

#[test]
fn local_language_detection_skips_unusable_shims_and_finds_the_next_installation() {
    let root = tempfile::tempdir().unwrap();
    let broken = root.path().join("broken");
    let usable = root.path().join("usable");
    for path in [&broken, &usable] {
        std::fs::create_dir(path).unwrap();
    }
    let binary = if cfg!(windows) {
        "rust-analyzer.exe"
    } else {
        "rust-analyzer"
    };
    std::fs::write(broken.join(binary), b"unusable rustup shim").unwrap();
    let source = root.path().join("probe.rs");
    std::fs::write(&source, "fn main() { println!(\"rust-analyzer 1.0.0\"); }").unwrap();
    let status =
        std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg(&source)
            .arg("-o")
            .arg(usable.join(binary))
            .status()
            .unwrap();
    assert!(status.success());
    let mut entry = default_registry()
        .into_iter()
        .find(|e| e.id == "lsp-rust")
        .unwrap();
    entry.probe = binary.into();
    entry.system_probe_paths = vec![
        broken.to_string_lossy().into_owned(),
        usable.to_string_lossy().into_owned(),
    ];
    let service = RuntimeService::with_registry(
        &[root.path().join("managed")],
        Arc::new(UnavailableDownloader),
        vec![entry],
    );
    assert_eq!(
        service.system_resource_dir("lsp-rust"),
        Some(usable.clone())
    );
    assert_eq!(service.installed_path("lsp-rust"), Some(usable));
}

struct Bytes(Vec<u8>);
#[async_trait]
impl Downloader for Bytes {
    async fn download(
        &self,
        _: &str,
        dest: &Path,
        cancel: &CancellationToken,
        progress: &ProgressFn,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        std::fs::write(dest, &self.0).map_err(|e| CoreError::other(e.to_string()))?;
        progress(self.0.len() as u64, Some(self.0.len() as u64));
        Ok(())
    }
}

#[tokio::test]
async fn native_language_server_install_omits_debug_symbols() {
    use std::io::Write;
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        for (name, data) in [
            ("rust-analyzer.exe", b"fixture-executable".as_slice()),
            ("rust_analyzer.pdb", b"large-debug-symbols".as_slice()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    let data = buffer.into_inner();
    let dir = tempfile::tempdir().unwrap();
    let artifact = RuntimeArtifact {
        url: "https://fixture.invalid/server.zip".into(),
        mirror_urls: vec![],
        sha256: Some(format!("{:x}", Sha256::digest(&data))),
        dest_subdir: "lsp/rust".into(),
        file_name: "rust-analyzer.exe".into(),
        archive: ArchiveKind::ZipSingleFile,
        probe: None,
        files: vec![],
        allow_unpinned_files: false,
    };
    let entry = RuntimeEntry {
        id: "fixture-lsp".into(),
        name: "fixture".into(),
        version: "1".into(),
        capability: "fixture".into(),
        size_bytes: data.len() as u64,
        artifacts: HashMap::from([(Platform::current(), artifact)]),
        probe: "rust-analyzer.exe".into(),
        system_probe_paths: vec![],
    };
    let service =
        RuntimeService::with_registry(&[dir.path().to_owned()], Arc::new(Bytes(data)), vec![entry]);
    service
        .install("fixture-lsp", Arc::new(|_, _| {}))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("lsp/rust/rust-analyzer.exe")).unwrap(),
        b"fixture-executable"
    );
    assert!(!dir.path().join("lsp/rust/rust_analyzer.pdb").exists());
}

fn bundled_fixture() -> (RuntimeEntry, Vec<u8>) {
    use deepagent_app_core::runtime_service::RuntimeFileArtifact;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    {
        let mut archive = tar::Builder::new(&mut encoder);
        let bytes = b"fixture";
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, "package/entry.js", bytes.as_slice())
            .unwrap();
        archive.finish().unwrap();
    }
    let data = encoder.finish().unwrap();
    let artifact = RuntimeArtifact {
        url: "https://fixture.invalid/bundle".into(),
        mirror_urls: vec![],
        sha256: None,
        dest_subdir: "lsp/ts".into(),
        file_name: "bundle".into(),
        archive: ArchiveKind::TarGzBundle,
        probe: None,
        files: ["server", "compiler"]
            .into_iter()
            .map(|path| RuntimeFileArtifact {
                path: path.into(),
                url: "https://fixture.invalid/package.tgz".into(),
                mirror_urls: vec![],
                sha256: Some(format!("{:x}", Sha256::digest(&data))),
                sha512: None,
                size_bytes: Some(data.len() as u64),
            })
            .collect(),
        allow_unpinned_files: false,
    };
    let entry = RuntimeEntry {
        id: "fixture-node-lsp".into(),
        name: "fixture".into(),
        version: "1".into(),
        capability: "fixture".into(),
        size_bytes: 2 * data.len() as u64,
        artifacts: HashMap::from([(Platform::current(), artifact)]),
        probe: "server/package/entry.js".into(),
        system_probe_paths: vec![],
    };
    (entry, data)
}

#[tokio::test]
async fn bundled_node_language_server_extracts_both_pinned_packages_before_publication() {
    let (entry, data) = bundled_fixture();
    let dir = tempfile::tempdir().unwrap();
    let service =
        RuntimeService::with_registry(&[dir.path().to_owned()], Arc::new(Bytes(data)), vec![entry]);
    service
        .install("fixture-node-lsp", Arc::new(|_, _| {}))
        .await
        .unwrap();
    for part in ["server", "compiler"] {
        assert_eq!(
            std::fs::read(
                dir.path()
                    .join("lsp/ts")
                    .join(part)
                    .join("package/entry.js")
            )
            .unwrap(),
            b"fixture"
        );
    }
}

#[tokio::test]
async fn incomplete_or_corrupt_language_bundle_does_not_replace_an_existing_install() {
    for corrupt in [false, true] {
        let (mut entry, data) = bundled_fixture();
        if corrupt {
            entry.artifacts.get_mut(&Platform::current()).unwrap().files[1].sha256 =
                Some("0".repeat(64));
        } else {
            entry.probe = "server/package/missing.js".into();
        }
        let dir = tempfile::tempdir().unwrap();
        let previous = dir.path().join("lsp/ts");
        std::fs::create_dir_all(&previous).unwrap();
        std::fs::write(previous.join("old-install"), b"preserve").unwrap();
        let service = RuntimeService::with_registry(
            &[dir.path().to_owned()],
            Arc::new(Bytes(data)),
            vec![entry],
        );
        assert!(
            service
                .install("fixture-node-lsp", Arc::new(|_, _| {}))
                .await
                .is_err(),
            "invalid bundle cannot report success"
        );
        assert_eq!(
            std::fs::read(previous.join("old-install")).unwrap(),
            b"preserve"
        );
        assert!(!std::fs::read_dir(dir.path()).unwrap().any(|p| p
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".download-")));
    }
}
