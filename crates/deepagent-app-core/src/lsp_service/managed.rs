//! Automatic launch presets use only host-installed or pinned managed code.
//! Package/network installation remains in RuntimeService and its settings UI.
use super::*;
use crate::runtime_service::language_servers::LanguageServer;

pub(super) struct Resolved {
    pub config: LspServerConfig,
    pub scratch: Option<tempfile::TempDir>,
}

pub(super) fn resolve(
    kind: LanguageServer,
    path: &Path,
    root: &Path,
    runtime: &crate::RuntimeBroker,
) -> Result<Resolved> {
    let service = runtime.service();
    let id = kind.resource_id();
    if service.status(id).is_none() {
        return Err(missing(id));
    }
    let local = service.system_resource_dir(id);
    let (directory, system) = if let Some(local) = local {
        (local, true)
    } else {
        (
            service.installed_path(id).ok_or_else(|| missing(id))?,
            false,
        )
    };
    let (program, args, options, scratch) = match kind {
        LanguageServer::Rust => (
            directory.join(if cfg!(windows) {
                "rust-analyzer.exe"
            } else {
                "rust-analyzer"
            }),
            vec![],
            None,
            None,
        ),
        LanguageServer::TypeScript => {
            let program = runtime
                .resolve(
                    &kind.requirement().expect("Node prerequisite"),
                    Some(root),
                    None,
                )
                .map_err(|e| {
                    CoreError::other(format!(
                        "{id} requires Node >=22.22.2; install node-24 in runtime resources: {e}"
                    ))
                })?
                .executable;
            let script = directory.join(if system {
                "lib/cli.mjs"
            } else {
                "server/package/lib/cli.mjs"
            });
            let local_compiler = directory
                .parent()
                .unwrap_or(&directory)
                .join("typescript/lib/tsserver.js");
            let compiler = if system && local_compiler.is_file() {
                local_compiler
            } else {
                service
                    .installed_path(id)
                    .ok_or_else(|| missing(id))?
                    .join("compiler/package/lib/tsserver.js")
            };
            if !compiler.is_file() {
                return Err(CoreError::other(
                    "TypeScript analysis SDK missing; install lsp-typescript in runtime resources",
                ));
            }
            // TS's version loader splits on the native separator. PathBuf::join
            // preserves embedded '/' on Windows, so normalize components first.
            let compiler: PathBuf = compiler.components().collect();
            (
                program,
                vec![script.to_string_lossy().into_owned(), "--stdio".into()],
                Some(serde_json::json!({"tsserver":{"path":compiler}})),
                None,
            )
        }
        LanguageServer::Python => {
            let program = runtime
                .resolve(
                    &kind.requirement().expect("Node prerequisite"),
                    Some(root),
                    None,
                )
                .map_err(|e| {
                    CoreError::other(format!(
                        "{id} requires Node >=14; install node-24 in runtime resources: {e}"
                    ))
                })?
                .executable;
            let script = directory.join(if system {
                "langserver.index.js"
            } else {
                "package/langserver.index.js"
            });
            (
                program,
                vec![script.to_string_lossy().into_owned(), "--stdio".into()],
                None,
                None,
            )
        }
        LanguageServer::Java => {
            let program = runtime
                .resolve(
                    &kind.requirement().expect("Java prerequisite"),
                    Some(root),
                    None,
                )
                .map_err(|e| {
                    CoreError::other(format!(
                        "{id} requires Java >=25; install jdk-25 in runtime resources: {e}"
                    ))
                })?
                .executable;
            let server = if system {
                directory.clone()
            } else {
                directory.join("server")
            };
            let mut launchers = Vec::new();
            for entry in std::fs::read_dir(server.join("plugins"))
                .map_err(|e| CoreError::other(format!("read JDT LS launchers: {e}")))?
                .take(4097)
            {
                let entry = entry
                    .map_err(|e| CoreError::other(format!("read JDT LS launcher entry: {e}")))?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("org.eclipse.equinox.launcher_") && name.ends_with(".jar") {
                    launchers.push(entry.path());
                }
            }
            if launchers.len() != 1 {
                return Err(CoreError::invalid(
                    "JDT LS requires exactly one Equinox launcher",
                ));
            }
            let scratch = tempfile::Builder::new()
                .prefix("deepagent-jdtls-")
                .tempdir()
                .map_err(|e| CoreError::other(format!("create private JDT LS workspace: {e}")))?;
            let platform = if cfg!(windows) {
                "config_win"
            } else if cfg!(target_os = "macos") {
                "config_mac"
            } else {
                "config_linux"
            };
            // Eclipse's official launcher uses a shared read-only configuration
            // and per-client writable state; no writes into downloaded resources.
            let args = vec![
                "-Declipse.application=org.eclipse.jdt.ls.core.id1".into(),
                "-Dosgi.bundles.defaultStartLevel=4".into(),
                "-Declipse.product=org.eclipse.jdt.ls.core.product".into(),
                "-Dosgi.checkConfiguration=true".into(),
                format!(
                    "-Dosgi.sharedConfiguration.area={}",
                    server.join(platform).display()
                ),
                "-Dosgi.sharedConfiguration.area.readOnly=true".into(),
                "-Dosgi.configuration.cascaded=true".into(),
                "-Xms128m".into(),
                "-Xmx1G".into(),
                "--add-modules=ALL-SYSTEM".into(),
                "--add-opens=java.base/java.util=ALL-UNNAMED".into(),
                "--add-opens=java.base/java.lang=ALL-UNNAMED".into(),
                "-jar".into(),
                launchers.remove(0).to_string_lossy().into_owned(),
                "-configuration".into(),
                scratch
                    .path()
                    .join("configuration")
                    .to_string_lossy()
                    .into_owned(),
                "-data".into(),
                scratch
                    .path()
                    .join("workspace")
                    .to_string_lossy()
                    .into_owned(),
            ];
            (program, args, None, Some(scratch))
        }
    };
    let extension = format!(
        ".{}",
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
    );
    Ok(Resolved {
        config: LspServerConfig {
            command: program.to_string_lossy().into_owned(),
            args,
            extension_to_language: BTreeMap::from([(extension, kind.language_id(path).into())]),
            initialization_options: options,
        },
        scratch,
    })
}
fn missing(id: &str) -> CoreError {
    CoreError::other(format!("language server unavailable; install {id} in Settings > Runtime resources, or configure a host lspServers override"))
}
