//! Pinned language artifacts join RuntimeService's single catalog and installer.
use super::*;

/// Built-in language selection; explicit host LSP configuration takes precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LanguageServer {
    Rust,
    TypeScript,
    Python,
    Java,
}
impl LanguageServer {
    pub const ALL: [Self; 4] = [Self::Rust, Self::TypeScript, Self::Python, Self::Java];
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Python => "python",
            Self::Java => "java",
        }
    }
    pub fn resource_id(self) -> &'static str {
        match self {
            Self::Rust => "lsp-rust",
            Self::TypeScript => "lsp-typescript",
            Self::Python => "lsp-python",
            Self::Java => "lsp-java",
        }
    }
    pub fn for_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::TypeScript),
            "py" | "pyi" => Some(Self::Python),
            "java" => Some(Self::Java),
            _ => None,
        }
    }
    pub fn language_id(self, path: &Path) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::Java => "java",
            Self::TypeScript => match path.extension().and_then(|s| s.to_str()).unwrap_or("") {
                "tsx" => "typescriptreact",
                "jsx" => "javascriptreact",
                "js" | "mjs" | "cjs" => "javascript",
                _ => "typescript",
            },
        }
    }
    pub fn requirement(self) -> Option<RuntimeRequirement> {
        match self {
            Self::Rust => None,
            Self::TypeScript => Some(RuntimeRequirement::prefer_local(
                RuntimeKind::Node,
                ">=22.22.2",
            )),
            Self::Python => Some(RuntimeRequirement::prefer_local(RuntimeKind::Node, ">=14")),
            Self::Java => Some(RuntimeRequirement::prefer_local(RuntimeKind::Java, ">=25")),
        }
    }
}
fn part(path: &str, url: &str, sha: &str, size: u64) -> RuntimeFileArtifact {
    RuntimeFileArtifact {
        path: path.into(),
        url: url.into(),
        mirror_urls: vec![],
        sha256: Some(sha.into()),
        sha512: None,
        size_bytes: Some(size),
    }
}
fn artifact(
    url: &str,
    sha: Option<&str>,
    dest: &str,
    probe: &str,
    archive: ArchiveKind,
) -> RuntimeArtifact {
    RuntimeArtifact {
        url: url.into(),
        mirror_urls: vec![],
        sha256: sha.map(str::to_owned),
        dest_subdir: dest.into(),
        file_name: probe.into(),
        archive,
        probe: Some(probe.into()),
        files: vec![],
        allow_unpinned_files: false,
    }
}
fn platforms(artifact: RuntimeArtifact, portable: bool) -> HashMap<Platform, RuntimeArtifact> {
    let supported = if portable {
        vec![
            Platform::WindowsX64,
            Platform::WindowsArm64,
            Platform::MacOsX64,
            Platform::MacOsArm64,
            Platform::LinuxX64,
            Platform::LinuxArm64,
        ]
    } else {
        vec![Platform::WindowsX64]
    };
    supported
        .into_iter()
        .map(|p| (p, artifact.clone()))
        .collect()
}
fn entry(
    id: &str,
    name: &str,
    version: &str,
    size: u64,
    artifact: RuntimeArtifact,
    portable: bool,
) -> RuntimeEntry {
    let probe = artifact.probe.clone().unwrap_or_default();
    RuntimeEntry {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        capability: "language-server".into(),
        size_bytes: size,
        artifacts: platforms(artifact, portable),
        probe,
        system_probe_paths: vec![],
    }
}

pub(super) fn entries() -> Vec<RuntimeEntry> {
    let rust=artifact("https://github.com/rust-lang/rust-analyzer/releases/download/2026-11-30/rust-analyzer-x86_64-pc-windows-msvc.zip",Some("54c1103bd2e9fa94a9814aebd053f0dd9a80a3b260830e5333ce448cbfc18a61"),"language-servers/rust","rust-analyzer.exe",ArchiveKind::ZipSingleFile);
    let mut ts = artifact(
        "https://registry.npmjs.org/typescript-language-server",
        None,
        "language-servers/typescript",
        "server/package/lib/cli.mjs",
        ArchiveKind::TarGzBundle,
    );
    ts.files=vec![part("server","https://registry.npmjs.org/typescript-language-server/-/typescript-language-server-6.1.0.tgz","7e32f3958f4ce9f6e5d7169dd091602456896d2768a62a32b5abc62ea51767b0",523059),part("compiler","https://registry.npmjs.org/typescript/-/typescript-6.0.3.tgz","33cd0ee1beaa8c9e9d15a9da836c62ddea4c34a42d7c2d349dbc80d94165d22a",4515854)];
    let mut ts_603 = artifact(
        "https://registry.npmjs.org/typescript-language-server/-/typescript-language-server-6.0.3.tgz",
        None,
        "language-servers/typescript-6.0.3",
        "server/package/lib/cli.mjs",
        ArchiveKind::TarGzBundle,
    );
    ts_603.files = vec![
        part("server", "https://registry.npmjs.org/typescript-language-server/-/typescript-language-server-6.0.3.tgz", "96c1b2aa0cd72db1d653438870f3b2b4cd6b2b508ca4903ce7c798dda59bc151", 514069),
        part("compiler", "https://registry.npmjs.org/typescript/-/typescript-6.0.2.tgz", "0ae5c188a2f5db22df72fe5e74dcbc122afb52031a86bac33e78a86db39c65e", 4515770),
    ];
    let python = artifact(
        "https://registry.npmjs.org/pyright/-/pyright-1.1.414.tgz",
        Some("bf5f473f6167c0d14175492c3263d783b4489a6956e1c06c18e15228e3a3fa42"),
        "language-servers/python",
        "package/langserver.index.js",
        ArchiveKind::TarGz,
    );
    let python_1410 = artifact(
        "https://registry.npmjs.org/pyright/-/pyright-1.1.410.tgz",
        Some("4d6b7a25f9617ea8ff7b2e98cd87c146d132a95cbfb29bf58bd638018a76ac48"),
        "language-servers/python-1.1.410",
        "package/langserver.index.js",
        ArchiveKind::TarGz,
    );
    let mut java=artifact("https://download.eclipse.org/jdtls/milestones/1.63.0/jdt-language-server-1.63.0-202610191322.tar.gz",None,"language-servers/java","server/bin/jdtls.py",ArchiveKind::TarGzBundle);
    java.files=vec![part("server","https://download.eclipse.org/jdtls/milestones/1.63.0/jdt-language-server-1.63.0-202610191322.tar.gz","b1f2abe0b3cccb462cf64fb4a5587c7d09df60cf8be7748b152cbd89d018bdc4",51143565)];
    let jdk=artifact("https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip",Some("849d380ab0a64d9098e7d3a2de28beb73841c3b255c8284f019ccd8748c5eb5b"),"sdk/jdk-25","jdk-25.0.5.1+2/bin/java.exe",ArchiveKind::Zip);
    let mut jdk = entry(
        "jdk-25",
        "Temurin JDK 25",
        "25.0.5.1",
        141295462,
        jdk,
        false,
    );
    jdk.capability = "java".into();
    let mut result = vec![
        entry(
            "lsp-rust",
            "Rust · rust-analyzer",
            "2026-11-30",
            18174482,
            rust,
            false,
        ),
        entry(
            "lsp-typescript",
            "TypeScript / JavaScript · Node ≥22.22.2",
            "6.1.0",
            5038913,
            ts,
            true,
        ),
        entry(
            "lsp-typescript@6.0.3",
            "TypeScript / JavaScript · Node ≥22.22.2",
            "6.0.3",
            5157000,
            ts_603,
            true,
        ),
        entry(
            "lsp-python",
            "Python · Pyright · Node ≥14",
            "1.1.414",
            4226827,
            python,
            true,
        ),
        entry(
            "lsp-python@1.1.410",
            "Python · Pyright · Node ≥14",
            "1.1.410",
            4087537,
            python_1410,
            true,
        ),
        entry(
            "lsp-java",
            "Java · JDT LS · Java ≥25",
            "1.63.0",
            51143565,
            java,
            false,
        ),
        jdk,
    ];
    for (id, package, probe) in [
        (
            "lsp-typescript",
            "typescript-language-server",
            "lib/cli.mjs",
        ),
        ("lsp-python", "pyright", "langserver.index.js"),
    ] {
        let entry = result
            .iter_mut()
            .find(|e| e.id == id)
            .expect("fixed language catalog entry");
        entry.probe = probe.into();
        if let Some(appdata) = std::env::var_os("APPDATA") {
            entry.system_probe_paths.push(
                PathBuf::from(appdata)
                    .join("npm/node_modules")
                    .join(package)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if let Some(prefix) = std::env::var_os("NPM_CONFIG_PREFIX") {
            entry.system_probe_paths.push(
                PathBuf::from(prefix)
                    .join("node_modules")
                    .join(package)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if let Some(path) = std::env::var_os("PATH") {
            for bin in std::env::split_paths(&path) {
                entry.system_probe_paths.push(
                    bin.join("node_modules")
                        .join(package)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    let entry = result
        .iter_mut()
        .find(|e| e.id == "lsp-java")
        .expect("fixed language catalog entry");
    entry.probe = "bin/jdtls.py".into();
    if let Some(root) = std::env::var_os("JDTLS_HOME") {
        entry
            .system_probe_paths
            .push(PathBuf::from(root).to_string_lossy().into_owned());
    }
    result
}
