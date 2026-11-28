//! Explicit, non-destructive migration shared by both desktop shells.
use std::{io, path::Path};

/// Copy only missing regular files. Leave existing files and the source intact.
/// Refuse links/reparse points instead of following them outside either root.
pub fn copy_legacy_runtime_dir(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.exists() || crate::migrate::same_path(source, destination) {
        return Ok(());
    }
    check_directory(source)?;
    if destination.exists() {
        check_directory(destination)?;
    }
    std::fs::create_dir_all(destination)?;
    let source = source.canonicalize()?;
    let destination = destination.canonicalize()?;
    if destination.starts_with(&source) || source.starts_with(&destination) {
        return Err(io::Error::other("runtime migration roots must not overlap"));
    }
    copy_missing(&source, &destination)
}

fn linked(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn check_directory(path: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() || linked(&meta) {
        return Err(io::Error::other(
            "runtime migration requires a regular directory",
        ));
    }
    Ok(())
}
fn copy_missing(source: &Path, destination: &Path) -> io::Result<()> {
    check_directory(source)?;
    check_directory(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let meta = std::fs::symlink_metadata(&from)?;
        if linked(&meta) {
            return Err(io::Error::other(
                "runtime migration refuses linked source entries",
            ));
        }
        if let Ok(meta) = std::fs::symlink_metadata(&to) {
            if linked(&meta) {
                return Err(io::Error::other(
                    "runtime migration refuses linked destination entries",
                ));
            }
        }
        if meta.is_dir() {
            std::fs::create_dir_all(&to)?;
            copy_missing(&from, &to)?;
        } else if meta.is_file() {
            let mut input = std::fs::File::open(from)?;
            // create_new also prevents a racing existing file from being overwritten.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&to)
            {
                Ok(mut output) => {
                    std::io::copy(&mut input, &mut output)?;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_missing_files_without_overwriting_or_removing_source() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let dest = root.path().join("dest");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(source.join("keep"), "old").unwrap();
        std::fs::write(dest.join("keep"), "new").unwrap();
        std::fs::write(source.join("nested/resource"), "resource").unwrap();
        copy_legacy_runtime_dir(&source, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(dest.join("keep")).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(dest.join("nested/resource")).unwrap(),
            "resource"
        );
        assert!(source.join("nested/resource").is_file());
        assert!(copy_legacy_runtime_dir(&source, &source.join("child")).is_err());
        copy_legacy_runtime_dir(&source, &source).unwrap();
    }
}
