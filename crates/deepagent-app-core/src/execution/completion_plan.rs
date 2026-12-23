//! Auto-discovered build/test acceptance plans (Phase E, CompletionGate
//! deepening; intent-layer cleanup 2026-07-28).
//!
//! Claude Code verifies a coding task against the project's own toolchain
//! before accepting completion, and it does so based on WHAT ACTUALLY
//! HAPPENED (non-trivial implementation on this turn), never by grepping the
//! user's prompt for "code"/"compile"/"refactor" keywords. This module
//! mirrors that split:
//! - **Discovery** (here) is purely structural: if the workspace has a
//!   recognized build system, a [`VerificationPlan`] is produced. No prompt
//!   inspection — guessing intent from prompt text is the anti-pattern we
//!   removed.
//! - **Triggering** lives in the runtime loop, which runs the plan only when
//!   the run actually created/modified files (fact-based gate). A pure
//!   question in a cargo repo mutates nothing, so no build runs.
//!
//! Discovery prefers inexpensive checks (which may still execute project code)
//! (`cargo check`, `tsc --noEmit`, `python -m compileall`); full test suites
//! stay opt-in.

use std::path::Path;
use std::sync::Arc;

use deepagent_runtime::VerificationPlan;
use deepagent_verification::{Command, CommandRunner, VerificationStep};

/// Discover a workspace-level acceptance plan for `root`.
///
/// Purely structural: returns a plan when a recognized build system exists,
/// `None` otherwise. Whether the plan actually runs is decided by the runtime
/// loop based on real filesystem mutations — this function never inspects the
/// prompt (that was the intent-guessing anti-pattern).
pub(crate) fn discover_verification_plan(
    root: &Path,
    runner: Arc<dyn CommandRunner>,
) -> Option<VerificationPlan> {
    let steps = discover_steps(root);
    if steps.is_empty() {
        return None;
    }
    let mut plan = VerificationPlan::new(steps, runner);
    plan.select_steps = Some(select_changed_steps);
    Some(plan)
}

/// Select build systems from changed artifacts, not merely the workspace type.
fn select_changed_steps(paths: &[String], steps: &[VerificationStep]) -> Vec<VerificationStep> {
    steps
        .iter()
        .filter(|step| {
            paths.iter().any(|path| {
                let path = Path::new(path);
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                let ext = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or_default();
                match step.command.program.as_str() {
                    "cargo" => ext == "rs" || matches!(name, "Cargo.toml" | "Cargo.lock"),
                    "tsc" => {
                        matches!(ext, "ts" | "tsx" | "js" | "jsx")
                            || matches!(name, "tsconfig.json" | "package.json")
                    }
                    "go" => ext == "go" || matches!(name, "go.mod" | "go.sum"),
                    "mvn" => matches!(ext, "java" | "kt") || name == "pom.xml",
                    "dotnet" => matches!(ext, "cs" | "csproj" | "sln" | "props" | "targets"),
                    "python" => {
                        ext == "py"
                            || matches!(name, "pyproject.toml" | "requirements.txt" | "setup.py")
                    }
                    "npm" => {
                        matches!(
                            ext,
                            "ts" | "tsx" | "js" | "jsx" | "html" | "css" | "vue" | "svelte"
                        ) || name == "package.json"
                    }
                    _ => false,
                }
            })
        })
        .cloned()
        .collect()
}

/// Build-system detection, first match wins per ecosystem; all steps are
/// fatal (a broken build blocks completion within the repair budget).
pub(crate) fn discover_steps(root: &Path) -> Vec<VerificationStep> {
    let mut steps = Vec::new();
    let dir = root.to_string_lossy().to_string();
    if root.join("Cargo.toml").exists() {
        steps.push(VerificationStep::new(
            "cargo check",
            Command::new("cargo", ["check", "--offline", "--quiet"].map(String::from))
                .in_dir(dir.clone()),
            true,
        ));
    }
    if root.join("tsconfig.json").exists() {
        steps.push(VerificationStep::new(
            "tsc --noEmit",
            Command::new("tsc", ["--noEmit"].map(String::from)).in_dir(dir.clone()),
            true,
        ));
    }
    if root.join("go.mod").exists() {
        steps.push(VerificationStep::new(
            "go vet",
            Command::new("go", ["vet", "./..."].map(String::from)).in_dir(dir.clone()),
            true,
        ));
    }
    if root.join("pom.xml").exists() {
        steps.push(VerificationStep::new(
            "mvn compile",
            Command::new("mvn", ["compile", "-q"].map(String::from)).in_dir(dir.clone()),
            true,
        ));
    }
    if root.read_dir().is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.file_name().to_string_lossy().ends_with(".csproj")
                || e.file_name().to_string_lossy().ends_with(".sln")
        })
    }) {
        steps.push(VerificationStep::new(
            "dotnet build",
            Command::new(
                "dotnet",
                ["build", "--no-restore", "--nologo", "-v", "q"].map(String::from),
            )
            .in_dir(dir.clone()),
            true,
        ));
    }
    if steps.is_empty() && root.join("package.json").exists() {
        steps.push(VerificationStep::new(
            "npm run build",
            Command::new("npm", ["run", "build"].map(String::from)).in_dir(dir.clone()),
            true,
        ));
    }
    if steps.is_empty()
        && (root.join("pyproject.toml").exists()
            || root.join("requirements.txt").exists()
            || root.join("setup.py").exists())
    {
        steps.push(VerificationStep::new(
            "python compileall",
            Command::new("python", ["-m", "compileall", "-q", "."].map(String::from)).in_dir(dir),
            true,
        ));
    }
    steps
}

#[cfg(test)]
#[path = "completion_plan/audit_tests.rs"]
mod audit_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_changes_do_not_trigger_cargo_and_rust_changes_do() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("Cargo.toml"), "[package]").unwrap();
        let plan = discover_verification_plan(tmp.path()).unwrap();
        let select = plan.select_steps.unwrap();
        assert!(select(&["pelican.html".into()], &plan.steps).is_empty());
        assert_eq!(select(&["src/lib.rs".into()], &plan.steps).len(), 1);
        assert_eq!(select(&["Cargo.toml".into()], &plan.steps).len(), 1);
    }

    fn discover_verification_plan(root: &Path) -> Option<VerificationPlan> {
        super::discover_verification_plan(root, Arc::new(deepagent_verification::MockRunner::new()))
    }

    #[test]
    fn build_system_yields_plan_regardless_of_prompt() {
        // Discovery is structural, not prompt-driven: a cargo workspace always
        // yields a cargo-check plan. Whether it RUNS is the loop's fact-based
        // (mutation) decision, tested in the runtime crate.
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("Cargo.toml"), "[package]").unwrap();
        let plan =
            discover_verification_plan(tmp.path()).expect("a cargo workspace must yield a plan");
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].command.program, "cargo");
        assert!(plan.max_attempts >= 1);
    }

    #[test]
    fn workspace_without_build_system_gets_no_plan() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(discover_verification_plan(tmp.path()).is_none());
    }

    #[test]
    fn typescript_workspace_gets_tsc_plan() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("tsconfig.json"), "{}").unwrap();
        let plan = discover_verification_plan(tmp.path()).expect("ts workspace must yield a plan");
        assert_eq!(plan.steps[0].command.program, "tsc");
    }

    #[test]
    fn go_workspace_gets_vet_plan() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("go.mod"), "module example").unwrap();
        let plan = discover_verification_plan(tmp.path()).expect("go workspace must yield a plan");
        assert_eq!(plan.steps[0].command.program, "go");
    }

    #[test]
    fn maven_workspace_gets_compile_plan() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("pom.xml"), "<project/>").unwrap();
        let plan =
            discover_verification_plan(tmp.path()).expect("maven workspace must yield a plan");
        assert_eq!(plan.steps[0].command.program, "mvn");
    }

    #[test]
    fn dotnet_workspace_gets_build_plan() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("App.csproj"), "<Project/>").unwrap();
        let plan =
            discover_verification_plan(tmp.path()).expect("dotnet workspace must yield a plan");
        assert_eq!(plan.steps[0].command.program, "dotnet");
    }

    #[test]
    fn npm_workspace_gets_build_plan_as_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("package.json"),
            r#"{"scripts":{"build":"tsc"}}"#,
        )
        .unwrap();
        let plan = discover_verification_plan(tmp.path()).expect("npm workspace must yield a plan");
        assert_eq!(plan.steps[0].command.program, "npm");
    }
}
