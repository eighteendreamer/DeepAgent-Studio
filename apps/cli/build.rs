use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let Some(build_root) = out_dir.ancestors().find(|path| path.ends_with("build")) else {
        return;
    };
    let openssl_root = build_root.join("openssl-sys");
    let Some(pdb) = find_openssl_pdb(&openssl_root) else {
        return;
    };

    // OpenSSL's MSVC objects record the basename ossl_static.pdb. Cargo links
    // the sidecar from this crate's OUT_DIR, so place the matching symbols
    // there before rustc invokes link.exe. This keeps debug information intact
    // and avoids suppressing LNK4099.
    let mut destinations = vec![out_dir.join("ossl_static.pdb")];
    // Cargo can retain a second build-script fingerprint while switching
    // between an existing sidecar and a fresh package compilation. Populate
    // both OUT_DIRs so link.exe always sees the symbols it was told to use.
    if let Ok(entries) = fs::read_dir(build_root.join("deepagent-cli")) {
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
        let candidate = entry
            .path()
            .join("out/openssl-build/install/lib/ossl_static.pdb");
        if candidate.is_file() {
            return Some(candidate);
        }
        let candidate = entry
            .path()
            .join("out/openssl-build/build/src/ossl_static.pdb");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
