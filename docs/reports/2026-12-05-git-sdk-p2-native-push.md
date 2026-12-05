# Git SDK P2：生产 push 与唯一目标绑定

日期：2026-12-05。接续 [生产 fetch](2026-12-05-git-sdk-p2-native-fetch.md)。

## 范围与复用

Tauri 已启用的原生网络边界增加普通 push。保留 `git_push`、push preview、风险扫描、
批量提交上传的调用方与 DTO；不新增 UI、审批机制、凭据库、进程监督器或 Git 工具。
`GitService::push` 仍先检查 detached、merge/rebase、upstream、ahead/behind，
之后调用共享 SDK 网络 worker。未启用原生网络的其他宿主保持兼容，本轮不修改 GPUI。

fetch、push 共用认证、endpoint 校验和进程生命周期。内部 stdin/stdout 协议升级为版本 2，
增加有类型的操作与结果；宿主与 worker 来自同一可执行文件，旧格式 fail closed。
这不是对外 harness/Tauri 协议变更。

AppCore 仅增加已有 git2-rs 的 dev dependency，用于测试仓库及服务器准备；没有增加
新的生产依赖或要求用户安装 Git。构建、日志与临时仓库均在 D 盘。

## 查证和 TDD

依据固定 git2-rs 0.21.0 的 `remote.rs`、`remote_callbacks.rs`、`refspec.rs`、
`repo.rs`，以及 libgit2 1.9.7 的 `remote.c`、`push.c`、`transports/local.c`。
先添加测试并实际得到缺少 PushRequest、push_plan 和 worker.push 的编译失败，再实现。

发现并复现两个重要行为：

1. `Remote::push` 在服务端拒绝某个引用时可能返回 `Ok`。测试服务器通过
   `receive.hideRefs` 拒绝目标引用：直接 convenience call 返回 `Ok`，新 worker
   必须检查 `push_update_reference`，并返回失败。测试未运行自定义服务端 hook。
2. `pushurl != url` 时，本地 transport 的连接使用 pushurl，但上传代码打开
   `push->remote->url`。最初的用例真实失败：推送报告成功，目标仓库却没有引用。
   查源码确认后，统一将每次操作绑定到已验证 endpoint 的匿名 Remote；既不修改
   用户 config，也不在不同 transport 中添加不同目标选择规则。该用例随后通过。

匿名 Remote 不自动维护原有命名 remote 的 tracking refs，因此按原 fetch refspec
映射更新 `refs/remotes/` 下的引用，使用 compare-and-swap 保留外部并发更新。
这部分是**本地设计**：以 libgit2 `git_push_update_tips` 的映射行为为依据，增加写入
范围约束与 CAS。未将任意映射转换为不受控的本地分支写入。

## 已实现的行为

- 使用用户配置的 pushurl，否则使用 fetch URL；多目标配置明确拒绝，避免静默漏推。
- 推送源固定为请求捕获的 commit OID，目标固定为 `refs/heads/<branch>`。
  不接受强推、删除、tag 或任意 refspec；worker 在共享写锁下再次检查源和地址。
- 使用不带 `+` 的普通推送，非快进由 SDK/远端拒绝，不覆盖远端历史。
- 推送成功只在服务器确认目标引用后返回；拒绝文本可能含秘密，不原样回显。
- 成功后更新对应 tracking refs，使状态查询和 push preview 的 ahead 归零。
  workdir、index 和本地 HEAD 不因推送改变。
- 认证复用上一批的 SecretStore、完整 endpoint 匹配、重试预算、stdin 管道、
  TLS 默认校验和禁止重定向策略。推送地址凭据和拉取地址凭据按实际 endpoint 隔离；
  后端支持分别设置和清除，尚未加入凭据设置页面。
- SSH/git transport 仍走可选 CLI 兼容。缺少受管认证且在上传前遇到认证挑战时，
  保留原有 Git credential-manager 兼容；受管密码被拒绝后不更换身份。
  原生与兼容共用原来的 5 秒期限，兼容分支也固定已捕获的源 OID。
- 超时、取消和进程异常后不会自动重推，提示远端结果可能未知、应先校验。
- 防止再次应用 URL rewrite 改变已验证目标；拉取回归沿用同一认证实现。

## 验证与限制

网络测试覆盖：pushurl、普通创建和快进、重复推送、非快进、真实 smart HTTP
认证与拒绝、原始 SDK 返回 Ok 的服务端拒绝、过期源/地址、跨目标凭据、
链式 URL rewrite、强推/refspec 拒绝、多目标拒绝、writer 锁、detached、超时/取消。

生产验收程序在空 PATH 子进程中调用 GitService，验证推送目标、ahead 归零、
再次 preview 显示 nothing to push、本地编辑保留、认证兼容及受管失败不 fallback。
对用户仓库、真实凭据、外部远端均未执行写操作。

已运行的验证命令：

```text
cargo test -p deepagent-workspace --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1
cargo test -p deepagent-workspace --test git_sdk_network --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 git_sdk_network_public_https_fetch -- --ignored --nocapture
cargo clippy -p deepagent-workspace --all-targets --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 -- -D warnings
cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_
cargo run -p deepagent-app-core --example git_fetch_acceptance --offline -j 1
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins --offline -j 1
cargo check -p deepagent-cli --bins --offline -j 1
cargo clippy -p deepagent-app-core --lib --offline -j 1 --no-deps -- -D warnings
cargo fmt --all -- --check
```

SDK **80 pass / 2 默认 ignore**；网络用例 **16 pass / 1 默认 ignore**；公开 HTTPS
用例已显式运行 **1 pass**。SDK all-targets Clippy、Tauri/CLI bins check、root fmt 通过。
跨 workspace 的 Git 过滤回归 **51 pass / 36 个库测试程序**，覆盖加密数据库重开和 pushurl 凭据隔离；
它不是完整 workspace 全量测试。排除宏包沿用前批 Windows DLL 加载阻塞的限制。
测试编译存在既有重复 path attribute 和 LNK4098 警告，不修改无关代码消除告警。

AppCore Clippy 未通过：6 处现有告警分别为
`mcp_preparation/server_startup.rs:198` 的复杂类型、`service.rs:478/497` 的 needless borrow、
`subagent_view.rs:302` 的单字符 push_str、`computer_control/native/windows.rs:64` 的相同分支、
`computer_control/native.rs:119` 的 chunks_exact 新版 lint。本批没有修改这些文件，
不将 SDK Clippy 通过表述为 AppCore 或整个 workspace lint 通过。

尚未完成：真实 Tauri 点击/重启、真实私有 HTTPS 和 SSH 实连、macOS/Linux 实机；
实际已上传但回报丢失的故障注入、父进程崩溃回收、引用写入中途强杀恢复。
取消和期限测试不能证明远端操作回滚。远端接受后本地 tracking CAS 失败会明确报告
“远端已接受、本地状态更新失败”，不能把它解释成远端没有写入。

P2 仍剩原生 pull、凭据 UI/SSH、DAG 恢复、旧 worktree/成果引用治理、最终串行合并队列
和桌面实机验收。本批不代表整个 P2 完成。
