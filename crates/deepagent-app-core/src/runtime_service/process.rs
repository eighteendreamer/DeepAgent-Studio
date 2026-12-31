//! Process selection shared by preflight and dispatch.
use super::*;
use deepagent_builtins::bash_tool::NativeProgram;

/// Only a command name, never a path, argument list or shell expression.
pub(crate) fn program_name(name: &str) -> bool {
    name.len() <= 255
        && name.starts_with(|c: char| c.is_alphanumeric() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "._+-".contains(c))
        && !name.ends_with('.')
}

/// SDK-specific launch adapters. Other names use ordinary PATH resolution.
pub(crate) fn program_kind(file: &str) -> Option<RuntimeKind> {
    match file.to_ascii_lowercase().as_str() {
        "node" | "node.exe" | "npm" => Some(RuntimeKind::Node),
        "python" | "python3" | "python.exe" => Some(RuntimeKind::Python),
        "java" | "java.exe" => Some(RuntimeKind::Java),
        _ => None,
    }
}

/// Passive lookup only. Never search the process cwd, start a launcher, or grant a mount.
pub(crate) fn path_program(name: &str, broker: Option<&RuntimeBroker>) -> Option<PathBuf> {
    if !program_name(name) {
        return None;
    }
    let disabled = broker
        .map(RuntimeBroker::service)
        .filter(|s| !s.workspace_tools_enabled());
    let sensitive = deepagent_builtins::fs_guard::is_sensitive_path;
    for path in path_candidates(name) {
        if sensitive(&path.to_string_lossy()) {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !path
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                continue;
            }
        }
        let Ok(target) = physical(&path) else {
            continue;
        };
        if sensitive(&target.to_string_lossy())
            || disabled.as_ref().is_some_and(|s| s.workspace_path(&path))
        {
            continue;
        }
        // Preserve the launcher name for multi-call binaries and virtual environments.
        return Some(path);
    }
    None
}

pub(crate) fn npm_cli(node: &Path, env: &BTreeMap<String, String>) -> Option<PathBuf> {
    let bin = node.parent()?;
    std::iter::once(bin.to_owned())
        .chain(env.get("PATH").into_iter().flat_map(std::env::split_paths))
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            [
                dir.join("node_modules/npm/bin/npm-cli.js"),
                dir.join("../lib/node_modules/npm/bin/npm-cli.js"),
                dir.join("../share/nodejs/npm/bin/npm-cli.js"),
                dir.join("npm").canonicalize().unwrap_or_default(),
            ]
        })
        .find(|p| p.ends_with("npm-cli.js") && p.is_file())
}

/// Normalize NVM links before deriving the per-call read grant.
pub(crate) fn physical(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .map_err(|e| CoreError::invalid(format!("cannot resolve {}: {e}", path.display())))?;
    #[cfg(windows)]
    if let Some(value) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        if !Path::new(value).is_absolute() {
            return Err(CoreError::invalid("expected local absolute drive path"));
        }
        return Ok(value.into());
    }
    Ok(path)
}

#[derive(Clone)]
pub(crate) struct ResolvedProgram {
    pub program: NativeProgram,
    pub version: Option<String>,
    pub source: &'static str,
    pub environment: BTreeMap<String, String>,
}

impl RuntimeBroker {
    /// Passive counterpart to named program resolution. No project launchers,
    /// version commands or writes. A candidate is not backend execution proof.
    pub(crate) fn program_hint(
        &self,
        kind: RuntimeKind,
    ) -> Option<(PathBuf, RuntimeSource, Option<String>)> {
        let service = self.service();
        let disabled = kind != RuntimeKind::Java && !service.workspace_tools_enabled();
        let local = service
            .local_runtime_candidates(kind, disabled)
            .map(|path| (path, RuntimeSource::Local));
        let managed = (!disabled)
            .then(|| service.managed_runtime_candidates(kind))
            .into_iter()
            .flatten()
            .map(|path| (path, RuntimeSource::Managed));
        local.chain(managed).find_map(|(path, source)| {
            if !path.is_absolute() {
                return None;
            }
            let executable = physical(&path).ok()?;
            let version = match service
                .probes
                .known_version(&executable, source == RuntimeSource::Managed)
            {
                Some(None) => return None,
                known => known.flatten(),
            };
            Some((executable, source, version))
        })
    }

    pub(crate) fn resolve_program(
        &self,
        name: &str,
        root: &deepagent_builtins::WorkspaceRoot,
        plugin: bool,
        managed_only: bool,
    ) -> Result<ResolvedProgram> {
        let path = Path::new(name);
        let absolute = path.is_absolute();
        let file = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !absolute && path.components().count() != 1 {
            return Err(CoreError::invalid(
                "expected runtime name or absolute executable",
            ));
        }
        let kind = program_kind(&file);
        let mut environment = BTreeMap::new();
        let mut args = vec![];
        let mut mounts = vec![];
        let mut version = None;
        let mut source = "absolute";
        // Never use model paths or a project's binaries as host version probes.
        let selected = kind
            .map(|kind| {
                let mut req = if plugin {
                    workspace_tools::node_requirement()
                } else {
                    RuntimeRequirement {
                        kind,
                        version: None,
                        preference: RuntimePreference::PreferLocal,
                    }
                };
                if managed_only {
                    req.preference = RuntimePreference::ManagedOnly;
                }
                self.resolve(&req, None, None)
            })
            .transpose();
        let runtime = if absolute {
            selected.ok().flatten()
        } else {
            selected?
        };
        let runtime = runtime.filter(|r| !absolute || same_path(path, &r.executable));
        let executable = if let Some(runtime) = runtime {
            let exe = physical(&runtime.executable)?;
            let bin = exe
                .parent()
                .ok_or_else(|| CoreError::invalid("missing SDK bin"))?;
            source = match runtime.source {
                RuntimeSource::Local => "local",
                RuntimeSource::Managed => "managed",
            };
            version = Some(runtime.version);
            environment.insert(runtime.kind.env_key().into(), exe.display().to_string());
            let paths = std::env::var_os("PATH").unwrap_or_default();
            let paths = std::env::join_paths(
                std::iter::once(bin.to_owned()).chain(std::env::split_paths(&paths)),
            )
            .map_err(|_| CoreError::invalid("invalid runtime PATH"))?;
            environment.insert("PATH".into(), paths.to_string_lossy().into_owned());
            mounts.push(exe.clone());
            if file == "npm" && !absolute {
                let cli = npm_cli(&exe, &environment)
                    .ok_or_else(|| CoreError::invalid("runtime_missing: npm-cli.js"))?;
                let cli = physical(&cli)?;
                let package = cli
                    .parent()
                    .and_then(Path::parent)
                    .filter(|p| p.ends_with("npm"))
                    .ok_or_else(|| CoreError::invalid("invalid npm package root"))?;
                mounts.push(package.to_owned());
                environment.insert("DEEPAGENT_NPM".into(), cli.display().to_string());
                args.push(cli.display().to_string());
            }
            // Standalone Windows SDKs require sibling DLLs and standard libraries.
            #[cfg(windows)]
            match runtime.kind {
                RuntimeKind::Python if bin.join("Lib").is_dir() && bin.join("DLLs").is_dir() => {
                    mounts.extend([bin.join("Lib"), bin.join("DLLs")]);
                    // Keep environments, caches and user files under the SDK root private.
                    let entries = std::fs::read_dir(bin).map_err(|e| {
                        CoreError::invalid(format!("cannot inspect Python DLLs: {e}"))
                    })?;
                    for entry in entries {
                        let entry = entry.map_err(|e| CoreError::invalid(e.to_string()))?;
                        let path = entry.path();
                        if path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
                            && entry.file_type().is_ok_and(|ty| ty.is_file())
                        {
                            mounts.push(path);
                        }
                    }
                }
                RuntimeKind::Java
                    if bin.ends_with("bin") && bin.join("../lib/modules").is_file() =>
                {
                    mounts = vec![bin.to_owned(), physical(&bin.join("../lib"))?];
                }
                _ => {}
            }
            exe
        } else if absolute {
            let path = root.resolve_read(name)?;
            physical(&path)?
        } else if !plugin && !managed_only && kind.is_none() {
            let path = path_program(name, Some(self)).ok_or_else(|| {
                CoreError::invalid("runtime_missing: command not found on host PATH")
            })?;
            source = "path";
            // A name must not authorize any path that an explicit call could not read.
            root.resolve_read(
                path.to_str()
                    .ok_or_else(|| CoreError::invalid("invalid program path"))?,
            )?
        } else {
            return Err(CoreError::invalid("runtime_missing: no compatible runtime"));
        };
        if !executable.is_file()
            || cfg!(windows)
                && !executable
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(CoreError::invalid("expected a native executable file"));
        }
        let workspace = physical(root.path())?;
        mounts.retain(|p| !p.starts_with(&workspace));
        Ok(ResolvedProgram {
            program: NativeProgram {
                executable,
                args,
                readonly_runtime_paths: mounts,
            },
            version,
            source,
            environment,
        })
    }
}
