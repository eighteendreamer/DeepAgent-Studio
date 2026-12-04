//! Bounded acceptance of the real Office service, plugin projection and tool runtime.
//! Model discovery is offline; no user configuration or files are modified.
#[path = "support/model_registry.rs"]
mod registry_fixture;

use std::path::Path;
use std::sync::{Arc, Mutex};

use deepagent_app_core::runtime_service::{RuntimeService, UnavailableDownloader};
use deepagent_app_core::{
    ChatService, FilePreviewService, MemorySecretStore, OfficeService, PluginRoots, PluginService,
    SettingsService,
};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::{run_store::RunStore, Database};
use deepagent_runtime::workflow::{NodeExecutionStatus, WorkflowRequest};
use deepagent_runtime::RuntimeEvent;
use serde_json::json;

#[tokio::test]
async fn office_documents_roundtrip_and_disabled_plugin_boundary() {
    let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/office-agent-acceptance");
    std::fs::create_dir_all(&output).unwrap();
    let root = tempfile::tempdir_in(&output).unwrap();
    let runtime = Arc::new(RuntimeService::with_registry(
        &[root.path().join("runtimes")],
        Arc::new(UnavailableDownloader),
        vec![],
    ));
    let office = Arc::new(OfficeService::new(runtime));
    assert_eq!(office.tier(), "C");
    let docx = root.path().join("report.docx");
    office
        .create_docx_from_markdown(
            "# Office 验收\n\n## 摘要\n\n中文内容 & <标记>\n\n- 第一项\n- 第二项",
            None,
            docx.to_str().unwrap(),
        )
        .unwrap();
    let docx_text = office.read_text(docx.to_str().unwrap()).unwrap();
    for text in ["Office 验收", "中文内容 & <标记>", "第一项", "第二项"] {
        assert!(docx_text.contains(text), "missing {text}");
    }
    let xlsx = root.path().join("data.xlsx");
    office
        .create_xlsx(
            &[
                (
                    "销售".into(),
                    vec![
                        vec!["产品".into(), "数量".into()],
                        vec!["测试产品".into(), "42".into()],
                    ],
                ),
                ("备注".into(), vec![vec!["中文 & <文本>".into()]]),
            ],
            xlsx.to_str().unwrap(),
        )
        .unwrap();
    let xlsx_text = office.read_text(xlsx.to_str().unwrap()).unwrap();
    for text in ["销售", "测试产品", "42", "备注", "中文 & <文本>"] {
        assert!(xlsx_text.contains(text), "missing {text}");
    }
    assert_eq!(
        FilePreviewService::new()
            .extract_text(docx.to_str().unwrap())
            .unwrap()
            .metadata
            .kind,
        "docx"
    );
    assert_eq!(
        FilePreviewService::new()
            .extract_text(xlsx.to_str().unwrap())
            .unwrap()
            .sheets
            .unwrap()
            .len(),
        2
    );
    assert!(office
        .read_text(root.path().join("missing.docx").to_str().unwrap())
        .is_err());
    assert!(office
        .convert_via_libreoffice(docx.to_str().unwrap(), "pdf", root.path().to_str().unwrap())
        .unwrap_err()
        .to_string()
        .contains("not installed"));

    // Exercise the production preview cap instead of claiming arbitrary-size reads are complete.
    let large = root.path().join("rows.xlsx");
    office
        .create_xlsx(
            &[(
                "Rows".into(),
                (0..205).map(|i| vec![format!("row-{i:03}")]).collect(),
            )],
            large.to_str().unwrap(),
        )
        .unwrap();
    let preview = FilePreviewService::new()
        .extract_text(large.to_str().unwrap())
        .unwrap();
    assert_eq!(preview.sheets.as_ref().unwrap()[0].rows.len(), 200);
    assert!(!office
        .read_text(large.to_str().unwrap())
        .unwrap()
        .contains("row-204"));

    // Minimal fixed, non-sensitive PDF with an explicit cross-reference table.
    let pdf_path = root.path().join("sample.pdf");
    let stream = "BT /F1 12 Tf 72 720 Td (Office PDF acceptance) Tj ET";
    let objects = ["<< /Type /Catalog /Pages 2 0 R >>".into(), "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".into(), "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(), format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len())];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = vec![];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    ));
    std::fs::write(&pdf_path, pdf).unwrap();
    assert!(office
        .read_text(pdf_path.to_str().unwrap())
        .unwrap()
        .contains("Office PDF acceptance"));
    let pdf_fallback = office
        .render_pdf_pages(pdf_path.to_str().unwrap(), root.path().to_str().unwrap(), 1)
        .unwrap();
    assert!(!pdf_fallback.rendered);
    assert!(pdf_fallback.text.unwrap().contains("Office PDF acceptance"));

    let plugins = Arc::new(PluginService::new(
        PluginRoots {
            session: vec![],
            builtin: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/desktop/src-tauri/resources/plugins"),
            workspace: None,
            personal: root.path().join("personal"),
        },
        root.path().join("state"),
    ));
    for plugin in plugins.list_summaries().unwrap() {
        plugins.set_enabled(&plugin.id, false).unwrap();
    }
    plugins.set_enabled("office-agent@builtin", true).unwrap();
    assert!(plugins
        .list_apps()
        .unwrap()
        .iter()
        .any(|app| app.plugin_id == "office-agent@builtin"));
    assert!(plugins
        .list_output_styles()
        .unwrap()
        .iter()
        .any(|style| style.plugin_id == "office-agent@builtin"));
    plugins.set_enabled("office-agent@builtin", false).unwrap();
    assert!(!plugins
        .list_apps()
        .unwrap()
        .iter()
        .any(|app| app.plugin_id == "office-agent@builtin"));
    assert!(!plugins
        .list_output_styles()
        .unwrap()
        .iter()
        .any(|style| style.plugin_id == "office-agent@builtin"));

    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    registry_fixture::configure(&settings, "sk-audit-placeholder")
        .await
        .unwrap();
    let chat = ChatService::new(
        db.clone(),
        settings,
        Arc::new(MockTransport::default()),
        root.path(),
    )
    .with_office(office)
    .with_plugins(plugins);
    let session = chat.create_session(None).unwrap();
    let workflow: WorkflowRequest = serde_json::from_value(json!({"definition":{"version":1,"nodes":[{"id":"start","kind":"start"},{"id":"read","kind":"tool","config":{"toolName":"office_read","toolArguments":{"path":docx}}},{"id":"end","kind":"end"}],"edges":[{"id":"a","source":"start","target":"read"},{"id":"b","source":"read","target":"end"}]}})).unwrap();
    let events = Arc::new(Mutex::new(vec![]));
    let captured = events.clone();
    chat.run_workflow(
        workflow,
        "office-disabled-audit".into(),
        session,
        move |event| {
            if let RuntimeEvent::WorkflowNode { event } = event {
                captured.lock().unwrap().push(event);
            }
        },
        |_| panic!("readonly office read should not require approval"),
    )
    .await
    .unwrap();
    let events = events.lock().unwrap();
    let read = events
        .iter()
        .find(|event| event.node_id == "read" && event.status.is_terminal())
        .unwrap();
    assert_eq!(
        read.status,
        NodeExecutionStatus::Completed,
        "{:?}",
        read.outputs
    );
    assert!(read
        .outputs
        .as_ref()
        .unwrap()
        .to_string()
        .contains("Office 验收"));
    assert_eq!(
        RunStore::new(&db)
            .get("office-disabled-audit")
            .unwrap()
            .unwrap()
            .terminal_kind
            .as_deref(),
        Some("succeeded")
    );
    std::fs::copy(docx, output.join("report.docx")).unwrap();
    std::fs::copy(xlsx, output.join("data.xlsx")).unwrap();
    for name in ["report.docx", "data.xlsx"] {
        let preview = FilePreviewService::new()
            .extract_text(output.join(name).to_str().unwrap())
            .unwrap();
        std::fs::write(
            output.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&preview).unwrap(),
        )
        .unwrap();
    }
    std::fs::write(output.join("result.json"), serde_json::to_vec_pretty(&json!({"docx_roundtrip":true,"xlsx_two_sheets":true,"pdf_read_and_text_fallback":true,"preview_row_cap":200,"top_level_truncated":preview.truncated,"sheet_truncated":preview.sheets.unwrap()[0].truncated,"disabled_plugin_hides_app":true,"disabled_plugin_hides_style":true,"disabled_plugin_still_allows_office_read":true,"external_runtime":"not used","real_model_request":false})).unwrap()).unwrap();
}
