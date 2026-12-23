//! Explicit release acceptance. Never authenticates or sends session/prompt.
use super::*;
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::{schema::*, ConnectionTo};
use agent_client_protocol::{Agent, Client, ErrorCode};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::BufReader;

#[derive(Deserialize)]
struct Release {
    cli_id: String,
    program: PathBuf,
    prefix: Vec<String>,
}

#[tokio::test]
#[ignore = "requires explicitly downloaded official releases; version/initialize/session-new only, no model prompts"]
async fn official_acp_releases_initialize_through_the_production_transport_and_sdk() {
    let root = PathBuf::from(
        std::env::var_os("DEEPAGENT_ACP_RELEASE_ROOT")
            .expect("set DEEPAGENT_ACP_RELEASE_ROOT to the reviewed release acceptance directory"),
    );
    let releases: Vec<Release> =
        serde_json::from_slice(&std::fs::read(root.join("release-launch.json")).unwrap()).unwrap();
    assert_eq!(releases.len(), 5);
    let cwd = root.join("sdk-workspace");
    std::fs::create_dir_all(&cwd).unwrap();
    let mut evidence = Vec::new();
    for release in releases {
        let (protocol, args) = crate::agent_cli::launch::recipe(&release.cli_id).unwrap();
        assert!(protocol == crate::agent_cli::launch::CliProtocol::Acp);
        assert!(release.program.is_absolute() && release.program.is_file());
        let runtime = crate::RuntimeBroker::new(Arc::new(crate::RuntimeService::new(
            &[],
            Arc::new(crate::UnavailableDownloader),
        )));
        let mut command = tokio::process::Command::new(&release.program);
        command
            .args(release.prefix)
            .args(args)
            .current_dir(&cwd)
            .envs(runtime.build_process_environment(Some(&cwd)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, job) =
            deepagent_mcp::transports::stdio::ProcessJob::spawn(&mut command).unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let drain =
            tokio::spawn(async move { tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await });
        let transport = lines::acp_transport(
            BufReader::new(child.stdout.take().unwrap()),
            child.stdin.take().unwrap(),
        );
        let observed = Arc::new(std::sync::Mutex::new(None));
        let result_writer = observed.clone();
        let session_cwd = cwd.clone();
        let result = tokio::time::timeout(
            Duration::from_secs(45),
            Client
                .v1()
                .connect_with(transport, async move |connection: ConnectionTo<Agent>| {
                    let init = connection
                        .send_request(
                            InitializeRequest::new(ProtocolVersion::V1)
                                .client_capabilities(ClientCapabilities::new()),
                        )
                        .block_task()
                        .await?;
                    assert_eq!(init.protocol_version, ProtocolVersion::V1);
                    let created = connection
                        .send_request(NewSessionRequest::new(session_cwd))
                        .block_task()
                        .await;
                    let session = match created {
                        Ok(created) => {
                            assert!(!created.session_id.0.is_empty());
                            json!({"created": true, "configOptions": created.config_options})
                        }
                        Err(error) if error.code == ErrorCode::AUTH_REQUIRED => {
                            json!({"created": false,"authRequired": true})
                        }
                        Err(error) => return Err(error),
                    };
                    *result_writer.lock().unwrap() = Some(json!({
                        "protocolVersion": init.protocol_version,
                        "agentInfo": init.agent_info,
                        "agentCapabilities": init.agent_capabilities,
                        "session": session, "promptSent": false,
                    }));
                    Ok(())
                }),
        )
        .await;
        job.shutdown().await.unwrap();
        child.wait().await.unwrap();
        drain.await.unwrap().unwrap();
        result
            .expect("official CLI handshake deadline")
            .unwrap_or_else(|error| {
                panic!("{} official SDK handshake failed: {error}", release.cli_id)
            });
        let result = observed.lock().unwrap().take().unwrap();
        eprintln!(
            "{}: ACP v1, auth_required={}, no prompt",
            release.cli_id,
            result["session"]["authRequired"].as_bool().unwrap_or(false)
        );
        evidence.push(json!({"cli":release.cli_id,"result":result}));
    }
    std::fs::write(
        root.join("sdk-handshake-results.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}
