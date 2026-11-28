use std::{fs, path::Path};
#[path = "build/shortcuts.rs"]
mod shortcuts;
#[path = "build/theme_assets.rs"]
mod theme_assets;

fn main() {
    let desktop = Path::new("../desktop");
    let path = desktop.join("package.json");
    println!("cargo:rerun-if-changed={}", path.display());
    let package: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).expect("read existing desktop package"))
            .expect("parse existing desktop package");
    let version = package["version"]
        .as_str()
        .expect("desktop product version");
    assert!(
        !version.contains(['\r', '\n']),
        "version must be a single line"
    );
    println!("cargo:rustc-env=DEEPAGENT_PRODUCT_VERSION={version}");
    let locales = desktop.join("src/locales");
    println!("cargo:rerun-if-changed={}", locales.display());
    let mut catalog = serde_json::Map::new();
    for entry in fs::read_dir(locales).expect("read existing locale directory") {
        let path = entry.expect("read locale entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read existing locale"))
                .expect("parse existing locale");
        // i18next in the existing frontend falls back to zh, including when
        // an entire about section is absent in a supported language.
        let about = json
            .pointer("/settings/about")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        catalog.insert(path.file_stem().unwrap().to_str().unwrap().into(), about);
    }
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    fs::write(
        output.join("about-locales.json"),
        serde_json::to_vec(&catalog).unwrap(),
    )
    .expect("write compiled about catalog");
    theme_assets::build(desktop, &output);
    shortcuts::build(desktop, &output);
}
