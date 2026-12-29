use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct HttpFixture {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
    max_active: Arc<AtomicUsize>,
}

struct Reply {
    status: u16,
    headers: &'static str,
    body: Vec<u8>,
    declared_size: Option<usize>,
    delay: Duration,
    chunked: bool,
}

impl Reply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: "",
            body: body.into(),
            declared_size: None,
            delay: Duration::ZERO,
            chunked: false,
        }
    }
}

impl HttpFixture {
    async fn start(handler: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let handler = Arc::new(handler);
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let peak = max_active.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let seen = seen.clone();
                let handler = handler.clone();
                let active = active.clone();
                let peak = peak.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0; 2048];
                    while !request.windows(4).any(|part| part == b"\r\n\r\n") {
                        let n = stream.read(&mut chunk).await.unwrap();
                        if n == 0 {
                            return;
                        }
                        request.extend_from_slice(&chunk[..n]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let path = request
                        .lines()
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .nth(1)
                        .unwrap();
                    seen.lock().unwrap().push(path.to_string());
                    let reply = handler(path);
                    let size = if reply.chunked {
                        "Transfer-Encoding: chunked".to_string()
                    } else {
                        format!(
                            "Content-Length: {}",
                            reply.declared_size.unwrap_or(reply.body.len())
                        )
                    };
                    let headers = format!(
                        "HTTP/1.1 {} Fixture\r\n{size}\r\n{}Connection: close\r\n\r\n",
                        reply.status, reply.headers
                    );
                    peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    if stream.write_all(headers.as_bytes()).await.is_ok() {
                        tokio::time::sleep(reply.delay).await;
                        if reply.chunked {
                            let _ = stream
                                .write_all(format!("{:x}\r\n", reply.body.len()).as_bytes())
                                .await;
                            let _ = stream.write_all(&reply.body).await;
                            let _ = stream.write_all(b"\r\n0\r\n\r\n").await;
                        } else {
                            let _ = stream.write_all(&reply.body).await;
                        }
                    }
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Self {
            base,
            requests,
            task,
            max_active,
        }
    }
}

const ROOT: &str = "0000000000000000000000000000000000000001";
const SKILLS: &str = "0000000000000000000000000000000000000002";
const SELECTED: &str = "0000000000000000000000000000000000000003";
const COMMIT: &str = "0000000000000000000000000000000000000004";
const SKILL: &[u8] = b"---\nname: download-test\ndescription: A safe download fixture for testing installation.\n---\n# Download test\n";

fn client(server: &HttpFixture, mirrors: Vec<String>) -> SkillsMpClient {
    let mut client = SkillsMpClient::new(None);
    client.http = reqwest::Client::builder().no_proxy().build().unwrap();
    client.github = Arc::new(DownloadChannels {
        api_base: format!("{}/api", server.base),
        raw_base: format!("{}/raw", server.base),
        mirrors,
        preferred: Mutex::new(HashMap::new()),
    });
    client
}

fn locator(path: &str) -> GithubLocator {
    GithubLocator {
        owner: "o".into(),
        repo: "r".into(),
        branch: "main".into(),
        path: path.into(),
    }
}

fn blob(path: &str, bytes: &[u8]) -> serde_json::Value {
    serde_json::json!({"path":path,"type":"blob","mode":"100644","sha":git_blob_sha(bytes),"size":bytes.len()})
}

fn tree(sha: &str, entries: serde_json::Value) -> Reply {
    Reply::ok(
        serde_json::to_vec(&serde_json::json!({"sha":sha,"tree":entries,"truncated":false}))
            .unwrap(),
    )
}

fn repository_reply(
    path: &str,
    entries: &[serde_json::Value],
    files: &HashMap<String, Vec<u8>>,
) -> Reply {
    if path == "/api/repos/o/r/commits?sha=main&per_page=1" {
        return Reply::ok(
            serde_json::to_vec(&serde_json::json!([
                {"sha":COMMIT,"commit":{"tree":{"sha":ROOT}}}
            ]))
            .unwrap(),
        );
    }
    if path == format!("/api/repos/o/r/git/trees/{ROOT}") {
        return tree(
            ROOT,
            serde_json::json!([
                {"path":"skills","type":"tree","mode":"040000","sha":SKILLS},
                {"path":"unrelated-link","type":"blob","mode":"120000","sha":ROOT,"size":4}
            ]),
        );
    }
    if path == format!("/api/repos/o/r/git/trees/{SKILLS}") {
        return tree(
            SKILLS,
            serde_json::json!([
                {"path":"foo","type":"tree","mode":"040000","sha":SELECTED},
                {"path":"foobar","type":"tree","mode":"040000","sha":ROOT}
            ]),
        );
    }
    for sha in [ROOT, SELECTED] {
        if path == format!("/api/repos/o/r/git/trees/{sha}?recursive=1") {
            return tree(sha, serde_json::json!(entries));
        }
    }
    if let Some(relative) = path.strip_prefix(&format!("/raw/o/r/{COMMIT}/")) {
        let relative = relative.strip_prefix("skills/foo/").unwrap_or(relative);
        if let Some(bytes) = files.get(relative) {
            return Reply {
                delay: Duration::from_millis(40),
                ..Reply::ok(bytes.clone())
            };
        }
    }
    Reply {
        status: 404,
        ..Reply::ok("unexpected request")
    }
}

#[test]
fn blob_hash_matches_git_object_vectors() {
    assert_eq!(
        git_blob_sha(b"test content\n"),
        "d670460b4b4aece5915caf5c68d12f560a9fe3e4"
    );
    assert_eq!(
        git_blob_sha(b""),
        "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
    );
}

#[test]
fn download_future_can_cross_the_desktop_task_boundary() {
    fn assert_send(_: impl std::future::Future + Send) {}
    let client = SkillsMpClient::new(None);
    let locator = locator("skills/foo");
    assert_send(client.download_skill_to_temp(&locator));
}

#[tokio::test]
async fn body_timeout_reaches_the_mirror() {
    let direct = HttpFixture::start(|_| Reply {
        delay: Duration::from_secs(1),
        ..Reply::ok("late")
    })
    .await;
    let mirror = HttpFixture::start(|_| Reply::ok("on time")).await;
    let bytes = client(&direct, vec![])
        .http_get_bytes_from_candidates(
            &[direct.base.clone(), mirror.base.clone()],
            "fixture",
            Duration::from_millis(80),
        )
        .await
        .unwrap();
    assert_eq!(bytes, b"on time");
}

#[tokio::test]
async fn channel_cache_reuses_success_and_recovers_when_it_fails() {
    let fail_mirror = Arc::new(AtomicUsize::new(0));
    let flag = fail_mirror.clone();
    let direct = HttpFixture::start(move |_| Reply {
        status: if flag.load(Ordering::SeqCst) == 0 {
            503
        } else {
            200
        },
        ..Reply::ok("direct")
    })
    .await;
    let flag = fail_mirror.clone();
    let mirror = HttpFixture::start(move |_| Reply {
        status: if flag.load(Ordering::SeqCst) == 0 {
            200
        } else {
            503
        },
        ..Reply::ok("mirror")
    })
    .await;
    let client = client(&direct, vec![]);
    let urls = [direct.base.clone(), mirror.base.clone()];
    for _ in 0..2 {
        assert_eq!(
            client
                .http_get_bytes_from_candidates(&urls, "fixture", Duration::from_secs(2))
                .await
                .unwrap(),
            b"mirror"
        );
    }
    assert_eq!(direct.requests.lock().unwrap().len(), 1);
    fail_mirror.store(1, Ordering::SeqCst);
    for _ in 0..2 {
        assert_eq!(
            client
                .http_get_bytes_from_candidates(&urls, "fixture", Duration::from_secs(2))
                .await
                .unwrap(),
            b"direct"
        );
    }
    assert_eq!(direct.requests.lock().unwrap().len(), 3);
    assert_eq!(mirror.requests.lock().unwrap().len(), 3);
}

#[test]
fn preferred_channels_expire_and_are_scoped_to_the_upstream_origin() {
    let channels = DownloadChannels::default();
    channels.remember("https://api.github.com", 1, true);
    assert_eq!(channels.order("https://api.github.com", 2), [1, 0, 1]);
    assert_eq!(
        channels.order("https://raw.githubusercontent.com", 2),
        [0, 1, 0]
    );
    channels.preferred.lock().unwrap().insert(
        "https://api.github.com".into(),
        (1, Instant::now() - PREFERRED_CHANNEL_TTL),
    );
    assert_eq!(channels.order("https://api.github.com", 2), [0, 1, 0]);
}

#[tokio::test]
async fn failures_keep_channel_and_underlying_body_error_context() {
    let direct = HttpFixture::start(|_| Reply {
        declared_size: Some(100),
        ..Reply::ok("cut")
    })
    .await;
    let mirror = HttpFixture::start(|_| Reply {
        status: 503,
        ..Reply::ok("offline")
    })
    .await;
    let error = client(&direct, vec![])
        .http_get_bytes_from_candidates(
            &[direct.base.clone(), mirror.base.clone()],
            "fetch git tree",
            Duration::from_secs(2),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(&direct.base) && error.contains(&mirror.base),
        "{error}"
    );
    assert!(
        error.contains("read body") && error.contains("503"),
        "{error}"
    );
    assert_eq!(
        direct.requests.lock().unwrap().len(),
        2,
        "retry count is bounded"
    );
}

#[tokio::test]
async fn streaming_size_limit_applies_without_content_length() {
    let server = HttpFixture::start(|_| Reply {
        chunked: true,
        ..Reply::ok(vec![b'x'; 32])
    })
    .await;
    let error = client(&server, vec![])
        .github_get_candidates(
            std::slice::from_ref(&server.base),
            "fixture",
            Duration::from_secs(2),
            8,
            Ok,
        )
        .await
        .unwrap_err();
    let error = CoreError::from(error).to_string();
    assert!(error.contains("8 byte limit"), "{error}");
    assert_eq!(server.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn direct_resource_errors_stop_but_a_mirror_404_can_recover() {
    for status in [401, 404, 422] {
        let direct = HttpFixture::start(move |_| Reply {
            status,
            ..Reply::ok("resource error")
        })
        .await;
        let mirror = HttpFixture::start(|_| Reply::ok("unexpected")).await;
        let error = client(&direct, vec![])
            .http_get_bytes_from_candidates(
                &[direct.base.clone(), mirror.base.clone()],
                "fixture",
                Duration::from_secs(2),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains(&status.to_string()));
        assert_eq!(direct.requests.lock().unwrap().len(), 1);
        assert!(mirror.requests.lock().unwrap().is_empty());
    }
    let direct = HttpFixture::start(|_| Reply {
        status: 503,
        ..Reply::ok("offline")
    })
    .await;
    let mirror = HttpFixture::start(|_| Reply {
        status: 404,
        ..Reply::ok("unsupported upstream")
    })
    .await;
    let fallback = HttpFixture::start(|_| Reply::ok("complete")).await;
    let bytes = client(&direct, vec![])
        .http_get_bytes_from_candidates(
            &[
                direct.base.clone(),
                mirror.base.clone(),
                fallback.base.clone(),
            ],
            "fixture",
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(bytes, b"complete");
    assert_eq!(mirror.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn malformed_api_content_uses_the_next_channel() {
    let direct = HttpFixture::start(|_| Reply::ok("<html>proxy error</html>")).await;
    let mirror = HttpFixture::start(|_| {
        repository_reply(
            "/api/repos/o/r/commits?sha=main&per_page=1",
            &[],
            &HashMap::new(),
        )
    })
    .await;
    let snapshot = client(&direct, vec![format!("{}/", mirror.base)])
        .github_snapshot(&locator("skills/foo"))
        .await
        .unwrap();
    assert_eq!(snapshot.sha, COMMIT);
    assert_eq!(mirror.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn exhausted_api_quota_stops_retries() {
    let server = HttpFixture::start(|_| quota()).await;
    let Err(error) = client(&server, vec![])
        .github_snapshot(&locator("skills/foo"))
        .await
    else {
        panic!("an exhausted GitHub quota must fail");
    };
    assert!(matches!(error, FetchError::ApiQuota));
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn git_listing_without_sizes_enforces_remaining_budget_before_writing() {
    let server = HttpFixture::start(|path| {
        if path.starts_with("/api/") {
            return quota();
        }
        if path.ends_with("/SKILL.md") {
            return Reply::ok(SKILL);
        }
        Reply {
            declared_size: Some(MAX_PACKAGE_BYTES as usize),
            ..Reply::ok("")
        }
    })
    .await;
    let listing = format!(
        "100644 blob {}\tSKILL.md\x00100644 blob {ROOT}\tother\0",
        git_blob_sha(SKILL)
    );
    let error = client(&server, vec![])
        .download_with_fallback(&locator(""), |_| async move {
            Ok((COMMIT.into(), git_metadata::parse_tree(listing.as_bytes())?))
        })
        .await
        .unwrap_err();
    let remaining = MAX_PACKAGE_BYTES - SKILL.len() as u64;
    assert!(
        error
            .to_string()
            .contains(&format!("exceeds {remaining} byte limit")),
        "{error}"
    );
}

#[tokio::test]
async fn git_fallback_rejects_untrusted_repository_or_ref_before_launch() {
    let mut loc = locator("skills/foo");
    for bad_ref in [
        "--upload-pack=foo",
        "main:other",
        "+main",
        "refs/*",
        "main\n",
    ] {
        assert!(matches!(
            git_metadata::fetch(&loc, bad_ref.into()).await,
            Err(CoreError::Invalid(_))
        ));
    }
    loc.owner = "other.example@host/path".into();
    assert!(matches!(
        git_metadata::fetch(&loc, "main".into()).await,
        Err(CoreError::Invalid(_))
    ));
}

fn quota() -> Reply {
    Reply {
        status: 403,
        headers: "X-RateLimit-Remaining: 0\r\n",
        ..Reply::ok("rate limit exceeded")
    }
}

#[tokio::test]
async fn quota_during_lookup_or_tree_walk_keeps_one_revision_and_checks_blobs() {
    for at_commit in [true, false] {
        let server = HttpFixture::start(move |path| {
            if path.starts_with("/api/") && (at_commit || path.contains("/trees/")) {
                return quota();
            }
            if path == format!("/raw/o/r/{COMMIT}/skills/foo/SKILL.md") {
                return Reply::ok(SKILL);
            }
            repository_reply(path, &[], &HashMap::new())
        })
        .await;
        for expected in [SKILL, b"bad hash"] {
            let result = client(&server, vec![])
                .download_with_fallback(&locator("skills/foo"), |reference| async move {
                    assert_eq!(reference, if at_commit { "main" } else { COMMIT });
                    let listing = format!("100644 blob {}\tSKILL.md\0", git_blob_sha(expected));
                    Ok((COMMIT.into(), git_metadata::parse_tree(listing.as_bytes())?))
                })
                .await;
            if expected == SKILL {
                let dir = result.unwrap();
                assert_eq!(std::fs::read(dir.root.join(SKILL_FILE)).unwrap(), SKILL);
                assert!(crate::scan_dir(&dir.root).is_ok());
            } else {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("integrity check failed"));
            }
        }
    }
}

#[tokio::test]
async fn ordinary_forbidden_does_not_trigger_git() {
    let server = HttpFixture::start(|_| Reply {
        status: 403,
        ..Reply::ok("forbidden")
    })
    .await;
    let error = client(&server, vec![])
        .download_with_fallback(&locator("skills/foo"), |_| async {
            panic!("not a quota error")
        })
        .await
        .unwrap_err();
    assert!(error.to_string().contains("403"));
}

#[tokio::test]
async fn git_metadata_must_be_complete_and_safe() {
    assert!(git_metadata::parse_tree(format!("100644 blob {ROOT}\tSKILL.md").as_bytes()).is_err());
    let server = HttpFixture::start(|_| Reply {
        status: 429,
        ..Reply::ok("")
    })
    .await;
    for (mode, path) in [
        ("120000", "link"),
        ("100644", "../escape"),
        ("160000", "module"),
    ] {
        let listing = format!("100644 blob {ROOT}\tSKILL.md\0{mode} blob {ROOT}\t{path}\0");
        let error = client(&server, vec![])
            .download_with_fallback(&locator(""), |_| async move {
                Ok((COMMIT.into(), git_metadata::parse_tree(listing.as_bytes())?))
            })
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)));
    }
    assert!(server
        .requests
        .lock()
        .unwrap()
        .iter()
        .all(|url| url.starts_with("/api/")));
}

#[tokio::test]
async fn only_the_selected_subtree_is_enumerated_and_files_use_one_commit() {
    let entries = vec![
        blob("SKILL.md", SKILL),
        blob("references/notes.md", b"notes"),
    ];
    let files = HashMap::from([
        ("SKILL.md".into(), SKILL.to_vec()),
        ("references/notes.md".into(), b"notes".to_vec()),
    ]);
    let server = HttpFixture::start(move |path| repository_reply(path, &entries, &files)).await;
    let downloaded = client(&server, vec![])
        .download_skill_to_temp(&locator("skills/foo"))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(downloaded.root.join("SKILL.md")).unwrap(),
        SKILL
    );
    assert_eq!(
        std::fs::read(downloaded.root.join("references/notes.md")).unwrap(),
        b"notes"
    );
    let requests = server.requests.lock().unwrap().clone();
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.contains("recursive=1"))
            .collect::<Vec<_>>(),
        [&format!("/api/repos/o/r/git/trees/{SELECTED}?recursive=1")]
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.contains("/commits?"))
            .count(),
        1
    );
    assert!(!requests
        .iter()
        .any(|path| path.contains("/trees/main") || path.contains("/raw/o/r/main/")));
    let home = tempfile::tempdir().unwrap();
    let mut manager = crate::SkillManager::new(None, home.path());
    assert!(crate::scan_dir(&downloaded.root).unwrap().risks.is_empty());
    let installed = manager.install(&downloaded.root).unwrap();
    assert_eq!(installed.id, "foo");
    assert_eq!(installed.name, "download-test");
    let again = client(&server, vec![])
        .download_skill_to_temp(&locator("skills/foo"))
        .await
        .unwrap();
    assert_ne!(again.root, downloaded.root);
    assert_eq!(manager.install(&again.root).unwrap().id, "foo");
    assert_eq!(manager.load_all().unwrap(), 1);
    assert_eq!(
        std::fs::read(home.path().join(&installed.id).join("SKILL.md")).unwrap(),
        SKILL
    );
}

#[tokio::test]
async fn repository_root_skills_use_the_pinned_root_tree() {
    let entries = vec![blob("SKILL.md", SKILL)];
    let files = HashMap::from([("SKILL.md".into(), SKILL.to_vec())]);
    let server = HttpFixture::start(move |path| repository_reply(path, &entries, &files)).await;
    let downloaded = client(&server, vec![])
        .download_skill_to_temp(&locator(""))
        .await
        .unwrap();
    assert!(downloaded.root.join("SKILL.md").is_file());
    assert_eq!(downloaded.root.file_name().unwrap(), "r");
    assert_eq!(server.requests.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn corrupt_file_content_falls_back_before_a_channel_is_cached() {
    let entries = vec![blob("SKILL.md", SKILL)];
    let files = HashMap::from([("SKILL.md".into(), vec![b'x'; SKILL.len()])]);
    let server = HttpFixture::start(move |path| repository_reply(path, &entries, &files)).await;
    let mirror = HttpFixture::start(|_| Reply::ok(SKILL)).await;
    let downloaded = client(&server, vec![format!("{}/", mirror.base)])
        .download_skill_to_temp(&locator("skills/foo"))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(downloaded.root.join("SKILL.md")).unwrap(),
        SKILL
    );
    assert_eq!(mirror.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn files_download_concurrently_and_only_the_interrupted_file_retries() {
    let files: HashMap<String, Vec<u8>> = std::iter::once(("SKILL.md".into(), SKILL.to_vec()))
        .chain((0..7).map(|i| {
            (
                format!("references/{i}.md"),
                format!("reference {i}").into_bytes(),
            )
        }))
        .collect();
    let entries: Vec<_> = files
        .iter()
        .map(|(path, bytes)| blob(path, bytes))
        .collect();
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    let server = HttpFixture::start(move |path| {
        let mut reply = repository_reply(path, &entries, &files);
        if path.ends_with("/references/0.md") && calls.fetch_add(1, Ordering::SeqCst) == 0 {
            reply.declared_size = Some(reply.body.len());
            reply.body.truncate(1);
        }
        reply
    })
    .await;
    let downloaded = client(&server, vec![])
        .download_skill_to_temp(&locator("skills/foo"))
        .await
        .unwrap();
    assert!(downloaded.root.join("references/6.md").is_file());
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.starts_with("/raw/"))
            .count(),
        9
    );
    let peak = server.max_active.load(Ordering::SeqCst);
    assert!(
        peak > 1 && peak <= DOWNLOAD_CONCURRENCY,
        "peak connections: {peak}"
    );
}

#[tokio::test]
async fn unsafe_or_oversized_trees_are_rejected_before_any_file_download() {
    let mut cases = Vec::new();
    for path in ["../escape", "C:/escape", "/escape", "a\\escape", "a//b"] {
        cases.push(blob(path, b"bad"));
    }
    for mode in ["120000", "160000"] {
        cases.push(
            serde_json::json!({"path":"unsafe","mode":mode,"type":"blob","sha":ROOT,"size":3}),
        );
    }
    cases.push(blob("SKILL.md", SKILL));
    cases.push(serde_json::json!({"path":"huge","mode":"100644","type":"blob","sha":ROOT,"size":MAX_PACKAGE_BYTES+1}));
    for bad in cases {
        let entries = vec![blob("SKILL.md", SKILL), bad];
        let server =
            HttpFixture::start(move |path| repository_reply(path, &entries, &HashMap::new())).await;
        assert!(client(&server, vec![])
            .download_skill_to_temp(&locator("skills/foo"))
            .await
            .is_err());
        assert!(!server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.starts_with("/raw/")));
    }
}

#[tokio::test]
async fn a_symlink_ancestor_is_not_followed() {
    let server=HttpFixture::start(|path| {
        if path==format!("/api/repos/o/r/git/trees/{ROOT}") {
            return tree(ROOT,serde_json::json!([{"path":"skills","mode":"120000","type":"blob","sha":SKILLS,"size":5}]));
        }
        repository_reply(path,&[],&HashMap::new())
    }).await;
    let error = client(&server, vec![])
        .download_skill_to_temp(&locator("skills/foo"))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("not a regular directory"), "{error}");
    assert_eq!(server.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn truncated_or_wrong_version_trees_never_publish_files() {
    for truncated in [false, true] {
        let server=HttpFixture::start(move |path| {
            if path==format!("/api/repos/o/r/git/trees/{SELECTED}?recursive=1") {
                return Reply::ok(serde_json::to_vec(&serde_json::json!({"sha":if truncated {SELECTED} else {ROOT},"tree":[blob("SKILL.md",SKILL)],"truncated":truncated})).unwrap());
            }
            repository_reply(path,&[],&HashMap::new())
        }).await;
        let error = client(&server, vec![])
            .download_skill_to_temp(&locator("skills/foo"))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("mismatched or truncated"), "{error}");
        assert!(!server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.starts_with("/raw/")));
    }
}

impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn interrupted_response_body_falls_back_to_next_channel() {
    let direct = HttpFixture::start(|_| Reply {
        declared_size: Some(100),
        ..Reply::ok("cut")
    })
    .await;
    let mirror = HttpFixture::start(|_| Reply::ok("complete")).await;
    let client = SkillsMpClient::new(None);
    let bytes = client
        .http_get_bytes_from_candidates(
            &[direct.base.clone(), mirror.base.clone()],
            "fetch git tree",
            Duration::from_secs(2),
        )
        .await
        .expect("a body interruption must advance to the mirror");
    assert_eq!(bytes, b"complete");
    assert_eq!(mirror.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
#[ignore = "requires live GitHub or mirror access; downloads only into a temporary directory"]
async fn live_openclaw_skill_download() {
    let client = SkillsMpClient::new(None);
    openclaw_smoke(client).await;
}

#[tokio::test]
#[ignore = "simulated API quota, real GitHub metadata and raw files, temporary scan only"]
async fn live_openclaw_skill_download_with_exhausted_quota() {
    let server = HttpFixture::start(|_| quota()).await;
    let mut client = SkillsMpClient::new(None);
    Arc::get_mut(&mut client.github).unwrap().api_base = server.base.clone();
    openclaw_smoke(client).await;
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

async fn openclaw_smoke(client: SkillsMpClient) {
    let locator = SkillsMpClient::parse_github_url(
        "https://github.com/openclaw/openclaw/tree/main/skills/skill-creator",
    )
    .unwrap();
    let downloaded = tokio::time::timeout(
        Duration::from_secs(90),
        client.download_skill_to_temp(&locator),
    )
    .await
    .expect("live GitHub download exceeded the 90-second smoke-test budget")
    .expect("live skill download failed");
    assert_eq!(downloaded.root.file_name().unwrap(), "skill-creator");
    assert!(downloaded.root.join("SKILL.md").is_file());
    crate::scan_dir(&downloaded.root).expect("downloaded skill must support the existing scanner");
}
