//! Read-only removal facts. Execution must revalidate facts and obtain approval.
use crate::transfer::directory_walk::{RemoteFileSession, MAX_METADATA_BYTES};
use crate::{
    DirectoryWalkLimits, FileTransferError, RemoteDirectoryEntry, RemoteFileKind,
    RemoteFileMetadata, SshService,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRemovalPreview {
    pub version: u8,
    pub connection_id: String,
    /// Decimal text preserves the exact generation across IPC.
    pub connection_generation: String,
    pub path: String,
    pub root: RemoteFileMetadata,
    /// Descendants only; the root is counted in the totals.
    pub entries: Vec<RemoteDirectoryEntry>,
    pub total_entries: u32,
    pub total_files: u32,
    pub total_directories: u32,
    pub total_symlinks: u32,
    pub total_other: u32,
    /// Sum of known regular-file sizes, without reading file bodies.
    pub known_bytes: String,
    pub files_with_unknown_size: u32,
    /// Metadata comparison only, never an authorization or content hash.
    pub fingerprint: String,
}

impl SshService {
    pub async fn preview_removal(
        &self,
        connection_id: &str,
        path: &str,
        limits: DirectoryWalkLimits,
        cancel: CancellationToken,
    ) -> Result<RemoteRemovalPreview, FileTransferError> {
        if cancel.is_cancelled() {
            return Err(failure("cancelled", "removal preview cancelled"));
        }
        let path = crate::transfer::files::removal_path(path)
            .map_err(|error| failure("invalid", &error.to_string()))?;
        limits.validate()?;
        let reader = RemoteFileSession::open(self, connection_id, &cancel).await?;
        let result =
            RemoteRemovalPreview::read(&reader, connection_id, path, limits, &cancel).await;
        reader.finish(result)
    }
}

impl RemoteRemovalPreview {
    pub(crate) async fn read(
        reader: &RemoteFileSession<'_>,
        connection_id: &str,
        path: &str,
        limits: DirectoryWalkLimits,
        cancel: &CancellationToken,
    ) -> Result<Self, FileTransferError> {
        let parent = path
            .rsplit_once('/')
            .map(|(parent, _)| parent)
            .filter(|parent| !parent.is_empty())
            .unwrap_or("/");
        reader.require_chain(parent, cancel).await?;
        let root = reader.metadata(path, &cancel).await?;
        let entries = if root.kind == RemoteFileKind::Directory {
            reader.require_directory(path, &cancel).await?;
            reader
                .walk(
                    path,
                    DirectoryWalkLimits {
                        max_entries: limits.max_entries - 1,
                        max_depth: limits.max_depth,
                    },
                    &cancel,
                )
                .await?
                .entries
        } else {
            Vec::new()
        };
        // A changed target/parent cannot be presented as one complete preview.
        reader.require_chain(parent, cancel).await?;
        if root.kind == RemoteFileKind::Directory {
            reader.require_directory(path, &cancel).await?;
        }
        if comparison_metadata(reader.metadata(path, &cancel).await?)
            != comparison_metadata(root.clone())
        {
            return Err(failure("conflict", "removal target changed during preview"));
        }
        let preview = RemoteRemovalPreview::new(
            connection_id,
            reader.connection_generation()?,
            root,
            entries,
        )?;
        if cancel.is_cancelled() {
            return Err(failure("cancelled", "removal preview cancelled"));
        }
        Ok(preview)
    }

    fn new(
        connection_id: &str,
        generation: String,
        root: RemoteFileMetadata,
        entries: Vec<RemoteDirectoryEntry>,
    ) -> Result<Self, FileTransferError> {
        let mut preview = Self {
            version: 1,
            connection_id: connection_id.into(),
            connection_generation: generation,
            path: root.path.clone(),
            root,
            entries,
            total_entries: 0,
            total_files: 0,
            total_directories: 0,
            total_symlinks: 0,
            total_other: 0,
            known_bytes: String::new(),
            files_with_unknown_size: 0,
            fingerprint: String::new(),
        };
        let mut bytes = 0_u128;
        let mut metadata_bytes = 0;
        for metadata in std::iter::once(&preview.root)
            .chain(preview.entries.iter().map(|entry| &entry.metadata))
        {
            preview.total_entries += 1;
            metadata_bytes += metadata.path.len() * 2
                + metadata.user.as_ref().map_or(0, String::len)
                + metadata.group.as_ref().map_or(0, String::len)
                + 512;
            if metadata_bytes > MAX_METADATA_BYTES {
                return Err(failure(
                    "limit",
                    "removal metadata exceeds 8 MiB local budget",
                ));
            }
            match metadata.kind {
                RemoteFileKind::File => {
                    preview.total_files += 1;
                    if let Some(size) = &metadata.size_bytes {
                        bytes += u128::from(
                            size.parse::<u64>()
                                .map_err(|_| failure("invalid", "invalid remote file size"))?,
                        );
                    } else {
                        preview.files_with_unknown_size += 1;
                    }
                }
                RemoteFileKind::Directory => preview.total_directories += 1,
                RemoteFileKind::Symlink => preview.total_symlinks += 1,
                RemoteFileKind::Other | RemoteFileKind::Unknown => preview.total_other += 1,
            }
        }
        preview.known_bytes = bytes.to_string();
        // Directory enumeration can update atime itself; it is not a change stamp.
        let facts: Vec<_> = std::iter::once(&preview.root)
            .chain(preview.entries.iter().map(|entry| &entry.metadata))
            .cloned()
            .map(comparison_metadata)
            .collect();
        let encoded = serde_json::to_vec(&(
            preview.version,
            &preview.connection_id,
            &preview.connection_generation,
            &preview.path,
            facts,
        ))
        .map_err(|error| failure("invalid", &format!("encode removal facts: {error}")))?;
        preview.fingerprint = format!("{:x}", Sha256::digest(encoded));
        Ok(preview)
    }
}

pub(crate) fn comparison_metadata(mut metadata: RemoteFileMetadata) -> RemoteFileMetadata {
    metadata.accessed_ms = None;
    metadata
}

fn failure(code: &str, message: &str) -> FileTransferError {
    FileTransferError::new(code, message)
}
