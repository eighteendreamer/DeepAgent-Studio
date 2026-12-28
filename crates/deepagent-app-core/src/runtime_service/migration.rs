//! Explicit, non-destructive migration shared by both desktop shells.
use std::{io, path::Path};

/// Only the automatic import of installer resources is one-shot. An explicit
/// migration or update must always be able to repair missing files.
pub fn import_bundled_runtimes(
    source: &Path,
    destination: &Path,
    package_version: &str,
) -> io::Result<bool> {
    if !source.try_exists()? || crate::migrate::same_path(source, destination) {
        return Ok(false);
    }
    check_directory(source)?;
    if destination.try_exists()? {
        check_directory(destination)?;
    }
    let marker = destination.join(".bundled-import-v1");
    let identity = serde_json::to_vec(&(
        package_version,
        source.canonicalize()?,
        source.metadata()?.modified()?,
    ))?;
    if std::fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && !linked(&m))
        && std::fs::read(&marker).is_ok_and(|bytes| bytes == identity)
    {
        return Ok(false);
    }
    copy_legacy_runtime_dir(source, destination)?;
    crate::atomic_file::write_file_atomically(&marker, &identity).map_err(io::Error::other)?;
    Ok(true)
}

/// Copy only missing regular files. Leave existing files and the source intact.
/// Refuse links/reparse points instead of following them outside either root.
pub fn copy_legacy_runtime_dir(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.try_exists()? || crate::migrate::same_path(source, destination) {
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
            if to.try_exists()? {
                if !to.is_file() {
                    return Err(io::Error::other(
                        "runtime destination is not a regular file",
                    ));
                }
                continue;
            }
            // A failed copy must never be mistaken for an existing, complete
            // runtime on the next attempt. Preserve concurrent user installs.
            let mut input = std::fs::File::open(from)?;
            let mut output = tempfile::NamedTempFile::new_in(destination)?;
            std::io::copy(&mut input, &mut output)?;
            output.as_file().set_permissions(meta.permissions())?;
            if let Err(error) = output.persist_noclobber(&to) {
                if error.error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error.error);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_runtime_import_retries_then_skips_until_upgrade() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("bundle");
        let dest = tmp.path().join("active");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("nested"), "conflict").unwrap();
        assert!(import_bundled_runtimes(&source, &dest, "1").is_err());
        assert!(!dest.join(".bundled-import-v1").exists());
        std::fs::remove_file(dest.join("nested")).unwrap();
        assert!(import_bundled_runtimes(&source, &dest, "1").unwrap());
        std::fs::write(source.join("nested/new"), "added").unwrap();
        assert!(!import_bundled_runtimes(&source, &dest, "1").unwrap());
        assert!(!dest.join("nested/new").exists());
        assert!(import_bundled_runtimes(&source, &dest, "2").unwrap());
        assert!(dest.join("nested/new").is_file());
    }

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
