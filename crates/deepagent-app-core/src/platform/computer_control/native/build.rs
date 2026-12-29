//! Compile the small Apple framework bridge into AppCore, never at runtime.
use std::{env, path::PathBuf, process::Command};

fn main() {
    const SOURCE: &str = "src/platform/computer_control/native/macos.m";
    println!("cargo:rerun-if-changed={SOURCE}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("unsupported macOS architecture"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let obj = out.join("computer_ax.o");
    let tool = |name: &str| {
        let mut cmd = Command::new("/usr/bin/xcrun");
        cmd.args(["--sdk", "macosx", name]);
        cmd
    };
    assert!(tool("clang")
        .args([
            "-arch",
            arch,
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-c",
            SOURCE,
            "-o"
        ])
        .arg(&obj)
        .status()
        .expect("Apple clang required")
        .success());
    assert!(tool("libtool")
        .args(["-static", "-o"])
        .arg(out.join("libcomputer_ax.a"))
        .arg(obj)
        .status()
        .expect("Apple libtool required")
        .success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=computer_ax");
    for framework in [
        "AppKit",
        "ApplicationServices",
        "CoreGraphics",
        "Foundation",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rustc-link-lib=objc");
}
