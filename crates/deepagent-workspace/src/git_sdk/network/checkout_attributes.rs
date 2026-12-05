use super::{transport::local_error, NetworkError};
use git2::Repository;
use std::path::Path;
pub(crate) fn checkout_attributes(
    repo: &Repository,
    tree: &git2::Tree<'_>,
) -> Result<(), NetworkError> {
    // Resolve target .gitattributes through libgit2's own attribute parser.
    // A detached in-memory index never changes the actual staging area.
    let inspection = Repository::open(repo.path()).map_err(local_error)?;
    let mut index = git2::Index::new().map_err(local_error)?;
    index.read_tree(tree).map_err(local_error)?;
    inspection.set_index(&mut index).map_err(local_error)?;
    for (position, entry) in index.iter().enumerate() {
        if position >= 100_000 {
            return Err("Git pull attribute inspection exceeds 100000 files".into());
        }
        let path = std::str::from_utf8(&entry.path)
            .map_err(|_| "non-UTF-8 checkout path is not supported")?;
        if entry.mode == 0o160000 {
            return Err("native pull does not support submodule checkout".into());
        }
        for name in ["filter", "working-tree-encoding"] {
            let value = inspection
                .get_attr(Path::new(path), name, git2::AttrCheckFlags::INDEX_ONLY)
                .map_err(local_error)?;
            if matches!(
                git2::AttrValue::from_string(value),
                git2::AttrValue::String(_) | git2::AttrValue::True
            ) {
                return Err("native pull cannot apply external filters/LFS or working-tree encoding; files were preserved".into());
            }
            let value = repo
                .get_attr(Path::new(path), name, git2::AttrCheckFlags::FILE_THEN_INDEX)
                .map_err(local_error)?;
            if matches!(
                git2::AttrValue::from_string(value),
                git2::AttrValue::String(_) | git2::AttrValue::True
            ) {
                return Err("native pull cannot apply external filters/LFS or working-tree encoding; files were preserved".into());
            }
        }
    }
    Ok(())
}
