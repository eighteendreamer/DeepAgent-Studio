use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    tauri_build::build();
    copy_openssl_debug_symbols();
}

fn copy_openssl_debug_symbols() {
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let Some(build_root) = out_dir.ancestors().find(|path| path.ends_with("build")) else {
        return;
    };
    let Some(pdb) = find_openssl_pdb(&build_root.join("openssl-sys")) else {
        return;
    };
    let mut destinations = vec![out_dir.join("ossl_static.pdb")];
    if let Ok(entries) = fs::read_dir(build_root.join("deepagent-desktop")) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("out/ossl_static.pdb");
            if candidate.parent().is_some_and(Path::is_dir) {
                destinations.push(candidate);
            }
        }
    }
    for destination in destinations {
        if !destination.exists()
            || fs::metadata(&destination).ok().map(|m| m.len())
                != fs::metadata(&pdb).ok().map(|m| m.len())
        {
            fs::copy(&pdb, &destination).unwrap_or_else(|error| {
                panic!(
                    "copy OpenSSL debug symbols to {}: {error}",
                    destination.display()
                )
            });
        }
    }
}

fn find_openssl_pdb(root: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        for relative in [
            "out/openssl-build/install/lib/ossl_static.pdb",
            "out/openssl-build/build/src/ossl_static.pdb",
        ] {
            let candidate = entry.path().join(relative);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
