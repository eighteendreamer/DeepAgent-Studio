use async_trait::async_trait;
use deepagent_app_core::runtime_service::*;
use deepagent_core::Result;
use sha2::{Digest, Sha512};
use std::{collections::HashMap, path::Path, sync::Arc};
use tokio_util::sync::CancellationToken;

struct Bytes(Vec<u8>);
#[async_trait]
impl Downloader for Bytes {
    async fn download(
        &self,
        _: &str,
        dest: &Path,
        _: &CancellationToken,
        _: &ProgressFn,
    ) -> Result<()> {
        std::fs::write(dest, &self.0)
            .map_err(|e| deepagent_core::CoreError::other(e.to_string()))?;
        Ok(())
    }
}

#[tokio::test]
async fn npm_sha512_is_checked_before_publishing_and_failure_preserves_previous_files() {
    let root = tempfile::tempdir().unwrap();
    let mut archive = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    {
        let mut tar = tar::Builder::new(&mut archive);
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "package/cli.js", &b"new"[..])
            .unwrap();
        tar.finish().unwrap();
    }
    let bytes = archive.finish().unwrap();
    let hash = format!("{:x}", Sha512::digest(&bytes));
    let entry = |hash| RuntimeEntry {
        id: "fixture-cli".into(),
        name: "fixture".into(),
        version: "1.0.0".into(),
        capability: "agent-cli".into(),
        size_bytes: bytes.len() as u64,
        probe: "payload/package/cli.js".into(),
        system_probe_paths: vec![],
        artifacts: HashMap::from([(
            Platform::current(),
            RuntimeArtifact {
                url: String::new(),
                mirror_urls: vec![],
                sha256: None,
                dest_subdir: "cli".into(),
                file_name: String::new(),
                archive: ArchiveKind::TarGzBundle,
                probe: Some("payload/package/cli.js".into()),
                allow_unpinned_files: false,
                files: vec![RuntimeFileArtifact {
                    path: "payload".into(),
                    url: "https://registry.npmjs.org/fixture/1.0.0.tgz".into(),
                    mirror_urls: vec![],
                    sha256: None,
                    sha512: Some(hash),
                    size_bytes: Some(bytes.len() as u64),
                }],
            },
        )]),
    };
    let roots = vec![root.path().to_path_buf()];
    let service =
        RuntimeService::with_registry(&roots, Arc::new(Bytes(bytes.clone())), vec![entry(hash)]);
    service
        .install("fixture-cli", Arc::new(|_, _| {}))
        .await
        .unwrap();
    let published = root.path().join("cli/payload/package/cli.js");
    // The runtime's probe must agree with the selected bundle directory.
    assert_eq!(std::fs::read(&published).unwrap(), b"new");
    std::fs::write(&published, b"old").unwrap();
    let service = RuntimeService::with_registry(
        &roots,
        Arc::new(Bytes(bytes.clone())),
        vec![entry("0".repeat(128))],
    );
    assert!(service
        .install("fixture-cli", Arc::new(|_, _| {}))
        .await
        .is_err());
    assert_eq!(std::fs::read(published).unwrap(), b"old");
}
