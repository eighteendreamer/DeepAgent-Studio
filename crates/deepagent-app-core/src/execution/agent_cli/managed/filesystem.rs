use super::*;
pub(super) fn io(error: std::io::Error) -> CoreError {
    CoreError::other(format!("CLI filesystem: {error}"))
}

/// Refuse symlinks/junctions in every existing ancestor, including the root.
pub(super) fn checked(path: &Path, root: &Path) -> Result<()> {
    if !path.is_absolute()
        || path == root
        || !path.starts_with(root)
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(CoreError::invalid(
            "CLI asset escapes its approved directory",
        ));
    }
    for ancestor in path.ancestors() {
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err(CoreError::invalid("CLI asset crosses a reparse point"));
                    }
                }
                if meta.file_type().is_symlink() {
                    return Err(CoreError::invalid("CLI asset crosses a symlink"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e)),
        }
    }
    Ok(())
}
#[derive(Clone, PartialEq)]
pub(super) struct Fingerprint {
    exists: bool,
    len: u64,
    modified: Option<SystemTime>,
}
pub(super) fn fingerprint(path: &Path) -> Result<Fingerprint> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(Fingerprint {
            exists: true,
            len: m.len(),
            modified: m.modified().ok(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Fingerprint {
            exists: false,
            len: 0,
            modified: None,
        }),
        Err(e) => Err(io(e)),
    }
}
pub(super) struct Target {
    pub(super) path: PathBuf,
    pub(super) root: PathBuf,
    pub(super) before: Fingerprint,
    pub(super) shared: bool,
    pub(super) selected: bool,
    pub(super) kind: &'static str,
}
impl Target {
    pub(super) fn new(
        path: PathBuf,
        root: PathBuf,
        shared: bool,
        selected: bool,
        kind: &'static str,
    ) -> Result<Self> {
        checked(&path, &root)?;
        let before = fingerprint(&path)?;
        Ok(Self {
            path,
            root,
            before,
            shared,
            selected,
            kind,
        })
    }
    pub(super) fn item(&self) -> AgentCliManagementItem {
        AgentCliManagementItem {
            path: self.path.to_string_lossy().into_owned(),
            kind: self.kind.into(),
            shared: self.shared,
            selected: self.selected,
        }
    }
}
