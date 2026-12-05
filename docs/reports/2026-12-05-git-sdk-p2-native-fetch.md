# Git SDK P2：生产 fetch、认证存储与网络期限

日期：2026-12-05。接续 [会话 worktree 恢复](2026-12-05-git-sdk-p2-session-recovery.md)。

## 本批范围

Tauri 的 HTTPS、loopback HTTP 和本地仓库 fetch 使用 git2-rs。保留现有
`git_fetch(project_path, all)` 与 `GitOperationResultDto`，没有新增前端协议或页面。
`command` 中的 `git fetch` 是兼容的操作标签，不表示启动了 Git CLI。
客户端即使 PATH 为空也能运行原生路径；测试服务端的 `git http-backend` 仅用作协议对照。

push、pull、SSH 认证、最终合并队列不包含在本批完成范围内。

## 查证与设计依据

- 固定依赖 git2-rs 0.21.0 / libgit2 1.9.7；使用本机对应版本的 `remote.rs`、
  `remote_callbacks.rs`、`opts.rs` 和 libgit2 `transports/winhttp.c` 查证。
- `FetchOptions::prune`、`RemoteRedirect::None`、凭据 callback 和 fresh Remote
  复用既有 probe 的验收结论。
- `opts` 的 timeout setter 修改进程全局且要求在线程启动前调用；更关键的是
  当前 WinHTTP 实现为发送、接收使用无限等待，不能把 socket 全局选项当成
  Windows 的完整操作期限。`spawn_blocking` 外层超时也不能停止该操作。

**本地设计**：宿主自身通过内部 `--deepagent-git-network-worker` 入口执行一次 fetch。
同步 main 在初始化 UI、Tokio、日志之前分发；不是另建服务或重新实现 Git transport。
父进程监督自己的子进程，超时/取消时终止并回收，随后 join 管道线程。
worker 不启动 Git、shell、hooks、credential helper 或子孙进程。

CLI、Tauri main 均安装分发入口；GitService 必须显式 `with_native_git_network()`
才启用此路径，以免未迁移的其他宿主误启动第二个 UI。Tauri 已启用；本批不修改 GPUI。

## 行为和安全边界

- 共享现有 SDK 写锁、仓库发现和 GitContextMutation；不改 workdir、index、HEAD。
- 默认按当前分支的 remote 选择，随后 origin 或唯一 remote；`all` 遵守
  `remote.<name>.skipFetchAll`。按配置 fetch refspec 更新 tracking refs 并 prune。
- 凭据复用 SecretStore，生产仍为 SQLite AES-GCM 和 OS keychain 包装；不引入
  第二套凭据库。key 包含 common Git 目录、remote 名及完整 endpoint 的哈希，
  关联 worktree 共享 common 目录，改变地址不复用旧凭据。
- 凭据仅经 stdin 管道传递，不写 argv、Git config、临时文件或操作结果。
  内部 JSON 协议版本为 1，请求最多 64 KiB、响应最多 16 KiB，拒绝未知字段。
- 原生 HTTPS 使用默认 TLS 验证，没有 accept-all 回调。禁止重定向，拒绝 HTTP(S)
  URL 中嵌入用户名/密码、query、fragment；公网明文 HTTP 不走原生路径。
- callback 仅允许完整 endpoint 匹配且最多 3 次，拒绝后重试新建 Remote。
  错误保留 SDK class/code，省略可能泄漏 token 的服务端文本和 URL。
- SSH/git transport 仍明确走旧 CLI 兼容入口。未配置受管凭据、服务器要求认证时，
  可用旧 Git credential-manager 路径；已提供受管凭据但认证失败时不转用其他身份。
  SDK 与兼容重试共用现有 5 秒预算，兼容使用有剩余期限的既有执行器。
- 后端提供写入/删除 HTTP 凭据 seam，Tauri 已注入生产 SecretStore；**设置页凭据管理
  尚未接入**，不能据此宣称用户已能在 UI 配置私有仓库认证。
- 当前 UI 没有 fetch 取消按钮；SDK worker 的取消是已测试的底层能力。

## 验证

先添加测试，实际执行得到缺少 network 模块的编译失败，再实现共享 SDK 和生产入口。
测试和构建临时目录均放在 D 盘，未改动用户真实仓库、远程仓库或 Git 配置。

覆盖：

- 空 PATH、Windows GUI subsystem 下的显式管道、真实 smart HTTP 认证及对象传输。
- 默认 remote、all、skipFetchAll、远端删除后的 prune、本地未保存修改保留。
- 错误密码后重试；认证必需与普通网络失败的结构化区分。
- 无响应服务器的硬期限、取消后重试、writer/index 锁不能绕过。
- 重定向目标未收到任何连接；内嵌 secret 拒绝且不回显。
- 超大/错误版本/畸形协议输入；公开 GitHub HTTPS 临时 fetch。
- 生产 GitService 到宿主 worker 链路及凭据加密数据库关闭、重开。

已运行：

```text
cargo test -p deepagent-workspace --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1
cargo test -p deepagent-workspace --test git_sdk_network --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 git_sdk_network_public_https_fetch -- --ignored --nocapture
cargo clippy -p deepagent-workspace --all-targets --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 -- -D warnings
cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_
cargo run -p deepagent-app-core --example git_fetch_acceptance --offline -j 1
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins --offline -j 1
cargo check -p deepagent-cli --bins --offline -j 1
cargo clippy -p deepagent-app-core --lib --offline -j 1 -- -D warnings
cargo fmt --all -- --check
```

结果：SDK **73 pass / 2 默认 ignore**；其中公开 HTTPS 用例显式运行 **1 pass**。
网络用例 **9 pass / 1 默认 ignore**，包含子目录相对 remote 的真实失败再修复。
跨 workspace 的 Git 过滤回归 **50 pass / 36 个库测试程序**，含加密数据库重开用例；
这是过滤回归，不是完整 workspace 全量测试。排除宏包沿用前批 Windows DLL 阻塞限制。
生产调用链在空 PATH 下通过，包含未配置认证的可选兼容提示和受管密码失败不 fallback。
SDK Clippy、Tauri 和 CLI bins check、root fmt 均通过。

AppCore Clippy **未通过**：依赖 `deepagent-runtime/src/loop_engine.rs:55` 的既有
`select_steps: Option<fn(&[String], &[VerificationStep]) -> Vec<VerificationStep>>`
触发 `clippy::type_complexity`，在进入 AppCore lint 前停止。本轮不改该无关 WIP，
不将 SDK Clippy 通过表述为 AppCore 或全 workspace lint 通过。

AppCore 测试编译仍有既有重复 path attribute 警告，Windows 链接仍有既有 LNK4098；
没有为消除它们修改无关模块。日志保存在 `D:/DeepAgent-TestTemp/git-network-p2`，不提交日志。

## 尚未验收和后续

- 尚未完成真实 Tauri 窗口点击、应用退出重启、真实用户私有仓库和 SSH 实连。
- SDK `fetch --all` 各 remote 依次执行，失败/取消时先前已成功的 tracking ref
  更新可能保留；它不是跨 remote 事务。硬终止发生在实际写引用期间的遗留锁恢复，
  还需要后续故障注入验收；不能把无响应阶段取消测试当成全阶段原子性证明。
- 未测试父宿主进程崩溃时对子进程的回收；本批保证的是正常调用期限与取消。
- macOS/Linux 编译及网络认证尚未在实机运行；https 特性在其他平台有 OpenSSL
  构建依赖，本次 Windows 验证不能替代它们。
- P2 仍剩 push/pull 原生迁移、凭据 UI/SSH、DAG 恢复、旧 worktree 迁移与成果引用回收、
  最终串行主分支合并队列和桌面实机验收。
