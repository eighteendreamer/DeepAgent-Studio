fn main() {
    #[cfg(all(unix, feature = "gui"))]
    {
        use sha2::{Digest, Sha256};
        use std::{env, fs, io};
        println!("cargo:rerun-if-env-changed=DEEPAGENT_INSTALLER_PAYLOAD");
        println!("cargo:rerun-if-env-changed=DEEPAGENT_INSTALLER_BYTES");
        let config: serde_json::Value =
            serde_json::from_slice(&fs::read("tauri.conf.json").unwrap()).unwrap();
        println!(
            "cargo:rustc-env=DAS_VERSION={}",
            config["version"].as_str().unwrap()
        );
        let mut hash = String::new();
        let mut required = 0;
        if let Some(file) = env::var_os("DEEPAGENT_INSTALLER_PAYLOAD") {
            let path = fs::canonicalize(file).expect("resolve desktop payload");
            println!("cargo:rerun-if-changed={}", path.display());
            let mut digest = Sha256::new();
            let bytes = io::copy(&mut fs::File::open(path).unwrap(), &mut digest).unwrap();
            assert!(bytes > 0);
            hash = format!("{:x}", digest.finalize());
            required = bytes;
            if env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
                let size: u64 = env::var("DEEPAGENT_INSTALLER_BYTES")
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!(size > 0);
                required = bytes.checked_add(size).unwrap();
            }
        } else {
            assert_ne!(
                env::var("PROFILE").unwrap(),
                "release",
                "missing desktop payload"
            );
        }
        println!("cargo:rustc-env=DAS_PAYLOAD_HASH={hash}");
        println!("cargo:rustc-env=DAS_REQUIRED_BYTES={required}");
        tauri_build::build();
    }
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
