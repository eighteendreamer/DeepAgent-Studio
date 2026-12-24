use std::{fs, path::Path};
pub fn build(desktop: &Path, out: &Path) {
    let path = desktop.join("src/keyboardShortcutDefaults.ts");
    println!("cargo:rerun-if-changed={}", path.display());
    let source = fs::read_to_string(path).unwrap();
    let catalog = source
        .split_once("export const SHORTCUT_DEFINITIONS = [")
        .unwrap()
        .1
        .split_once("] as const;")
        .unwrap()
        .0;
    let mut entries = Vec::new();
    for line in catalog.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let line = line.strip_prefix("{ id: ").expect("literal shortcut entry");
        let (id, keys) = line.split_once(", keys: ").expect("literal shortcut keys");
        // Parse the array as JSON: a key such as "mod+]" can itself contain ']'.
        let mut values = serde_json::Deserializer::from_str(keys).into_iter::<Vec<String>>();
        let bindings = values
            .next()
            .expect("missing shortcut keys")
            .expect("invalid shortcut keys");
        let tail = keys[values.byte_offset()..]
            .trim_end_matches(',')
            .trim_end();
        let extra = tail.strip_suffix('}').expect("shortcut entry end").trim();
        if !extra.is_empty() {
            let tool = extra
                .strip_prefix(", tool:")
                .expect("unknown shortcut field");
            serde_json::from_str::<String>(tool).expect("literal shortcut tool");
        }
        entries.push(serde_json::json!({
            "id": serde_json::from_str::<String>(id).unwrap(),
            "keys": bindings
        }));
    }
    fs::write(
        out.join("shortcuts.json"),
        serde_json::to_vec(&entries).unwrap(),
    )
    .unwrap();
}
