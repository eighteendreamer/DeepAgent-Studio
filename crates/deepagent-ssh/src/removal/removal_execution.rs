//! Confirmed metadata is an execution precondition, never an approval grant.
use crate::removal::removal_preview::comparison_metadata;
use crate::transfer::directory_walk::RemoteFileSession;
use crate::transfer::file_transfer::error_detail;
use crate::{
    DirectoryWalkLimits, FileTransferError, RemoteFileKind, RemoteFileMetadata,
    RemoteRemovalPreview, SshService,
};
use russh_sftp::{client::error::Error as SftpError, protocol::Status};
use serde::{Deserialize, Serialize};
use std::{future::Future, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoteRemovalRequest {
    pub version: u8,
    pub connection_id: String,
    pub connection_generation: String,
    pub path: String,
    pub fingerprint: String,
}

impl From<&RemoteRemovalPreview> for RemoteRemovalRequest {
    fn from(preview: &RemoteRemovalPreview) -> Self {
        Self {
            version: preview.version,
            connection_id: preview.connection_id.clone(),
            connection_generation: preview.connection_generation.clone(),
            path: preview.path.clone(),
            fingerprint: preview.fingerprint.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRemovalProgress {
    /// Zero means a complete execution preview was not established.
    pub total_entries: u32,
    pub deleted_entries: u32,
    pub current_path: Option<String>,
}

pub type RemovalProgressCallback = Arc<dyn Fn(RemoteRemovalProgress) + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRemovalReceipt {
    pub version: u8,
    pub connection_id: String,
    pub connection_generation: String,
    pub path: String,
    /// Zero means a complete execution preview was not established.
    pub total_entries: u32,
    /// Only successful REMOVE/RMDIR acknowledgements count as deleted.
    pub deleted_entries: u32,
    pub deleted_paths: Vec<String>,
    pub deleted_paths_truncated: bool,
    /// One request, or the whole selected scope after host recovery, may have changed.
    pub uncertain_path: Option<String>,
}

#[derive(Debug, Clone, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[error("{error}")]
pub struct RemoteRemovalFailure {
    pub error: FileTransferError,
    pub receipt: RemoteRemovalReceipt,
}

impl RemoteRemovalFailure {
    /// Report a rejected execution without inventing any remote acknowledgement.
    pub fn not_started(request: &RemoteRemovalRequest, error: FileTransferError) -> Self {
        Self {
            error,
            receipt: RemoteRemovalReceipt::new(request),
        }
    }
}

impl SshService {
    #[allow(clippy::result_large_err)]
    pub async fn execute_removal(
        &self,
        request: RemoteRemovalRequest,
        limits: DirectoryWalkLimits,
        cancel: CancellationToken,
        progress: RemovalProgressCallback,
    ) -> Result<RemoteRemovalReceipt, Box<RemoteRemovalFailure>> {
        let mut receipt = RemoteRemovalReceipt::new(&request);
        let outcome = async {
            if cancel.is_cancelled() {
                return Err(failure("cancelled", "removal cancelled before execution"));
            }
            let (generation, path) = request.validate(limits)?;
            receipt.path = path.to_owned();
            let reader = RemoteFileSession::open_generation(
                self,
                &request.connection_id,
                Some(generation),
                &cancel,
            )
            .await?;
            let result = async {
                let preview = RemoteRemovalPreview::read(
                    &reader,
                    &request.connection_id,
                    path,
                    limits,
                    &cancel,
                )
                .await?;
                if preview.fingerprint != request.fingerprint {
                    return Err(failure("conflict", "removal facts changed; preview again"));
                }
                receipt.total_entries = preview.total_entries;
                if preview.total_other != 0 {
                    return Err(failure(
                        "invalid",
                        "removal requires known file, link or directory types",
                    ));
                }
                let mut entries: Vec<_> = preview
                    .entries
                    .into_iter()
                    .map(|entry| entry.metadata)
                    .chain(std::iter::once(preview.root))
                    .collect();
                // Descendants precede parents; a fixed plan never consumes new entries.
                entries.sort_by(|a, b| {
                    b.path
                        .matches('/')
                        .count()
                        .cmp(&a.path.matches('/').count())
                        .then_with(|| a.path.cmp(&b.path))
                });
                receipt.report(&progress, None);
                for expected in entries {
                    if cancel.is_cancelled() {
                        return Err(failure("cancelled", "removal cancelled between entries"));
                    }
                    let path = &expected.path;
                    receipt.report(&progress, Some(path));
                    verify_entry(&reader, &expected, &cancel)
                        .await
                        .map_err(|mut error| {
                            error.message = format!("{path}: {}", error.message);
                            error
                        })?;
                    let result = if expected.kind == RemoteFileKind::Directory {
                        mutation(&cancel, reader.protocol().rmdir(path)).await
                    } else {
                        mutation(&cancel, reader.protocol().remove(path)).await
                    };
                    if let Err(boxed) = result {
                        let (mut error, uncertain) = *boxed;
                        if uncertain {
                            receipt.uncertain_path = Some(path.clone());
                        }
                        error.message = format!("{path}: {}", error.message);
                        return Err(error);
                    }
                    // Record the acknowledgement before observing later cancellation.
                    receipt.acknowledged(path);
                    receipt.report(&progress, Some(path));
                }
                Ok(())
            }
            .await;
            // Cleanup failures retain even a fully acknowledged receipt.
            reader.finish(result)
        }
        .await;
        match outcome {
            Ok(()) => Ok(receipt),
            Err(error) => Err(Box::new(RemoteRemovalFailure { error, receipt })),
        }
    }
}

impl RemoteRemovalRequest {
    /// Validate the same confirmation boundary before queue admission and execution.
    pub fn validate(&self, limits: DirectoryWalkLimits) -> Result<(u64, &str), FileTransferError> {
        limits.validate()?;
        if self.version != 1
            || self.connection_id.is_empty()
            || self.connection_id.len() > 256
            || self.connection_id.contains('\0')
            || self.fingerprint.len() != 64
            || !self
                .fingerprint
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(failure("invalid", "invalid removal confirmation"));
        }
        let generation = self
            .connection_generation
            .parse::<u64>()
            .ok()
            .filter(|generation| *generation != 0)
            .filter(|generation| generation.to_string() == self.connection_generation)
            .ok_or_else(|| failure("invalid", "invalid removal connection generation"))?;
        let path = crate::transfer::files::removal_path(&self.path)
            .map_err(|error| failure("invalid", &error.to_string()))?;
        Ok((generation, path))
    }
}

impl RemoteRemovalReceipt {
    /// No terminal acknowledgement survived: any entry in this scope may have changed.
    pub fn interrupted(request: &RemoteRemovalRequest) -> Self {
        let mut receipt = Self::new(request);
        receipt.uncertain_path = Some(receipt.path.clone());
        receipt
    }

    fn new(request: &RemoteRemovalRequest) -> Self {
        fn bounded(value: &str, limit: usize) -> String {
            if value.len() <= limit {
                value.into()
            } else {
                String::new()
            }
        }
        Self {
            version: 1,
            connection_id: bounded(&request.connection_id, 256),
            connection_generation: bounded(&request.connection_generation, 20),
            path: bounded(&request.path, 16 * 1024),
            total_entries: 0,
            deleted_entries: 0,
            deleted_paths: Vec::new(),
            deleted_paths_truncated: false,
            uncertain_path: None,
        }
    }

    fn acknowledged(&mut self, path: &str) {
        self.deleted_entries += 1;
        let bytes: usize = self.deleted_paths.iter().map(String::len).sum();
        // A bounded diagnostic prefix; counters always cover all acknowledged entries.
        if !self.deleted_paths_truncated
            && self.deleted_paths.len() < 256
            && bytes + path.len() <= 32 * 1024
        {
            self.deleted_paths.push(path.into());
        } else {
            self.deleted_paths_truncated = true;
        }
    }

    fn report(&self, progress: &RemovalProgressCallback, current_path: Option<&str>) {
        progress(RemoteRemovalProgress {
            total_entries: self.total_entries,
            deleted_entries: self.deleted_entries,
            current_path: current_path.map(str::to_owned),
        });
    }
}

async fn verify_entry(
    reader: &RemoteFileSession<'_>,
    expected: &RemoteFileMetadata,
    cancel: &CancellationToken,
) -> Result<(), FileTransferError> {
    let parent = expected
        .path
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .filter(|parent| !parent.is_empty())
        .unwrap_or("/");
    reader.require_chain(parent, cancel).await?;
    let mut current = comparison_metadata(reader.metadata(&expected.path, cancel).await?);
    let mut expected = comparison_metadata(expected.clone());
    if expected.kind == RemoteFileKind::Directory {
        reader.require_directory(&expected.path, cancel).await?;
        // Our own child removals legitimately change directory size and mtime.
        current.size_bytes = None;
        current.modified_ms = None;
        expected.size_bytes = None;
        expected.modified_ms = None;
    }
    if current != expected {
        return Err(failure("conflict", "removal entry metadata changed"));
    }
    Ok(())
}

/// A missing acknowledgement never proves the request had no effect remotely.
async fn mutation(
    cancel: &CancellationToken,
    work: impl Future<Output = Result<Status, SftpError>>,
) -> Result<(), Box<(FileTransferError, bool)>> {
    if cancel.is_cancelled() {
        return Err(Box::new((
            failure("cancelled", "removal cancelled before request"),
            false,
        )));
    }
    let response = tokio::select! {
        biased;
        result = tokio::time::timeout(Duration::from_secs(30), work) => {
            match result {
                Ok(response) => response,
                Err(_) => return Err(Box::new((failure("timeout", "removal acknowledgement timed out"), true))),
            }
        }
        _ = cancel.cancelled() => return Err(Box::new((failure("cancelled", "removal stopped while awaiting acknowledgement"), true))),
    };
    match response {
        Ok(_) => Ok(()),
        Err(SftpError::Status(status)) => Err(Box::new((
            failure(
                "io",
                &format!(
                    "removal rejected: {}",
                    error_detail(format_args!("{status:?}"))
                ),
            ),
            false,
        ))),
        Err(error) => Err(Box::new((
            failure(
                "io",
                &format!(
                    "removal acknowledgement unavailable: {}",
                    error_detail(error)
                ),
            ),
            true,
        ))),
    }
}

fn failure(code: &str, message: &str) -> FileTransferError {
    FileTransferError::new(code, message)
}
