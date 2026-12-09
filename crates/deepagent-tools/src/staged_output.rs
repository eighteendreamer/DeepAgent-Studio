//! Owned, unpublished tool bytes. JSON-supplied paths cannot create this provenance.
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Mutex;

/// Owned temporary result bytes. Its path and contents are never serialized.
pub struct StagedToolOutput(Mutex<tempfile::NamedTempFile>);

impl StagedToolOutput {
    /// Adopt and sync a host-created result file before handing it to runtime.
    pub fn new(file: tempfile::NamedTempFile) -> std::io::Result<Self> {
        file.as_file().sync_all()?;
        Ok(Self(Mutex::new(file)))
    }

    /// Copy using bounded I/O buffers; retain ownership on error.
    pub fn copy_to(&self, writer: &mut dyn Write) -> std::io::Result<u64> {
        let mut file = self
            .0
            .lock()
            .map_err(|_| std::io::Error::other("staged output lock poisoned"))?;
        file.as_file_mut().seek(SeekFrom::Start(0))?;
        std::io::copy(&mut file.as_file_mut().take(u64::MAX), writer)
    }
}

impl std::fmt::Debug for StagedToolOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StagedToolOutput(<unpublished>)")
    }
}

impl PartialEq for StagedToolOutput {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpublished_output_is_released_with_the_last_owner() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"private staged bytes").unwrap();
        let path = file.path().to_owned();
        let output = std::sync::Arc::new(StagedToolOutput::new(file).unwrap());
        let owner = output.clone();
        drop(output);
        let mut bytes = Vec::new();
        owner.copy_to(&mut bytes).unwrap();
        assert_eq!(bytes, b"private staged bytes");
        assert!(!format!("{owner:?}").contains("private staged bytes"));
        drop(owner);
        assert!(!path.exists());
    }
}
