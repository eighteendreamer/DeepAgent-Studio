fn main() {
    #[cfg(all(windows, feature = "gui"))]
    {
        use sha2::{Digest, Sha256};
        use std::{env, fs, io, path::PathBuf};
        println!("cargo:rerun-if-env-changed=DEEPAGENT_INSTALLER_PAYLOAD");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let mut windows = tauri_build::WindowsAttributes::new();
        let code = if let Some(folder) = env::var_os("DEEPAGENT_INSTALLER_PAYLOAD") {
            let folder = fs::canonicalize(folder).expect("resolve installer payload directory");
            let manifest = folder.join("manifest.json");
            let digest = folder.join("machine.sha256");
            println!("cargo:rerun-if-changed={}", digest.display());
            println!("cargo:rerun-if-changed={}", manifest.display());
            let meta: serde_json::Value =
                serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
            let machine_hash = fs::read_to_string(digest).unwrap();
            let personal_hash = meta["setup_sha256"].as_str().unwrap();
            assert_ne!(personal_hash, machine_hash);
            // Keep large payloads out of the LLVM IR. The Windows resource
            // compiler embeds the two verified files directly in the final PE.
            for (name, filename, expected) in [
                ("DAS_PERSONAL", "setup.exe", personal_hash),
                ("DAS_MACHINE", "machine.exe", machine_hash.as_str()),
            ] {
                let exe = folder.join(filename);
                println!("cargo:rerun-if-changed={}", exe.display());
                let mut hash = Sha256::new();
                let size = io::copy(&mut fs::File::open(&exe).unwrap(), &mut hash).unwrap();
                assert!(size > 0 && size < u32::MAX as u64);
                assert_eq!(
                    expected,
                    format!("{:x}", hash.finalize()),
                    "{filename} digest mismatch"
                );
                let path = exe
                    .to_str()
                    .unwrap()
                    .trim_start_matches(r"\\?\")
                    .replace('\\', "/");
                windows = windows.append_rc_content(format!("{name} RCDATA \"{path}\"\n"));
            }
            format!("pub const MANIFEST: &str = include_str!({manifest:?});\npub const MACHINE_HASH: &str = {machine_hash:?};\n")
        } else {
            assert_ne!(env::var("PROFILE").unwrap(), "release", "release installer requires DEEPAGENT_INSTALLER_PAYLOAD; refusing an empty installer");
            "pub const MANIFEST: &str = \"\";\npub const MACHINE_HASH: &str = \"\";\n".into()
        };
        fs::write(out.join("payload.rs"), code).unwrap();
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).unwrap();
    }
}
