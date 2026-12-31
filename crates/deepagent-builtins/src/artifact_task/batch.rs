use super::*;
use crate::fs_guard::WriteTarget;
use deepagent_persistence::fs_commit::rename_no_replace;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use tempfile::TempDir;

const MAX_ENTRIES: usize = 50_000;
const MAX_FILES: usize = 5_000;
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
const PREVIEW: usize = 40;

#[derive(Debug)]
pub(super) struct Failure(&'static str, String);
type BatchResult<T> = std::result::Result<T, Failure>;

impl Failure {
    pub(super) fn output(self) -> ToolOutput {
        let mut out = ToolOutput::failure(self.1);
        out.value["code"] = self.0.into();
        out
    }

    fn limit() -> Self {
        Self(
            "input_validation_error",
            "batch limit exceeded; narrow input_root or file_pattern".into(),
        )
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        let code = match error.kind() {
            io::ErrorKind::PermissionDenied => "access_denied",
            io::ErrorKind::AlreadyExists => "output_exists",
            io::ErrorKind::NotFound => "not_found",
            _ => "io_error",
        };
        Self(code, error.to_string())
    }
}

impl From<CoreError> for Failure {
    fn from(error: CoreError) -> Self {
        Self("access_denied", error.to_string())
    }
}

fn check(ctx: &ToolExecutionContext, start: Instant) -> BatchResult<()> {
    if ctx.is_cancelled() {
        Err(Failure("cancelled", "artifact task cancelled".into()))
    } else if start.elapsed() >= ctx.timeout() {
        Err(Failure("timeout", "artifact task timed out".into()))
    } else {
        Ok(())
    }
}

struct Stage {
    temporary: TempDir,
    target: WriteTarget,
    root: WorkspaceRoot,
}

impl Stage {
    fn new(root: &WorkspaceRoot, output: &str) -> BatchResult<Self> {
        let path = root.resolve(output)?;
        let target = root.entry_target(&path, false)?;
        if protected(&target.path().to_string_lossy()) {
            return Err(Failure(
                "access_denied",
                "protected output directory".into(),
            ));
        }
        if target.path().try_exists()? {
            return Err(Failure(
                "output_exists",
                "output_root already exists".into(),
            ));
        }
        let parent = target.path().parent().expect("entry has a parent");
        let temporary = tempfile::Builder::new()
            .prefix(".artifact-")
            .tempdir_in(parent)?;
        let root = WorkspaceRoot::new(temporary.path());
        Ok(Self {
            temporary,
            target,
            root,
        })
    }

    fn write_verified(&self, relative: &Path, bytes: &[u8]) -> BatchResult<()> {
        let path = self.root.path().join(relative);
        let target = self.root.entry_target(&path, true)?;
        let mut file = target.stage()?;
        file.file_mut().write_all(bytes)?;
        file.publish(&target, false)?;
        let mut actual = Vec::new();
        self.root
            .open_read(&path)?
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut actual)?;
        if actual != bytes {
            return Err(Failure(
                "verification_failed",
                format!("byte mismatch in {}", relative.display()),
            ));
        }
        Ok(())
    }
}

pub(super) struct Prepared {
    stage: Option<Stage>,
    result: Value,
}

impl Prepared {
    pub(super) fn publish(self, ctx: &ToolExecutionContext, start: Instant) -> BatchResult<Value> {
        check(ctx, start)?;
        if let Some(stage) = self.stage {
            let _mutation = deepagent_workspace::GitContextMutation::new(stage.target.path());
            rename_no_replace(stage.temporary.path(), stage.target.path())?;
            let _ = stage.temporary.keep();
        }
        Ok(self.result)
    }
}

struct Selection {
    reader: WorkspaceRoot,
    base: PathBuf,
    files: Vec<PathBuf>,
    skipped: usize,
    exact: bool,
}

fn select(
    root: &WorkspaceRoot,
    task: &Task,
    matcher: &Override,
    ctx: &ToolExecutionContext,
    start: Instant,
) -> BatchResult<Selection> {
    let exact = task.external(root);
    // External access was granted for this exact path and arguments. Never
    // extend that grant to a redirect or use it for output.
    let reader = root.clone().with_access(if exact {
        FsAccess::ReadAnywhere
    } else {
        FsAccess::ReadOnly
    });
    let input: PathBuf = std::path::absolute(reader.resolve_read(&task.input_root)?)?
        .components()
        .collect();
    let identity = if exact {
        reader.exact_read_identity(&input)?
    } else {
        reader.read_identity(&input)?
    };
    if protected(&identity.to_string_lossy()) || fs::symlink_metadata(&input)?.is_symlink() {
        return Err(Failure("access_denied", "protected input or link".into()));
    }
    let mut files = Vec::new();
    let mut skipped = 0;
    let base = if identity.is_file() {
        let name = PathBuf::from(input.file_name().expect("file has a name"));
        if matcher.matched(&name, false).is_whitelist() {
            files.push(name);
        }
        input.parent().expect("file has a parent").to_path_buf()
    } else {
        let mut pending = vec![PathBuf::new()];
        let mut visited = 0;
        while let Some(dir) = pending.pop() {
            check(ctx, start)?;
            let directory = if dir.as_os_str().is_empty() {
                input.clone()
            } else {
                input.join(&dir)
            };
            let snapshot = reader.read_directory_checked(&directory, exact)?;
            if !snapshot.identity.starts_with(&identity) {
                return Err(Failure("access_denied", "input directory changed".into()));
            }
            visited += snapshot.entries.len();
            if visited > MAX_ENTRIES {
                return Err(Failure::limit());
            }
            for entry in snapshot.entries {
                let name = entry
                    .name
                    .to_str()
                    .ok_or_else(|| Failure("input_validation_error", "non-UTF-8 path".into()))?;
                if entry.is_link || protected(name) || name.starts_with(".artifact-") {
                    skipped += 1;
                    continue;
                }
                let relative = dir.join(name);
                if entry.is_dir {
                    if task.recursive {
                        pending.push(relative);
                    }
                } else if matcher.matched(&relative, false).is_whitelist() {
                    if files.len() >= MAX_FILES {
                        return Err(Failure::limit());
                    }
                    files.push(relative);
                }
            }
        }
        input
    };
    files.sort();
    if files.is_empty() && !task.operation.report() {
        return Err(Failure(
            "input_missing",
            "no files matched; no output created".into(),
        ));
    }
    Ok(Selection {
        reader,
        base,
        files,
        skipped,
        exact,
    })
}

// Preserve number spellings and duplicate object keys. Only JSON whitespace
// outside strings can contain literal CR/LF in a validated value.
fn convert(op: Operation, bytes: &[u8], path: &mut PathBuf) -> BatchResult<Vec<u8>> {
    use serde_json::value::RawValue;
    let invalid = |e: serde_json::Error| {
        Failure(
            "input_validation_error",
            format!(
                "{}: invalid JSON at line {}, column {}",
                path.display(),
                e.line(),
                e.column()
            ),
        )
    };
    let mut out = Vec::new();
    match op {
        Operation::JsonToJsonl => {
            let rows: Vec<&RawValue> = serde_json::from_slice(bytes).map_err(invalid)?;
            for row in rows {
                out.extend(row.get().replace(['\r', '\n'], " ").as_bytes());
                out.push(b'\n');
            }
            path.set_extension("jsonl");
        }
        Operation::JsonlToJson => {
            out.push(b'[');
            for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                let row: &RawValue = serde_json::from_slice(line).map_err(|_| {
                    Failure(
                        "input_validation_error",
                        format!("{}: invalid JSON on line {}", path.display(), i + 1),
                    )
                })?;
                if out.len() > 1 {
                    out.push(b',');
                }
                out.extend(row.get().as_bytes());
            }
            out.extend(b"]\n");
            path.set_extension("json");
        }
        _ => unreachable!("only conversion tasks"),
    }
    Ok(out)
}

#[derive(Default, Serialize)]
struct Stats {
    files: usize,
    bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<usize>,
}

pub(super) fn prepare(
    root: WorkspaceRoot,
    task: Task,
    matcher: Override,
    ctx: &ToolExecutionContext,
    start: Instant,
) -> BatchResult<Prepared> {
    check(ctx, start)?;
    let selection = select(&root, &task, &matcher, ctx, start)?;
    // Finish enumeration before creating staging, including input_root=".".
    let writer = if root.access() == FsAccess::Full {
        root.with_access(FsAccess::Workspace)
    } else {
        root
    };
    let stage = task
        .output_root
        .as_deref()
        .map(|output| Stage::new(&writer, output))
        .transpose()?;
    let mut files = Vec::new();
    let mut extensions = BTreeMap::<String, Stats>::new();
    let mut total = 0u64;
    let mut binary = 0;
    let mut verified = 0;
    for relative in &selection.files {
        check(ctx, start)?;
        let path = selection.base.join(relative);
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(Failure(
                "access_denied",
                "expected a regular input file".into(),
            ));
        }
        let file = if selection.exact {
            selection.reader.open_read_exact(&path)?
        } else {
            selection.reader.open_read(&path)?
        };
        let size = file.metadata()?.len();
        total = total.checked_add(size).ok_or_else(Failure::limit)?;
        let mut entry = json!({"path":relative,"bytes":size});
        let ext = relative
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let counts = extensions.entry(ext).or_default();
        counts.files += 1;
        counts.bytes += size;
        if task.operation != Operation::Inventory {
            if size > MAX_FILE || total > MAX_TOTAL {
                return Err(Failure(
                    "input_validation_error",
                    format!(
                        "{}: exceeds 16 MiB per file or 128 MiB per batch",
                        relative.display()
                    ),
                ));
            }
            let mut bytes = Vec::new();
            file.take(size + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 != size {
                return Err(Failure(
                    "input_missing",
                    format!("input changed: {}", relative.display()),
                ));
            }
            if task.operation == Operation::CodeStats {
                match std::str::from_utf8(&bytes)
                    .ok()
                    .filter(|text| !text.contains('\0'))
                {
                    Some(text) => {
                        let n = text.lines().count();
                        entry["lines"] = n.into();
                        *counts.lines.get_or_insert(0) += n;
                    }
                    None => {
                        binary += 1;
                        entry["binary_or_non_utf8"] = true.into();
                    }
                }
            } else {
                let mut dest = relative.clone();
                if task.operation != Operation::Copy {
                    bytes = convert(task.operation, &bytes, &mut dest)?;
                }
                stage
                    .as_ref()
                    .expect("validated output")
                    .write_verified(&dest, &bytes)?;
                entry["output"] = json!(dest);
                verified += 1;
            }
        }
        files.push(entry);
    }
    let mut result = json!({
        "operation":task.operation, "output_root":task.output_root, "preserved_source":true,
        "matched":files.len(), "bytes":total, "skipped_entries":selection.skipped,
        "binary_or_non_utf8":binary, "extensions":extensions,
        "files":files, "truncated":false,
    });
    if let Some(stage) = &stage {
        if task.operation.report() {
            let bytes = serde_json::to_vec_pretty(&result).map_err(io::Error::other)?;
            stage.write_verified(Path::new("report.json"), &bytes)?;
            verified += 1;
        }
    }
    result["verified_files"] = verified.into();
    if files.len() > PREVIEW || extensions.len() > PREVIEW {
        result["files"].as_array_mut().unwrap().truncate(PREVIEW);
        result["extensions"] = json!(extensions.iter().take(PREVIEW).collect::<BTreeMap<_, _>>());
        result["truncated"] = true.into();
    }
    Ok(Prepared { stage, result })
}
