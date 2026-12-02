use deepagent_app_core::lsp_service::{LspServerConfig, LspService};
use deepagent_builtins::{lsp_tools::LspTool, WorkspaceRoot};
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::json;
use std::{sync::Arc, time::Duration};

fn fixture(stall: bool) -> (tempfile::TempDir, LspTool) {
    fixture_mode(if stall { "stall" } else { "normal" })
}
fn fixture_mode(mode: &str) -> (tempfile::TempDir, LspTool) {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("lsp-fixture.cjs");
    std::fs::write(&script,r#"
const fs=require('node:fs');let buffer=Buffer.alloc(0),ready=false,opened=false;
const children=process.platform==='win32'?[require('node:child_process').spawn(process.execPath,['-e','setInterval(()=>{},1000)'],{stdio:'ignore'}).pid]:[];
fs.writeFileSync('owned-pids',JSON.stringify([process.pid,...children]));
const reply=(id,result)=>{const body=JSON.stringify({jsonrpc:'2.0',id,result});process.stdout.write('Content-Length: '+Buffer.byteLength(body)+'\r\n\r\n'+body);};
process.stdin.on('data',data=>{buffer=Buffer.concat([buffer,data]);while(true){const end=buffer.indexOf('\r\n\r\n');if(end<0)return;const size=Number(/Content-Length: (\d+)/i.exec(buffer.subarray(0,end).toString())[1]);if(buffer.length<end+4+size)return;const req=JSON.parse(buffer.subarray(end+4,end+4+size));buffer=buffer.subarray(end+4+size);
 fs.appendFileSync('observed-methods',req.method+'\n');
 if(req.method==='initialize')reply(req.id,{capabilities:{hoverProvider:true,definitionProvider:true,referencesProvider:true,implementationProvider:true,workspaceSymbolProvider:true,documentSymbolProvider:true,textDocumentSync:1}});
 else if(req.method==='initialized')ready=true;
 else if(req.method==='textDocument/didOpen'){if(!ready)throw Error('not initialized');opened=true;}
 else if(req.method==='textDocument/hover'){if(!opened)throw Error('document not open');if(process.argv[2]==='oversize')process.stdout.write('Content-Length: 1073741824\r\n\r\n');else if(process.argv[2]!=='stall')reply(req.id,{contents:{kind:'plaintext',value:'fixture documentation'}});}
 else if(['textDocument/definition','textDocument/references','textDocument/implementation','textDocument/documentSymbol','workspace/symbol'].includes(req.method)){if(!opened)throw Error('document not open');if(req.method==='textDocument/references'&&req.params.context.includeDeclaration!==true)throw Error('missing reference context');reply(req.id,[]);}
 else if(req.method==='shutdown')reply(req.id,null);
 else if(req.method==='exit')process.exit(0);
}});
"#).unwrap();
    std::fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();
    let program = std::env::var("DEEPAGENT_MCP_FIXTURE_NODE").unwrap_or_else(|_| "node".into());
    let config: LspServerConfig = serde_json::from_value(
        json!({"command":program,"args":[script,mode],"extensionToLanguage":{".rs":"rust"}}),
    )
    .unwrap();
    let service = LspService::new(
        dir.path(),
        [("fixture".into(), config)].into_iter().collect(),
        None,
    )
    .unwrap();
    let tool = LspTool::new(WorkspaceRoot::new(dir.path()), Arc::new(service));
    (dir, tool)
}

#[tokio::test]
async fn sdk_lsp_initializes_opens_queries_and_gracefully_shuts_down() {
    let (dir, tool) = fixture(false);
    let output = tool
        .invoke_with_context(
            json!({"operation":"hover","path":"main.rs","line":1,"character":4}),
            ToolExecutionContext::default().with_timeout(Duration::from_secs(5)),
        )
        .await
        .unwrap();
    assert_eq!(
        output.value["result"]["contents"]["value"],
        "fixture documentation"
    );
    let observed = std::fs::read_to_string(dir.path().join("observed-methods")).unwrap();
    for method in [
        "initialize",
        "initialized",
        "textDocument/didOpen",
        "textDocument/hover",
        "shutdown",
        "exit",
    ] {
        assert!(
            observed.lines().any(|line| line == method),
            "missing {method}: {observed}"
        );
    }
    assert_owned_processes_exited(dir.path());
}

#[tokio::test]
async fn lsp_deadline_and_cancellation_reap_a_stalled_query() {
    for cancel in [false, true] {
        let (dir, tool) = fixture(true);
        let token = tokio_util::sync::CancellationToken::new();
        let copy = token.clone();
        let context =
            ToolExecutionContext::from_token(token).with_timeout(Duration::from_millis(500));
        let task = tokio::spawn(async move {
            tool.invoke_with_context(
                json!({"operation":"hover","path":"main.rs","line":1,"character":4}),
                context,
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(3), async {
            while !std::fs::read_to_string(dir.path().join("observed-methods"))
                .unwrap_or_default()
                .contains("textDocument/hover")
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        if cancel {
            copy.cancel();
        }
        assert!(tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert_owned_processes_exited(dir.path());
    }
}

#[tokio::test]
async fn excessive_content_length_fails_before_allocating_and_releases_owned_tree() {
    let (dir, tool) = fixture_mode("oversize");
    let error = tool
        .invoke_with_context(
            json!({"operation":"hover","path":"main.rs","line":1,"character":4}),
            ToolExecutionContext::default().with_timeout(Duration::from_secs(3)),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Content-Length"), "{error}");
    assert_owned_processes_exited(dir.path());
}

#[tokio::test]
async fn every_supported_query_uses_its_typed_method_and_releases_the_server() {
    let (dir, tool) = fixture(false);
    for (operation, method) in [
        ("definition", "textDocument/definition"),
        ("references", "textDocument/references"),
        ("implementation", "textDocument/implementation"),
        ("document_symbols", "textDocument/documentSymbol"),
        ("workspace_symbols", "workspace/symbol"),
    ] {
        let output=tool.invoke_with_context(json!({"operation":operation,"path":"main.rs","line":1,"character":4,"query":"main"}),ToolExecutionContext::default().with_timeout(Duration::from_secs(5))).await.unwrap();
        assert_eq!(output.value["result"], json!([]));
        assert!(std::fs::read_to_string(dir.path().join("observed-methods"))
            .unwrap()
            .lines()
            .any(|line| line == method));
        assert_owned_processes_exited(dir.path());
    }
}

#[cfg(windows)]
fn assert_owned_processes_exited(root: &std::path::Path) {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    let pids: Vec<u32> =
        serde_json::from_slice(&std::fs::read(root.join("owned-pids")).unwrap()).unwrap();
    assert_eq!(
        pids.len(),
        2,
        "test must exercise a descendant as well as the server"
    );
    for pid in pids {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if !handle.is_null() {
            let state = unsafe { WaitForSingleObject(handle, 0) };
            unsafe { CloseHandle(handle) };
            assert_eq!(
                state, WAIT_OBJECT_0,
                "owned LSP fixture {pid} is still alive"
            );
        } else {
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(87),
                "only an already-removed PID may be missing"
            );
        }
    }
}
#[cfg(not(windows))]
fn assert_owned_processes_exited(_root: &std::path::Path) {}

#[tokio::test]
#[ignore = "requires DEEPAGENT_TEST_RUST_ANALYZER pointing to a verified executable"]
async fn real_rust_analyzer_returns_document_symbols() {
    let program = std::env::var("DEEPAGENT_TEST_RUST_ANALYZER")
        .expect("set explicit verified language-server path");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname=\"lsp_acceptance_fixture\"\nversion=\"0.1.0\"\nedition=\"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn greet(name: &str) -> String { format!(\"Hello {name}\") }\n",
    )
    .unwrap();
    let config =
        serde_json::from_value(json!({"command":program,"extensionToLanguage":{".rs":"rust"}}))
            .unwrap();
    let service = LspService::new(
        dir.path(),
        [("rust".into(), config)].into_iter().collect(),
        None,
    )
    .unwrap();
    let tool = LspTool::new(WorkspaceRoot::new(dir.path()), Arc::new(service));
    let result = tool
        .invoke_with_context(
            json!({"operation":"document_symbols","path":"src/lib.rs"}),
            ToolExecutionContext::default().with_timeout(Duration::from_secs(45)),
        )
        .await
        .unwrap();
    assert!(result.ok, "{result:?}");
    assert!(
        result.value["result"].to_string().contains("greet"),
        "actual server must analyze the source: {result:?}"
    );
}
