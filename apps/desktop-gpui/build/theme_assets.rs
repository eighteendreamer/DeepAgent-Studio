//! Extract the existing, deliberately literal TS catalog. Fail on unsupported
//! source syntax instead of silently shipping a second set of theme values.
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, fs, path::Path};

pub fn build(desktop: &Path, output: &Path) {
    let path = desktop.join("src/theme/themePresets.ts");
    println!("cargo:rerun-if-changed={}", path.display());
    let source = fs::read_to_string(path).expect("read original palettes");
    let mut palettes = BTreeMap::new();
    for block in source.split("const ").skip(1) {
        let Some((name, tail)) = block.split_once(" = palette({") else {
            continue;
        };
        let body = tail
            .split_once("});")
            .expect("literal palette terminator")
            .0;
        let mut palette = Map::new();
        for pair in body.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (key, value) = pair.split_once(':').expect("literal palette entry");
            assert!(
                key.chars().all(|c| c.is_ascii_alphanumeric()),
                "unsupported palette key"
            );
            palette.insert(
                key.to_string(),
                serde_json::from_str::<Value>(value.trim())
                    .expect("palette value must be JSON literal"),
            );
        }
        palettes.insert(name, Value::Object(palette));
    }
    let mut presets = Vec::new();
    for line in source
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("preset(\""))
    {
        let args = line.strip_prefix("preset(").unwrap();
        let (id, args) = args.split_once(',').unwrap();
        let (name, args) = args.split_once(',').unwrap();
        let mut variants = Map::new();
        let body = args
            .trim()
            .strip_prefix('{')
            .unwrap()
            .split_once('}')
            .unwrap()
            .0;
        for pair in body.split(',') {
            let (variant, name) = pair.trim().split_once(':').unwrap();
            variants.insert(
                variant.trim().into(),
                palettes.get(name.trim()).expect("defined palette").clone(),
            );
        }
        presets.push(json!({"id":serde_json::from_str::<String>(id).unwrap(),"name":serde_json::from_str::<String>(name.trim()).unwrap(),"source":"builtin","variants":variants}));
    }
    assert!(!presets.is_empty(), "original catalog must not be empty");
    fs::write(
        output.join("theme-presets.json"),
        serde_json::to_vec(&presets).unwrap(),
    )
    .unwrap();
    let fonts = desktop.join("src/theme/fonts");
    println!("cargo:rerun-if-changed={}", fonts.display());
    let mut includes = String::from("&[\n");
    let mut names = Map::new();
    for entry in fs::read_dir(&fonts).unwrap() {
        let path = entry.unwrap().path();
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !matches!(extension, "woff2" | "ttf") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let bytes = if extension == "woff2" {
            woff2_patched::decode::convert_woff2_to_ttf(&mut std::io::Cursor::new(bytes))
                .expect("convert bundled WOFF2 font")
        } else {
            bytes
        };
        let face = ttf_parser::Face::parse(&bytes, 0).expect("valid bundled font");
        let family = [16, 1]
            .into_iter()
            .find_map(|id| {
                face.names()
                    .into_iter()
                    .filter(|n| n.name_id == id)
                    .find_map(|n| n.to_string())
            })
            .expect("font family name");
        let filename = path.file_stem().unwrap().to_str().unwrap();
        names.insert(filename.into(), Value::String(family));
        let target = output.join(format!("{filename}.ttf"));
        fs::write(&target, bytes).unwrap();
        includes.push_str(&format!(
            "std::borrow::Cow::Borrowed(include_bytes!({:?})),\n",
            target
        ));
    }
    includes.push(']');
    fs::write(output.join("theme-fonts.rs"), includes).unwrap();
    fs::write(
        output.join("theme-font-names.json"),
        serde_json::to_vec(&names).unwrap(),
    )
    .unwrap();
}
