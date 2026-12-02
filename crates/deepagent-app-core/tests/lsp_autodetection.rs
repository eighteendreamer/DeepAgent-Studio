use deepagent_app_core::{
    lsp_service::LspService,
    runtime_service::{language_servers::LanguageServer, RuntimeService, UnavailableDownloader},
    RuntimeBroker,
};
use deepagent_builtins::{lsp_tools::LspTool, WorkspaceRoot};
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::json;
use std::{collections::BTreeSet, sync::Arc, time::Duration};

#[tokio::test]
async fn automatic_language_selection_is_lazy_and_missing_packages_report_the_resource_id() {
    let dir = tempfile::tempdir().unwrap();
    let resources = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.py"), "def greet():\n    return 1\n").unwrap();
    let runtime = Arc::new(RuntimeBroker::new(Arc::new(RuntimeService::with_registry(
        &[resources.path().to_owned()],
        Arc::new(UnavailableDownloader),
        vec![],
    ))));
    let backend = LspService::new(dir.path(), Default::default(), Some(runtime))
        .unwrap()
        .with_auto_detection(BTreeSet::from([LanguageServer::Python]));
    let tool = LspTool::new(WorkspaceRoot::new(dir.path()), Arc::new(backend));
    assert!(
        std::fs::read_dir(resources.path())
            .unwrap()
            .next()
            .is_none(),
        "preparation cannot download, probe or start servers"
    );
    let error = tool
        .invoke_with_context(
            json!({"operation":"document_symbols","path":"main.py"}),
            ToolExecutionContext::default().with_timeout(Duration::from_secs(5)),
        )
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("lsp-python"),
        "missing package must identify the settings resource: {error}"
    );
}

struct CachedDistribution(std::path::PathBuf);
#[async_trait::async_trait]
impl deepagent_app_core::runtime_service::Downloader for CachedDistribution {
    async fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        cancel: &tokio_util::sync::CancellationToken,
        progress: &deepagent_app_core::runtime_service::ProgressFn,
    ) -> deepagent_core::Result<()> {
        if cancel.is_cancelled() {
            return Err(deepagent_core::CoreError::other("cancelled"));
        }
        let name = if url.contains("typescript-language-server-") {
            "ts.tgz"
        } else if url.contains("/typescript-") {
            "typescript.tgz"
        } else if url.contains("pyright-") {
            "pyright.tgz"
        } else if url.contains("rust-analyzer-") {
            "rust-analyzer.zip"
        } else if url.contains("jdt-language-server-") {
            "jdtls.tar.gz"
        } else if url.contains("OpenJDK25U-") {
            "jdk25.zip"
        } else {
            return Err(deepagent_core::CoreError::invalid(
                "unexpected distribution URL",
            ));
        };
        let size = std::fs::copy(self.0.join(name), dest)
            .map_err(|e| deepagent_core::CoreError::other(e.to_string()))?;
        progress(size, Some(size));
        Ok(())
    }
}

#[tokio::test]
#[ignore = "requires verified release archives in DEEPAGENT_LSP_DISTRIBUTIONS and usable Node on PATH"]
async fn managed_four_language_releases_install_and_return_real_document_symbols_without_json_configuration(
) {
    let cache = std::path::PathBuf::from(
        std::env::var("DEEPAGENT_LSP_DISTRIBUTIONS").expect("explicit verified release cache"),
    );
    let resources = tempfile::tempdir().unwrap();
    let service = Arc::new(
        RuntimeService::new(
            &[resources.path().join("runtimes")],
            Arc::new(CachedDistribution(cache)),
        )
        .with_state_root(resources.path()),
    );
    for id in [
        "lsp-rust",
        "lsp-typescript",
        "lsp-python",
        "lsp-java",
        "jdk-25",
    ] {
        let status = service.install(id, Arc::new(|_, _| {})).await.unwrap();
        assert!(status.installed, "{id}");
    }
    let runtime = Arc::new(RuntimeBroker::new(service.clone()));
    for (file, source, symbol, kind) in [
        (
            "lib.rs",
            "pub fn rust_greet() -> i32 { 42 }\n",
            "rust_greet",
            LanguageServer::Rust,
        ),
        (
            "main.ts",
            "export function tsGreet(): number { return 42; }\n",
            "tsGreet",
            LanguageServer::TypeScript,
        ),
        (
            "main.py",
            "def py_greet():\n    return 42\n",
            "py_greet",
            LanguageServer::Python,
        ),
        (
            "Main.java",
            "public class Main { public static int javaGreet() { return 42; } }\n",
            "javaGreet",
            LanguageServer::Java,
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join(file), source).unwrap();
        let backend = LspService::new(project.path(), Default::default(), Some(runtime.clone()))
            .unwrap()
            .with_auto_detection(BTreeSet::from([kind]));
        let tool = LspTool::new(WorkspaceRoot::new(project.path()), Arc::new(backend));
        let start = std::time::Instant::now();
        let result = tool
            .invoke_with_context(
                json!({"operation":"document_symbols","path":file}),
                ToolExecutionContext::default().with_timeout(Duration::from_secs(90)),
            )
            .await
            .unwrap();
        assert!(
            result.value["result"].to_string().contains(symbol),
            "{kind:?}: {result:?}"
        );
        println!("{kind:?}: real symbols in {:?}", start.elapsed());
    }
    assert!(!resources
        .path()
        .join("runtimes/language-servers/rust/rust_analyzer.pdb")
        .exists());
    let entries = deepagent_app_core::install_ledger::LedgerStore::open(
        &deepagent_app_core::data_root::UserPaths::under(resources.path()),
    )
    .entries()
    .unwrap();
    assert_eq!(
        entries
            .iter()
            .filter(|e| e.kind == deepagent_app_core::install_ledger::InstallKind::Runtime)
            .count(),
        5
    );
}
