//! Management APIs must enter the SDK HTTP boundary, without a legacy GET fallback.
use std::sync::{Arc, Mutex};

use deepagent_models::{HttpTransport, ModelDiscovery, WireMode};
use serde_json::json;

#[path = "support/sdk_capture.rs"]
mod sdk_fixture;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod wire;

struct Catalog(Arc<Mutex<Vec<String>>>);
#[async_trait::async_trait]
impl HttpTransport for Catalog {
    fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.0.clone();
        sdk_fixture::routed_response(
            move |request| {
                requests.lock().unwrap().push(request.url().to_string());
                assert_eq!(request.method(), "GET");
                http::Response::builder().status(200).header("content-type", "application/json")
                    .body(json!({"object":"list","data":[{"id":"arbitrary-model","object":"model","created":1,"owned_by":"fixture","context_window":123456,"max_output_tokens":4096,"input_modalities":["text"],"effort":{"supported_levels":["low"],"default_level":"low"}}]}).to_string()).unwrap().into()
            },
            |_| {},
            Default::default(),
        )
    }

    async fn stream(
        &self,
        _: deepagent_models::TransportRequest,
        _: &mut dyn deepagent_models::transport::EventSink,
    ) -> deepagent_core::Result<()> {
        panic!("catalog must use SDK HTTP")
    }
    async fn get_json(&self, _: &str, _: &str) -> deepagent_core::Result<String> {
        panic!("catalog must not use legacy raw JSON GET")
    }
}

#[tokio::test]
async fn discovery_uses_sdk_http_and_preserves_explicit_capabilities() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let models = ModelDiscovery::with_base_url(
        Arc::new(Catalog(requests.clone())),
        "https://catalog.test/deployment/v1",
    )
    .list_models("management-synthetic")
    .await
    .unwrap();
    assert_eq!(
        *requests.lock().unwrap(),
        ["https://catalog.test/deployment/v1/models"]
    );
    assert_eq!(models[0].context_window, Some(123456));
    assert_eq!(models[0].max_output_tokens, Some(4096));
    assert_eq!(
        models[0].effort.as_ref().unwrap().default_level.as_deref(),
        Some("low")
    );
}

#[tokio::test]
async fn p7_sdk_listing_switches_back_to_the_configured_root() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let mut discovery = ModelDiscovery::with_base_url(
        Arc::new(Catalog(requests.clone())),
        "https://catalog.test/prefix/",
    );
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        discovery = discovery
            .with_wire_mode(WireMode::Messages)
            .with_wire_mode(mode);
        discovery.list_models("management-synthetic").await.unwrap();
    }
    assert_eq!(
        *requests.lock().unwrap(),
        ["https://catalog.test/prefix/models"; 2]
    );
}

#[test]
fn messages_discovery_never_changes_root_based_on_provider_domain() {
    let discovery = ModelDiscovery::with_base_url(
        Arc::new(Catalog(Default::default())),
        "https://api.deepseek.com/anthropic",
    )
    .with_wire_mode(WireMode::Messages);
    assert_eq!(
        discovery.models_endpoint(),
        "https://api.deepseek.com/anthropic/v1/models"
    );
}

#[tokio::test]
async fn sdk_files_multipart_metadata_and_delete_use_configured_root() {
    use async_openai::types::{
        files::{CreateFileRequest, FileInput, FilePurpose},
        InputSource,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}/deployment/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for (method, response) in [
            (
                "POST /deployment/v1/files ",
                json!({"id":"opaque-file-1","object":"file","bytes":7,"created_at":1,"filename":"sample.txt","purpose":"user_data"}),
            ),
            (
                "DELETE /deployment/v1/files/opaque-file-1 ",
                json!({"id":"opaque-file-1","object":"file","deleted":true}),
            ),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let (end, length) = loop {
                let mut chunk = [0; 4096];
                let n = socket.read(&mut chunk).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&chunk[..n]);
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = std::str::from_utf8(&bytes[..end]).unwrap();
                    assert!(header.starts_with(method), "{header}");
                    assert!(header
                        .to_ascii_lowercase()
                        .contains("authorization: bearer management-synthetic"));
                    let length = header
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, v)| v.trim().parse::<usize>().unwrap());
                    break (end + 4, length);
                }
            };
            while bytes.len() < end + length {
                let mut chunk = [0; 4096];
                let n = socket.read(&mut chunk).await.unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&chunk[..n]);
            }
            if method.starts_with("POST") {
                let body = String::from_utf8_lossy(&bytes[end..]);
                assert!(body.contains("user_data") && body.contains("PAYLOAD"));
                assert!(
                    !body.contains("expires_after"),
                    "SDK must preserve omitted expiration"
                );
            }
            let body = response.to_string();
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        }
    });
    let runtime = deepagent_models::sdk::SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )
    .unwrap();
    let config =
        deepagent_models::ModelConfig::new(root, "management-synthetic", WireMode::Responses);
    let request = CreateFileRequest {
        file: FileInput {
            source: InputSource::VecU8 {
                filename: "sample.txt".into(),
                vec: b"PAYLOAD".to_vec(),
            },
        },
        purpose: FilePurpose::UserData,
        expires_after: None,
    };
    let file = runtime.create_file(&config, request).await.unwrap();
    assert_eq!(file.id, "opaque-file-1");
    assert_eq!(file.expires_at, None);
    runtime.delete_file(&config, &file.id).await.unwrap();
    server.await.unwrap();
}

fn sdk_runtime() -> deepagent_models::sdk::SdkRuntime {
    deepagent_models::sdk::SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        deepagent_models::TransportTimeouts {
            connect: std::time::Duration::from_secs(1),
            first_byte: std::time::Duration::from_millis(300),
            idle: std::time::Duration::from_millis(300),
            total: std::time::Duration::from_millis(500),
        },
    )
    .unwrap()
}

fn config(base: &str, mode: WireMode) -> deepagent_models::ModelConfig {
    deepagent_models::ModelConfig {
        base_url: base.into(),
        ..deepagent_models::ModelConfig::deepseek("management-synthetic").with_wire_mode(mode)
    }
}

#[tokio::test]
async fn management_sdk_errors_preserve_safe_metadata_without_retrying() {
    for mode in [WireMode::Responses, WireMode::Messages] {
        let mut reply = wire::Reply::json(
            401,
            json!({"error":{"type":"authentication_error","code":"authentication_error","message":"invalid management-synthetic"}}),
        );
        reply
            .headers
            .push(("x-request-id".into(), "management-request".into()));
        let fixture = wire::Fixture::start(reply).await;
        let error = sdk_runtime()
            .list_models(&config(&fixture.url, mode))
            .await
            .unwrap_err();
        assert!(!error.to_string().contains("management-synthetic"));
        assert!(
            matches!(error,deepagent_core::CoreError::Provider{status:Some(401),request_id:Some(id),..} if id=="management-request")
        );
        assert_eq!(fixture.requests().len(), 1);
    }
}

#[tokio::test]
async fn messages_sdk_owns_native_model_listing_and_file_upload_metadata() {
    let fixture=wire::Fixture::start(wire::Reply::json(200,json!({"data":[{"id":"opaque-model","type":"model","display_name":"Example","created_at":"2026-01-01T00:00:00Z","context_window":123456,"max_output_tokens":4096,"input_modalities":["text"],"effort":{"supported_levels":["low"],"default_level":"low"}}],"has_more":false}))).await;
    let models = sdk_runtime()
        .list_models(&config(&fixture.url, WireMode::Messages))
        .await
        .unwrap();
    assert_eq!(models[0].id, "opaque-model");
    assert_eq!(models[0].context_window, Some(123456));
    assert_eq!(models[0].max_output_tokens, Some(4096));
    assert_eq!(models[0].input_modalities, Some(vec!["text".into()]));
    assert_eq!(
        models[0].effort.as_ref().unwrap().default_level.as_deref(),
        Some("low")
    );
    let request = fixture.requests().remove(0);
    assert!(request.line.starts_with("GET /v1/models"));
    assert_eq!(
        request.headers.get("x-api-key").map(String::as_str),
        Some("management-synthetic")
    );
    assert!(request.headers.contains_key("anthropic-version"));
    let fixture=wire::Fixture::start(wire::Reply::json(200,json!({"id":"opaque-native-file","type":"file","created_at":"2026-01-01T00:00:00Z","filename":"sample.txt","mime_type":"text/plain","size_bytes":7}))).await;
    let uploaded = sdk_runtime()
        .upload_message_file(
            &config(&fixture.url, WireMode::Messages),
            anthropic_sdk::resources::beta::files::FileUploadParams::new(
                anthropic_sdk::Uploadable::from_bytes_with_mime(
                    b"PAYLOAD".to_vec(),
                    "sample.txt",
                    "text/plain",
                ),
            ),
        )
        .await
        .unwrap();
    assert_eq!(uploaded.id, "opaque-native-file");
    let request = fixture.requests().remove(0);
    assert!(request.line.starts_with("POST /v1/files "));
    let body = String::from_utf8_lossy(&request.body);
    assert!(body.contains("text/plain") && body.contains("PAYLOAD"));
}

#[tokio::test]
async fn messages_listing_falls_back_to_openai_compatible_registry_shape() {
    let fixture = wire::Fixture::start_routed(|request| {
        assert!(request.line.starts_with("GET /v1/models "));
        wire::Reply::json(
            200,
            json!({
                "data":[{
                    "id":"gpt-6.3-astra",
                    "object":"model",
                    "created":0,
                    "description":"configured upstream",
                    "capabilities":["completion","tools","vision","thinking"],
                    "context_length":272000
                }]
            }),
        )
    })
    .await;

    let models = sdk_runtime()
        .list_models(&config(&fixture.url, WireMode::Messages))
        .await
        .unwrap();

    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "gpt-6.3-astra");
    let requests = fixture.requests();
    assert_eq!(
        requests.len(),
        2,
        "native decode must be retried generically"
    );
    assert!(requests[0].headers.contains_key("x-api-key"));
    assert!(requests[1].headers.contains_key("authorization"));
}

#[tokio::test]
async fn management_refuses_redirects_and_unsafe_references_without_credential_leak() {
    for mode in [WireMode::Responses, WireMode::Messages] {
        let target = wire::Fixture::start(wire::Reply::json(200, json!({"data":[]}))).await;
        let mut redirect = wire::Reply::json(307, json!({}));
        redirect
            .headers
            .push(("location".into(), format!("{}/capture", target.url)));
        let origin = wire::Fixture::start(redirect).await;
        assert!(sdk_runtime()
            .list_models(&config(&origin.url, mode))
            .await
            .is_err());
        assert_eq!(origin.requests().len(), 1);
        assert!(target.requests().is_empty());
        for id in ["../models", "id?key=secret", "id/path", ""] {
            assert!(sdk_runtime()
                .delete_file(&config(&target.url, mode), id)
                .await
                .is_err());
        }
        assert!(target.requests().is_empty());
    }
}

#[tokio::test]
async fn sdk_files_deadline_and_cancellation_drop_the_actual_http_future() {
    use async_openai::types::{
        files::{CreateFileRequest, FileInput, FilePurpose},
        InputSource,
    };
    for cancelled in [false, true] {
        let mut reply = wire::Reply::json(200, json!({}));
        reply.header_delay = std::time::Duration::from_secs(3);
        let fixture = wire::Fixture::start(reply).await;
        let runtime = sdk_runtime();
        let config = config(&fixture.url, WireMode::Responses);
        let mut upload = Box::pin(runtime.create_file(
            &config,
            CreateFileRequest {
                file: FileInput {
                    source: InputSource::VecU8 {
                        filename: "sample.txt".into(),
                        vec: b"PAYLOAD".to_vec(),
                    },
                },
                purpose: FilePurpose::UserData,
                expires_after: None,
            },
        ));
        tokio::select! { result=&mut upload => panic!("fixture must receive SDK upload before it settles: {result:?}"),
        _=tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while fixture.requests().is_empty() {tokio::task::yield_now().await;}
        })=>{} }
        if cancelled {
            drop(upload);
        } else {
            let error = upload.await.unwrap_err();
            assert!(matches!(
                &error,
                deepagent_core::error::CoreError::Provider { code: Some(code), .. }
                    if code == "total_timeout"
            ));
            assert_eq!(
                deepagent_models::classify_model_error(&error),
                deepagent_models::ModelFailureKind::TotalTimeout
            );
        }
        assert_eq!(fixture.requests().len(), 1);
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn p35_discovery_keeps_declared_counter_for_each_count_protocol() {
    for mode in [WireMode::Messages, WireMode::Responses] {
        let fixture = wire::Fixture::start(wire::Reply::json(200,json!({
            "data":[{"id":"opaque","type":"model","display_name":"Example",
            "created_at":"2026-01-01T00:00:00Z","deepagent_metering":{"remote_input_count":true}}],
            "has_more":false
        }))).await;
        let models = sdk_runtime()
            .list_models(&config(&fixture.url, mode))
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(models[0].deepagent_metering).unwrap()["remote_input_count"],
            true,
            "{mode:?}"
        );
    }
}

#[tokio::test]
async fn p5_catalog_honors_tool_denial_and_protocol_limits() {
    for mode in [
        WireMode::Messages,
        WireMode::Responses,
        WireMode::ChatCompletions,
    ] {
        let fixture = wire::Fixture::start(wire::Reply::json(
            200,
            json!({
                "data":[{"id":"opaque","type":"model","display_name":"Example",
                "created_at":"2026-01-01T00:00:00Z","supports_tools":false,
                "tool_protocol":{"messages_tool_reference":true,"max_total_bytes":8192}}],
                "has_more":false
            }),
        ))
        .await;
        let models = sdk_runtime()
            .list_models(&config(&fixture.url, mode))
            .await
            .unwrap();
        let cap = deepagent_models::ModelCapabilityResolver::new().resolve_model(&models[0]);
        assert_eq!(
            cap.tool_protocol.and_then(|policy| policy.max_total_bytes),
            Some(8192),
            "{mode:?}"
        );
        assert!(!cap.supports_tools, "{mode:?}");
    }
}

#[tokio::test]
async fn p5_upload_rejects_unusable_reference_before_returning_it_to_caller() {
    use async_openai::types::{
        files::{CreateFileRequest, FileInput, FilePurpose},
        InputSource,
    };
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        let reply = if mode == WireMode::Messages {
            json!({"id":"bad/id","type":"file","created_at":"2026-01-01T00:00:00Z","filename":"sample.txt","mime_type":"text/plain","size_bytes":7})
        } else {
            json!({"id":"bad/id","object":"file","bytes":7,"created_at":1,"filename":"sample.txt","purpose":"user_data"})
        };
        let fixture = wire::Fixture::start(wire::Reply::json(200, reply)).await;
        let cfg = config(&fixture.url, mode);
        let runtime = sdk_runtime();
        let error = if mode == WireMode::Messages {
            runtime
                .upload_message_file(
                    &cfg,
                    anthropic_sdk::resources::beta::files::FileUploadParams::new(
                        anthropic_sdk::Uploadable::from_bytes_with_mime(
                            b"PAYLOAD".to_vec(),
                            "sample.txt",
                            "text/plain",
                        ),
                    ),
                )
                .await
                .unwrap_err()
        } else {
            runtime
                .create_file(
                    &cfg,
                    CreateFileRequest {
                        file: FileInput {
                            source: InputSource::VecU8 {
                                filename: "sample.txt".into(),
                                vec: b"PAYLOAD".to_vec(),
                            },
                        },
                        purpose: FilePurpose::UserData,
                        expires_after: None,
                    },
                )
                .await
                .unwrap_err()
        };
        assert!(error
            .to_string()
            .contains("invalid provider file reference"));
        assert!(!error.to_string().contains("bad/id"));
        assert_eq!(fixture.requests().len(), 1);
    }
}
