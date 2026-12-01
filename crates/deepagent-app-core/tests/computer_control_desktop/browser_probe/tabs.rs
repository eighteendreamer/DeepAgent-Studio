//! Fixed-Driver feasibility before changing the host's single-tab contract.
use super::*;
use futures::FutureExt;

#[tokio::test]
#[ignore = "P3 trusted background link probe; disposable browser and synthetic loopback pages only"]
async fn trusted_link_opens_real_tab_without_changing_the_original_scope() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let binary = PathBuf::from(std::env::var_os("DEEPAGENT_CUA_CANDIDATE_BINARY").unwrap());
    assert_eq!(
        format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap())),
        "8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896"
    );
    let blocked = fixture::Server::start(None);
    let allowed = fixture::Server::start(Some(blocked.url("/foreign")));
    let files = tempfile::tempdir().unwrap();
    let client = Arc::new(McpClient::new(Arc::new(
        StdioTransport::spawn(&config(&binary, files.path(), &allowed.origin)).unwrap(),
    )));
    client.initialize("deepagent-p3-tab-probe").await.unwrap();
    let checked = std::panic::AssertUnwindSafe(async {
        let started = request(&client, "start_session", json!({"session":SESSION})).await;
        assert_ne!(started["isError"], true);
        let prepared = ok(&client, "browser_prepare", json!({"session":SESSION,
            "allow_launch":true,"profile":{"mode":"isolated_new"}})).await;
        let pid = prepared["prepared_pid"].as_u64().unwrap() as u32;
        let process = fixture::OwnedProcess::witness(pid);
        let (window, bound) = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                for window in fixture::windows(pid) {
                    let reply = request(&client, "get_browser_state",
                        json!({"session":SESSION,"pid":pid,"window_id":window})).await;
                    if reply["structuredContent"]["binding_quality"] == "exact" {
                        return (window, reply["structuredContent"].clone());
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await.unwrap();
        let target = bound["target_id"].as_str().unwrap();
        let tab = bound["tabs"][0]["tab_id"].as_str().unwrap();
        let mut navigate = address(target, tab);
        navigate["url"] = allowed.url("/links").into();
        ok(&client, "browser_navigate", navigate).await;
        let mut observe = address(target, tab);
        observe["snapshot_format"] = "semantic_v2".into();
        let state = ok(&client, "get_browser_state", observe.clone()).await;
        let mut click = address(target, tab);
        click["ref"] = named_ref(&state, "P3 new tab").into();
        click["delivery_mode"] = "background".into();
        click["input_route"] = "trusted".into();
        let clicked = request(&client, "browser_click", click).await;
        assert_ne!(clicked["isError"], true, "trusted route refused: {clicked}");
        allowed.until(|value| value["ready"] == true).await;
        let rebound = ok(&client, "get_browser_state",
            json!({"session":SESSION,"pid":pid,"window_id":window})).await;
        assert_eq!(rebound["tabs"].as_array().unwrap().len(), 2,
            "link must create an actual second browser tab");
        let original = ok(&client, "get_browser_state", observe).await;
        assert_eq!(original["page"]["url"], allowed.url("/links"));
        assert_eq!(allowed.state()["clicks"], 0);
        println!("P3 trusted background route opened a real tab; old binding remained on its original page");
        prove_composited_frame_pixels(&client,target,tab,&allowed,&blocked).await;
        process
    }).catch_unwind().await;
    let ended = request(&client, "end_session", json!({"session":SESSION})).await;
    client.close().await.unwrap();
    assert_ne!(ended["isError"], true);
    match checked {
        Ok(process) => assert!(process.exited(), "owned browser must exit"),
        Err(panic) => std::panic::resume_unwind(panic),
    }
    assert!(profiles_empty(&files.path().join("profiles")));
}

#[tokio::test]
#[ignore = "P3 host tabs/windows: pinned ZIP, owned browser and synthetic loopback pages only"]
async fn host_tab_refs_are_scoped_fresh_and_never_select_foreign_pages() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let foreign = fixture::Server::start(None);
    let allowed = fixture::Server::start(Some(foreign.url("/foreign")));
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    let edge = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap())
        .join("Microsoft/Edge/Application/msedge.exe");
    f.service
        .authorize_browser(
            edge.display().to_string(),
            vec![allowed.origin.clone()],
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tool = f
        .service
        .browser_tool_for_run("tab-host", "run", ApprovalPolicy::AutoReview, true)
        .unwrap();
    let checked = std::panic::AssertUnwindSafe(async {
        assert!(tool.validate_input(json!({"action":"tabs"})).is_ok(), "host must expose scoped tab discovery");
        let navigated=tool.invoke(json!({"action":"navigate","url":allowed.url("/links")})).await.unwrap();
        assert!(navigated.ok,"initial navigation: {}",navigated.value);
        let first = tool.invoke(json!({"action":"observe"})).await.unwrap();
        let stale_element = named_ref(&first.value["structuredContent"], "P3 new tab");
        assert!(tool.invoke(json!({"action":"click","ref":stale_element,"input_route":"trusted"})).await.unwrap().ok);
        allowed.until(|value| value["ready"] == true).await;
        let listed = tool.invoke(json!({"action":"tabs"})).await.unwrap();
        assert!(listed.ok, "{}", listed.value);
        assert_eq!(listed.value["tabs"].as_array().unwrap().len(), 2);
        let old_tab = tab_ref(&listed.value, &allowed.url("/page"));
        let other=f.service.browser_tool_for_run("tab-host","different-run",ApprovalPolicy::AutoReview,true).unwrap();
        assert!(!other.invoke(json!({"action":"select_tab","tab_ref":old_tab})).await.unwrap().ok,
            "tab refs must not authorize a different run or launch a browser");
        let fresh = tool.invoke(json!({"action":"tabs"})).await.unwrap();
        assert!(!tool.invoke(json!({"action":"select_tab","tab_ref":old_tab})).await.unwrap().ok);
        assert!(tool.invoke(json!({"action":"select_tab","tab_ref":tab_ref(&fresh.value,&allowed.url("/page"))})).await.unwrap().ok);
        assert!(!tool.invoke(json!({"action":"click","ref":stale_element})).await.unwrap().ok);
        let page = tool.invoke(json!({"action":"observe"})).await.unwrap();
        assert_eq!(page.value["structuredContent"]["page"]["url"], allowed.url("/page"));
        assert!(tool.invoke(json!({"action":"type","ref":named_ref(&page.value["structuredContent"],"P3 input"),
            "text":"P3 跨标签🙂","replace":true})).await.unwrap().ok);
        allowed.until(|value| value["text"] == "P3 跨标签🙂").await;
        let tabs = tool.invoke(json!({"action":"tabs"})).await.unwrap();
        assert!(tool.invoke(json!({"action":"select_tab","tab_ref":tab_ref(&tabs.value,&allowed.url("/links"))})).await.unwrap().ok);
        let links = tool.invoke(json!({"action":"observe"})).await.unwrap();
        assert!(tool.invoke(json!({"action":"click","ref":named_ref(&links.value["structuredContent"],"P3 foreign tab"),
            "input_route":"trusted"})).await.unwrap().ok);
        tokio::time::timeout(Duration::from_secs(10), async {
            while foreign.page_reads() == 0 { tokio::time::sleep(Duration::from_millis(50)).await; }
        }).await.unwrap();
        let tabs = tool.invoke(json!({"action":"tabs"})).await.unwrap();
        assert_eq!(tabs.value["tabs"].as_array().unwrap().len(),2);
        assert!(!serde_json::to_string(&tabs.value).unwrap().contains(&foreign.origin), "foreign tab metadata must stay private");
        assert!(tool.validate_input(json!({"action":"select_tab","tab_id":"raw-id"})).is_err());
        assert!(tool.validate_input(json!({"action":"observe","input_route":"trusted"})).is_err());
        assert!(tool.validate_input(json!({"action":"observe","screenshot":true})).is_err(),
            "composited screenshots are not authorized by a main-page-only grant");
        assert!(tool.invoke(json!({"action":"select_tab","tab_ref":tab_ref(&tabs.value,&allowed.url("/links"))})).await.unwrap().ok);
        let links = tool.invoke(json!({"action":"observe"})).await.unwrap();
        let reads=allowed.page_reads();
        assert!(tool.invoke(json!({"action":"click","ref":named_ref(&links.value["structuredContent"],"P3 new window"),
            "input_route":"trusted"})).await.unwrap().ok);
        tokio::time::timeout(Duration::from_secs(10),async {
            while allowed.page_reads()<=reads {tokio::time::sleep(Duration::from_millis(50)).await;}
        }).await.unwrap();
        let tabs = tool.invoke(json!({"action":"tabs"})).await.unwrap();
        assert!(tabs.ok, "{}", tabs.value);
        assert_eq!(tabs.value["tabs"].as_array().unwrap().len(),3,"include the owned popup, excluding the foreign tab");
        assert!(tool.invoke(json!({"action":"select_tab","tab_ref":tab_ref(&tabs.value,&allowed.url("/popup"))})).await.unwrap().ok);
        let popup=tool.invoke(json!({"action":"observe"})).await.unwrap();
        assert!(tool.invoke(json!({"action":"type","ref":named_ref(&popup.value["structuredContent"],"P3 input"),
            "text":"P3 独立窗口","replace":true})).await.unwrap().ok);
        allowed.until(|value|value["text"]=="P3 独立窗口").await;
        let owned = processes::owned(f.root.path());
        let driver = owned.iter().find(|process|process.name=="cua-driver.exe").unwrap();
        let browsers = fixture::browser_children(driver.pid);
        assert_eq!(browsers.len(),1);
        assert!(tool.invoke(json!({"action":"end"})).await.unwrap().ok);
        assert!(browsers.iter().all(fixture::OwnedProcess::exited));
        assert!(owned.iter().all(|process|!process.running()));
        assert!(f.service.status().active_runs.is_empty());
        assert_eq!(std::fs::read_dir(f.root.path().join("control")).unwrap().count(),0);
    }).catch_unwind().await;
    f.service.stop_all().await.unwrap();
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}

fn tab_ref(listed: &Value, url: &str) -> String {
    listed["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tab| tab["url"] == url)
        .unwrap_or_else(|| panic!("expected synthetic tab URL"))
        .get("ref")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

async fn prove_composited_frame_pixels(
    client: &McpClient,
    target: &str,
    tab: &str,
    allowed: &fixture::Server,
    foreign: &fixture::Server,
) {
    use base64::Engine as _;
    let mut navigation = address(target, tab);
    navigation["url"] = allowed.url("/frames").into();
    ok(client, "browser_navigate", navigation).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while foreign.page_reads() == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let mut observation = address(target, tab);
    observation["snapshot_format"] = "semantic_v2".into();
    observation["include_screenshot"] = true.into();
    let captured = request(client, "get_browser_state", observation).await;
    assert_ne!(
        captured["isError"], true,
        "synthetic screenshot probe refused (payload suppressed)"
    );
    let image = captured["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|content| content["type"] == "image")
        .expect("fixed Driver must return its documented image block");
    let png = base64::engine::general_purpose::STANDARD
        .decode(image["data"].as_str().unwrap())
        .unwrap();
    let pixels = image::load_from_memory(&png).unwrap().to_rgb8();
    let red = pixels
        .pixels()
        .filter(|pixel| pixel.0 == [215, 25, 32])
        .count();
    assert!(
        red > 1000,
        "composited screenshot must independently reveal the synthetic foreign-frame canary"
    );
    println!("P3 visual boundary evidence: raw Driver screenshot includes {red} foreign-frame canary pixels; host screenshots must stay disabled until frame-safe capture is available");
}
