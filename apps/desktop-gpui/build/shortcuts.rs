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
        entries.push(serde_json::json!({"id":serde_json::from_str::<String>(id).unwrap(),"keys":serde_json::from_str::<Vec<String>>(keys.trim_end_matches(',').trim_end_matches(" }")).unwrap()}));
    }
    fs::write(
        out.join("shortcuts.json"),
        serde_json::to_vec(&entries).unwrap(),
    )
    .unwrap();
}
