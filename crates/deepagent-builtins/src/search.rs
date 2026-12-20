//! Ripgrep-family regex/ignore crates, with host-owned budgets and authorized
//! file opens. `query` remains literal for compatibility; `pattern` is regex.
use crate::{glob_match::glob_match, WorkspaceRoot};
use deepagent_core::{CoreError, Result};
use deepagent_tools::{ToolExecutionContext, ToolOutput};
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 5000;

#[derive(Deserialize)]
struct Request {
    query: Option<String>,
    pattern: Option<String>,
    #[serde(default = "default_glob")]
    glob: String,
    #[serde(default = "default_true")]
    case_sensitive: bool,
    #[serde(default)]
    multiline: bool,
    #[serde(default)]
    context: usize,
    #[serde(default = "default_mode")]
    output_mode: String,
    head_limit: Option<usize>,
}
fn default_glob() -> String {
    "**".into()
}
fn default_true() -> bool {
    true
}
fn default_mode() -> String {
    "content".into()
}

pub(crate) fn schema() -> Value {
    json!({"type":"object","properties":{
        "query":{"type":"string","description":"Legacy literal substring; use either query or regex pattern."},
        "pattern":{"type":"string","description":"Rust/ripgrep regex syntax. Mutually exclusive with query."},
        "glob":{"type":"string","default":"**"},"case_sensitive":{"type":"boolean","default":true},
        "multiline":{"type":"boolean","default":false},"context":{"type":"integer","minimum":0,"maximum":20},
        "output_mode":{"type":"string","enum":["content","files_with_matches","count"]},
        "head_limit":{"type":"integer","minimum":1,"maximum":1000}},
        "additionalProperties":false})
}

// Shared by registry preflight and direct Tool invocations.
fn parse(args: &Value, limit: usize) -> Result<(Request, String, usize)> {
    let request = Request::deserialize(args)?;
    let needle = match (&request.query, &request.pattern) {
        (Some(query), None) => regex::escape(query),
        (None, Some(pattern)) => pattern.clone(),
        _ => {
            return Err(CoreError::invalid(
                "provide exactly one of query or pattern",
            ))
        }
    };
    if needle.len() > 10000 || request.context > 20 {
        return Err(CoreError::invalid(
            "search pattern or context exceeds limit",
        ));
    }
    let limit = request.head_limit.unwrap_or(limit);
    if !(1..=1000).contains(&limit) {
        return Err(CoreError::invalid("head_limit must be between 1 and 1000"));
    }
    if !matches!(
        request.output_mode.as_str(),
        "content" | "files_with_matches" | "count"
    ) {
        return Err(CoreError::invalid("invalid output_mode"));
    }
    Ok((request, needle, limit))
}

pub(crate) fn validate_input(args: Value, limit: usize) -> Result<Value> {
    parse(&args, limit)?;
    Ok(args)
}

pub(crate) async fn invoke(
    root: WorkspaceRoot,
    limit: usize,
    args: Value,
    context: ToolExecutionContext,
) -> Result<ToolOutput> {
    let (request, needle, limit) = parse(&args, limit)?;
    let token = context.cancellation_token().child_token();
    let worker_context =
        ToolExecutionContext::from_token_and_flag(token.clone(), context.cancel_flag())
            .with_timeout(context.timeout());
    // Same ownership pattern as AppCore's session search worker: dropping the
    // awaiting invocation cancels blocking traversal without cancelling siblings.
    let _cancel_on_drop = token.drop_guard();
    tokio::task::spawn_blocking(move || {
        let regex = RegexBuilder::new(&needle)
            .case_insensitive(!request.case_sensitive)
            .multi_line(true)
            .dot_matches_new_line(request.multiline)
            .size_limit(1024 * 1024)
            .build()
            .map_err(|e| CoreError::invalid(format!("invalid search regex: {e}")))?;
        search(root, request, regex, limit, worker_context)
    })
    .await
    .map_err(|e| CoreError::other(format!("search worker failed: {e}")))?
}

fn search(
    root: WorkspaceRoot,
    request: Request,
    regex: regex::Regex,
    limit: usize,
    context: ToolExecutionContext,
) -> Result<ToolOutput> {
    if context.is_cancelled() {
        return Err(CoreError::other("search cancelled"));
    }
    let mut ignores = IgnoreStack::default();
    let mut output = SearchOutput::default();
    let started = std::time::Instant::now();
    let traversal = super::file_tools::walk_files(
        &root,
        |path, is_dir| {
            if context.is_cancelled() || started.elapsed() >= context.timeout() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "search cancelled or timed out",
                ));
            }
            ignores.include(&root, path, is_dir)
        },
        |path| output.visit(&root, path, &request, &regex, limit, &context),
    );
    if let Err(error) = traversal {
        return Ok(ToolOutput::failure(format!(
            "search traversal failed: {error}"
        )));
    }
    Ok(ToolOutput::success(json!({
        "query":request.query,"pattern":request.pattern,"hits":output.hits,
        "files":output.files,"counts":output.counts,"truncated":output.reason.is_some(),
        "truncation_reason":output.reason,"files_scanned":output.visited,
        "bytes_scanned":output.total_bytes,"skipped_large_files":output.skipped_large,
        "skipped_unreadable":output.skipped_unreadable,
    })))
}

#[derive(Default)]
struct SearchOutput {
    hits: Vec<Value>,
    files: Vec<String>,
    counts: Vec<Value>,
    visited: usize,
    total_bytes: u64,
    reason: Option<&'static str>,
    skipped_large: usize,
    skipped_unreadable: usize,
}
impl SearchOutput {
    fn stop(&mut self, reason: &'static str) -> std::io::Result<bool> {
        self.reason = Some(reason);
        Ok(false)
    }

    fn visit(
        &mut self,
        root: &WorkspaceRoot,
        path: &std::path::Path,
        request: &Request,
        regex: &regex::Regex,
        limit: usize,
        context: &ToolExecutionContext,
    ) -> std::io::Result<bool> {
        let rel = root.relativize(path);
        if !glob_match(&request.glob, &rel) {
            return Ok(true);
        }
        if self.visited >= MAX_FILES {
            return self.stop("file_limit");
        }
        self.visited += 1;
        let file = match root.open_read(path) {
            Ok(file) => file,
            Err(_) => {
                self.skipped_unreadable += 1;
                return Ok(true);
            }
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            self.skipped_unreadable += 1;
            return Ok(true);
        }
        if bytes.len() as u64 > MAX_FILE_BYTES {
            self.skipped_large += 1;
            return Ok(true);
        }
        self.total_bytes += bytes.len() as u64;
        if self.total_bytes > MAX_TOTAL_BYTES {
            return self.stop("byte_limit");
        }
        if bytes.contains(&0) {
            return Ok(true);
        }
        let Ok(content) = String::from_utf8(bytes) else {
            return Ok(true);
        };
        let lines: Vec<&str> = content.lines().collect();
        let mut matching = match_lines(regex, &content, &lines, request.multiline);
        let Some(first) = matching.next() else {
            return Ok(true);
        };
        match request.output_mode.as_str() {
            "files_with_matches" => {
                if self.files.len() == limit {
                    return self.stop("result_limit");
                }
                self.files.push(rel);
            }
            "count" => {
                if self.counts.len() == limit {
                    return self.stop("result_limit");
                }
                self.counts
                    .push(json!({"file":rel,"count":1+matching.count()}));
            }
            _ => {
                for line in std::iter::once(first).chain(matching) {
                    if context.is_cancelled() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::Interrupted,
                            "search cancelled",
                        ));
                    }
                    if self.hits.len() == limit {
                        return self.stop("result_limit");
                    }
                    let text = lines.get(line).copied().unwrap_or_default();
                    let before: Vec<_> = lines
                        .iter()
                        .take(line)
                        .skip(line.saturating_sub(request.context))
                        .map(|line| excerpt(line))
                        .collect();
                    let after: Vec<_> = lines
                        .iter()
                        .skip(line + 1)
                        .take(request.context)
                        .map(|line| excerpt(line))
                        .collect();
                    self.hits.push(json!({"file":rel,"line":line+1,"text":excerpt(text),"text_truncated":text.chars().count()>200,"before":before,"after":after}));
                }
            }
        }
        Ok(true)
    }
}

fn excerpt(text: &str) -> String {
    text.chars().take(200).collect()
}

// Lazy indices keep empty regexes bounded. Multiline locations advance from
// the previous match instead of recounting each prefix, O(file size).
fn match_lines<'a>(
    regex: &'a regex::Regex,
    content: &'a str,
    lines: &'a [&'a str],
    multiline: bool,
) -> Box<dyn Iterator<Item = usize> + 'a> {
    if multiline {
        let mut offset = 0;
        let mut line_number = 0;
        Box::new(regex.find_iter(content).map(move |found| {
            line_number += content[offset..found.start()]
                .bytes()
                .filter(|b| *b == b'\n')
                .count();
            offset = found.start();
            line_number
        }))
    } else {
        Box::new(
            lines
                .iter()
                .enumerate()
                .filter_map(|(i, line)| regex.is_match(line).then_some(i)),
        )
    }
}

/// Parse ignore files through authorized handles, never by reopening a pathname
/// inside an external walker. Inherited matchers follow the lexical alias path.
#[derive(Default)]
struct IgnoreStack(Vec<DirectoryIgnores>);
struct DirectoryIgnores {
    directory: std::path::PathBuf,
    // .ignore has higher priority than .gitignore, even in a parent directory.
    rules: [ignore::gitignore::Gitignore; 2],
}
impl IgnoreStack {
    fn include(
        &mut self,
        root: &WorkspaceRoot,
        path: &std::path::Path,
        is_dir: bool,
    ) -> std::io::Result<bool> {
        while self
            .0
            .last()
            .is_some_and(|layer| !path.starts_with(&layer.directory))
        {
            self.0.pop();
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path != root.path() && name.starts_with('.') {
            return Ok(false);
        }
        let mut ignored = false;
        for priority in 0..2 {
            for layer in &self.0 {
                match layer.rules[priority].matched_path_or_any_parents(path, is_dir) {
                    ignore::Match::Ignore(_) => ignored = true,
                    ignore::Match::Whitelist(_) => ignored = false,
                    ignore::Match::None => {}
                }
            }
        }
        if ignored {
            return Ok(false);
        }
        if is_dir {
            self.0.push(DirectoryIgnores {
                directory: path.to_owned(),
                rules: [
                    read_ignore(root, path, ".gitignore")?,
                    read_ignore(root, path, ".ignore")?,
                ],
            });
        }
        Ok(true)
    }
}

fn read_ignore(
    root: &WorkspaceRoot,
    directory: &std::path::Path,
    filename: &str,
) -> std::io::Result<ignore::gitignore::Gitignore> {
    let path = directory.join(filename);
    let file = match root.open_read(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ignore::gitignore::Gitignore::empty())
        }
        Err(error) => return Err(error),
    };
    let mut content = String::new();
    file.take(65537).read_to_string(&mut content)?;
    if content.len() > 65536 {
        return Err(std::io::Error::other("ignore file exceeds 64 KiB"));
    }
    let mut builder = ignore::gitignore::GitignoreBuilder::new(directory);
    for line in content.lines() {
        builder
            .add_line(Some(path.clone()), line)
            .map_err(std::io::Error::other)?;
    }
    builder.build().map_err(std::io::Error::other)
}
