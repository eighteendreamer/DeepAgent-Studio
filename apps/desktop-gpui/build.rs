use std::{fs, path::Path};

fn main() {
    let desktop = Path::new("../desktop");
    for (file, values) in [
        (
            "package.json",
            vec![("DEEPAGENT_PRODUCT_VERSION", "/version")],
        ),
        (
            "src/locales/zh.json",
            vec![
                ("DEEPAGENT_ABOUT_TITLE", "/settings/about/project/title"),
                (
                    "DEEPAGENT_ABOUT_DESCRIPTION",
                    "/settings/about/project/description",
                ),
            ],
        ),
    ] {
        let path = desktop.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        let source = fs::read_to_string(&path).expect("read existing desktop product metadata");
        let json: serde_json::Value =
            serde_json::from_str(&source).expect("parse existing desktop product metadata");
        for (name, pointer) in values {
            let value = json
                .pointer(pointer)
                .and_then(serde_json::Value::as_str)
                .expect("existing desktop metadata field must be a string");
            assert!(
                !value.contains(['\r', '\n']),
                "metadata must be a single line"
            );
            println!("cargo:rustc-env={name}={value}");
        }
    }
}
