//! Opaque provider file references. IDs are single path segments, without a
//! provider-specific prefix; expiration is returned by the SDK, never invented.

pub(crate) fn valid_file_id(file_id: &str) -> bool {
    !file_id.is_empty()
        && file_id.len() <= 256
        && file_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_ids_preserve_legacy_references_without_allowing_path_escape() {
        for id in ["file-api-legacy", "file-standard", "opaque_01", "abc"] {
            assert!(valid_file_id(id));
        }
        for id in [
            "",
            "../responses",
            "file/x",
            "id?next=1",
            "id#fragment",
            "id%2fx",
        ] {
            assert!(!valid_file_id(id));
        }
        assert!(!valid_file_id(&"x".repeat(257)));
    }
}
