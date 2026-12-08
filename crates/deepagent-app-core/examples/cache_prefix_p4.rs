//! Opt-in multi-turn acceptance through the desktop's ChatService assembly.
//! Copies the live DB read-only; credentials never leave SecretStore. Only
//! numeric receipts and content-free fingerprints are written to stdout.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deepagent_app_core::secret_store::SecretStore;
use deepagent_app_core::{
    data_root, ChatService, HarnessRunOverrides, KeychainStore, SettingsService, SqliteSecretStore,
    KEYCHAIN_SERVICE,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::ReqwestTransport;
use deepagent_persistence::Database;
use deepagent_runtime::{events::ModelAttemptReceipt, RuntimeEvent};
use serde_json::json;

struct ReadOnlyKeychain(KeychainStore);
impl SecretStore for ReadOnlyKeychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.0.get(name)
    }
    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(CoreError::other("acceptance cannot write keychain"))
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(CoreError::other("acceptance cannot delete credentials"))
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Match the existing acceptance runner's 16 MiB stack for the large
    // unoptimized ChatService future; do not alter application runtime policy.
    std::thread::Builder::new()
        .name("p4-acceptance".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .thread_stack_size(16 * 1024 * 1024)
                .build()?
                .block_on(run())
        })?
        .join()
        .map_err(|_| "acceptance runner panicked")?
}

async fn run() -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let argument =
        |prefix: &str| std::env::args().find_map(|arg| arg.strip_prefix(prefix).map(str::to_owned));
    let execute = std::env::args().any(|arg| arg == "--execute");
    let commands = std::env::args().any(|arg| arg == "--commands");
    let turns: usize = argument("--turns=").unwrap_or_else(|| "8".into()).parse()?;
    let groups: usize = argument("--groups=")
        .unwrap_or_else(|| "2".into())
        .parse()?;
    if !(2..=20).contains(&turns) || !(1..=3).contains(&groups) {
        return Err("turns must be 2..20; groups 1..3".into());
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("acceptance.db");
    let live = rusqlite::Connection::open_with_flags(
        data_root::resolve_database_path()?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    live.execute("VACUUM INTO ?1", [path.to_string_lossy().as_ref()])?;
    drop(live);
    {
        let db = Database::open(&path)?;
        match (argument("--provider="), argument("--model=")) {
            (Some(provider), Some(model)) => {
                db.set_harness_chat_model_selection(&provider, &model, None)?;
            }
            (None, None) => {}
            _ => return Err("provider and model must be specified together".into()),
        }
        let selected = db
            .harness_chat_model_selection()?
            .ok_or("no selected model")?;
        let route = deepagent_app_core::harness_model_resolver::resolve_active_model(
            &db,
            &selected.provider_id,
            &selected.model_name,
        )?;
        println!(
            "{}",
            json!({"kind":"configuration","model":route.model_name,"protocol":route.protocol,"execute":execute,"groups":groups,"turns":turns,"commands":commands})
        );
    }
    if !execute {
        return Ok(());
    }
    // Keep host files (memory/artifacts/cache) in the same disposable sandbox.
    // The original data root was used only for the read-only database copy.
    std::env::set_var(data_root::DATA_ROOT_ENV, temp.path());
    for group in 1..=groups {
        let workspace = temp.path().join(format!("workspace-{group}"));
        std::fs::create_dir_all(&workspace)?;
        let mut session = None::<String>;
        let mut measured_prompt = 0u64;
        let mut measured_hit = 0u64;
        let mut all_prompt = 0u64;
        let mut unreported_cache_attempts = 0usize;
        let mut baseline = None::<deepagent_models::cache_diagnostics::CachePrefixDiagnostics>;
        for turn in 1..=turns {
            // Reopen every turn: exercises durable session and diagnostics recovery,
            // rather than accidentally keeping a ModelAgent/cache key alive.
            let db = Arc::new(Database::open(&path)?);
            let transport = Arc::new(ReqwestTransport::new());
            let secrets = Arc::new(SqliteSecretStore::new(
                db.clone(),
                Arc::new(ReadOnlyKeychain(KeychainStore::new(KEYCHAIN_SERVICE))),
            ));
            let settings = Arc::new(SettingsService::new(db.clone(), transport.clone(), secrets));
            let chat = Arc::new(ChatService::new(db, settings, transport, &workspace));
            let captured = Arc::new(Mutex::new(Vec::<ModelAttemptReceipt>::new()));
            let receipts = captured.clone();
            let answer = Arc::new(Mutex::new(String::new()));
            let final_answer = answer.clone();
            let tool_facts = Arc::new(Mutex::new(Vec::new()));
            let tool_events = tool_facts.clone();
            let deny = chat.clone();
            // Equal messages intentionally recur; the production assembler must
            // append by position, never identify snapshots by user text.
            let prompt = if commands {
                match turn {
                    1 => "Synthetic tool acceptance, no subagents, no memory writes. Remember Aurora has a blue label and seven samples. Call bash exactly once using shell powershell and command Write-Output 'P5_SHORT'. Then answer only P4_OK.",
                    2 => "Synthetic output-budget test. Call bash exactly once using shell powershell and command Write-Output ('HEAD' + ('x' * 300000) + 'TAIL'). Do not repeat or read back the huge output. Then answer only blue.",
                    3 => "Synthetic failure-output test. Call bash exactly once using shell powershell and command Write-Error 'P5_EXPECTED_FAILURE'; exit 7 . This failure is intentional; do not retry it or fix anything. Then answer only seven.",
                    4 => "Call bash exactly once with shell powershell and command Write-Output 'P5_FOUR'. Then answer only blue.",
                    5 => "Call bash exactly once with shell powershell and command Write-Output 'P5_FIVE'. Then answer only seven.",
                    6 => "Call bash exactly once with shell powershell and command Write-Output 'P5_SIX'. Then answer only blue.",
                    n if n % 2 == 0 => "Without tools, reply only with the project label color from this conversation.",
                    _ => "Without tools, reply only with the number of samples from this conversation.",
                }
            } else if turn == 1 {
                "This is a synthetic multi-turn cache acceptance conversation. Do not use any tools or subagents, do not inspect files, and do not save memories. Remember: project Aurora has a blue label and exactly seven samples. Answer only P4_OK."
            } else if turn % 2 == 0 {
                "Without tools, reply only with the project label color from this conversation."
            } else {
                "Without tools, reply only with the number of samples from this conversation."
            };
            let result = tokio::time::timeout(
                Duration::from_secs(180),
                chat.run_in_session_with_overrides(
                    prompt,
                    session.as_deref(),
                    None,
                    None,
                    vec![],
                    None,
                    false,
                    None,
                    HarnessRunOverrides {permission_profile:commands.then(|| "full_access".into()),..Default::default()},
                    move |event| match event {
                        RuntimeEvent::ModelAttemptReceipt { receipt, .. } => {
                            receipts.lock().unwrap().push(receipt)
                        }
                        RuntimeEvent::RunCompleted { message, .. } => {
                            *final_answer.lock().unwrap() = message.chars().take(4096).collect();
                        }
                        RuntimeEvent::ToolCompleted {name,ok,output,duration_ms,..} => {
                            tool_events.lock().unwrap().push(json!({"name":name,"ok":ok,"duration_ms":duration_ms,"truncated":output.get("truncated").and_then(serde_json::Value::as_bool).unwrap_or(false),"artifact_published":output.get("artifact_id").is_some()}));
                        }
                        _ => {}
                    },
                    move |request| {
                        let _ = deny.resolve_approval(&request.call_id, false, "cache_acceptance");
                    },
                ),
            )
            .await;
            let succeeded = matches!(&result, Ok(Ok(_)));
            let reply = answer.lock().unwrap().to_lowercase();
            let history_answer_correct = if turn == 1 {
                reply.contains("p4_ok")
            } else if turn % 2 == 0 {
                reply.contains("blue") || reply.contains('蓝')
            } else {
                reply.contains('7') || reply.contains("seven") || reply.contains('七')
            };
            if let Ok(Ok(id)) = &result {
                session = Some(id.clone());
            }
            let receipts = captured.lock().unwrap();
            for receipt in receipts.iter() {
                let evidence = receipt
                    .cache_diagnostics
                    .as_ref()
                    .ok_or("P4 diagnostics missing")?;
                if let Some(old) = &baseline {
                    if old.stable_prefix_fingerprint != evidence.stable_prefix_fingerprint
                        || old.tool_schema_hash != evidence.tool_schema_hash
                        || old.cache_scope_fingerprint != evidence.cache_scope_fingerprint
                    {
                        return Err("unchanged conversation unexpectedly changed stable rules, tool schema, or session cache scope".into());
                    }
                    if evidence.local_change_reason == "no_previous_request" {
                        return Err("durable cache baseline was lost".into());
                    }
                }
                baseline = Some(evidence.clone());
                all_prompt += u64::from(receipt.prompt_tokens.unwrap_or_default());
                if evidence.cache_usage_reported {
                    measured_prompt += u64::from(receipt.prompt_tokens.unwrap_or_default());
                    measured_hit += u64::from(receipt.cache_hit_tokens);
                } else {
                    unreported_cache_attempts += 1;
                }
                println!(
                    "{}",
                    json!({"kind":"attempt","group":group,"turn":turn,"receipt":receipt,
                    "hit_ratio": if evidence.cache_usage_reported { receipt.prompt_tokens.filter(|n| *n > 0).map(|n| f64::from(receipt.cache_hit_tokens)/f64::from(n)) } else { None },
                    "cumulative_hit_ratio": (measured_prompt > 0).then(|| measured_hit as f64 / measured_prompt as f64),
                    "cumulative_hit_ratio_lower_bound": (all_prompt > 0).then(|| measured_hit as f64 / all_prompt as f64),
                    "cache_usage_unreported_attempts": unreported_cache_attempts})
                );
            }
            println!(
                "{}",
                json!({"kind":"turn","group":group,"turn":turn,"succeeded":succeeded,"history_answer_correct":history_answer_correct,"physical_attempts":receipts.len(),"tools":*tool_facts.lock().unwrap()})
            );
            if !succeeded {
                return Err("ChatService turn failed; inspect sanitized attempt receipts".into());
            }
            if receipts.is_empty() {
                return Err("conversation did not dispatch a measured model request".into());
            }
            if !history_answer_correct {
                return Err("conversation history answer did not match synthetic fixture".into());
            }
        }
        println!(
            "{}",
            json!({"kind":"group","group":group,"measured_prompt_tokens":measured_prompt,"measured_cache_hit_tokens":measured_hit,"weighted_hit_ratio":(measured_prompt>0).then(||measured_hit as f64/measured_prompt as f64),
                "all_prompt_tokens":all_prompt,"cache_usage_unreported_attempts":unreported_cache_attempts,
                "weighted_hit_ratio_lower_bound":(all_prompt>0).then(||measured_hit as f64/all_prompt as f64)})
        );
    }
    Ok(())
}
