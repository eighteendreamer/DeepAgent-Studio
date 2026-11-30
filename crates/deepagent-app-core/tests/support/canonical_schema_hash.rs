/// Capability snapshots content-address canonical JSON, not insertion order.
/// Keep this oracle independent of the private production recorder while
/// retaining array order (including the real tool order).
pub fn canonical_schema_hash(value: &serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    let mut value = value.clone();
    value.sort_all_objects();
    format!("{:x}", Sha256::digest(serde_json::to_vec(&value).unwrap()))
}
