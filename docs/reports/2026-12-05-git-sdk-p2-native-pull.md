# Git SDK P2：原生 fast-forward pull

日期：2026-12-05。接续 [原生 push](2026-12-05-git-sdk-p2-native-push.md)。

## 实现范围

Tauri 的 `git_pull_update` 保留原有 command、DTO 和调用方，HTTPS/本地仓库改用
git2-rs。仍然只允许 `--ff-only`：不产生 merge commit、不 rebase、不 reset 用户分支，
本地领先或远端回退到祖先时保持本地分支不动。清理了已无调用方的旧执行包装函数。

复用已有 SDK 网络 worker、SecretStore、写锁和 GitContextMutation。没有新增网络协议
操作、后台服务、凭据库或前端路由。本轮不改 GPUI，也不改 UI 样式。

## 查证与 TDD

查证 git2-rs 0.21.0 的 `examples/pull.rs`、`transaction.rs`、`build.rs`、branch/upstream
API 和 libgit2 checkout 实现。官方示例包含先移动分支再 force checkout 的简化做法，
不能直接用于生产的本地文件保护。

**本地设计**：将“下载”和“应用快进”分开。

1. 准备时记录当前分支、commit、上游引用、merge ref 和完整 endpoint。
2. 下载继续使用已有可终止 fetch worker；认证、TLS、重定向和期限不另写一套。
3. 本地应用在已有 Tauri blocking executor 中执行，不进入可被网络超时杀掉的进程。
   获取 SDK 写锁及 HEAD、本地分支、上游引用的 libgit2 transaction 锁后重新校验。
4. 验证祖先关系、目标 checkout 属性和 dry-run 冲突，再 safe checkout；显式设置
   `overwrite_ignored(false)`。准备好引用更新后才写文件，检出成功后提交分支更新。
   transaction 的文件/引用更新不是整个文件系统的原子事务，不作这种保证。

先添加测试并实际得到缺少 FastForwardPull 的编译失败。另一个真实失败用例证明：
只检查当前 dirty paths 无法识别远端新增 `.gitattributes` 的过滤器。修复后使用
libgit2 原生属性解析器和仅驻内存的目标 index 检查，既不手写属性语法，也不改实际暂存区。

## 保护与兼容

- 开始和应用前都检查 detached、merge/rebase、脏文件、暂存修改及冲突。
- 下载期间发生文件编辑、commit、切分支、改上游或改远端地址，停止应用并保留内容。
- 不覆盖 ignored/untracked 碰撞；关联 worktree 仅更新自己的分支和文件。
- 原生路径拒绝 sparse checkout、split index、子模块 checkout、LFS/外部过滤器、
  working-tree encoding 和需要执行的 checkout/merge/reference hooks。
  属性检查有 100000 文件上限，超限明确拒绝，不把不完整扫描当成功。
- 文件更新前锁定引用，已有 ref lock 时不先改文件；成功后 HEAD/分支 reflog 与 index
  对齐目标 commit。
- SSH/git transport 保留原有可选 CLI 兼容。缺少认证时，只有下载阶段可以尝试现有
  Git credential manager；在兼容重试前重新确认本地状态没有变化。
  受管密码错误、checkout 失败或分叉不会换身份、重试合并或强制覆盖。
- 原来的 5 秒预算约束网络阶段；进入本地 checkout 前检查预算。进入后让本地操作自行
  完成或报告错误，不为保持 5 秒返回而强杀文件更新。
- checkout 或最终引用更新失败会明确区分阶段，提示检查仓库后再重试；不自动回滚
  可能混入用户编辑的文件。
- 本地快进被拒绝时，fetch 已成功下载的对象、tracking refs 和 FETCH_HEAD 可以保留；
  不将本地文件未更新描述成全部 Git 元数据回滚。

## 验证

新增 9 项 pull 用例，覆盖普通快进和重复运行、HEAD reflog、脏/暂存/untracked/ignored
文件、分叉、远端回退、下载期间修改、上游/地址替换、多个 merge refs、锁、稀疏设置、
hooks、目标过滤器、真实 smart HTTP 认证失败后重试，以及关联 worktree 隔离。

生产验收在空 PATH 子进程中调用实际 GitService：脏文件拒绝、成功更新文件、behind
归零、重复运行已是最新；fetch/push 的原有验收继续保留，并补 pull 的认证兼容和错误
凭据不 fallback。测试的 hard reset 仅用于自有临时 fixture，不用于生产 pull。

```text
cargo test -p deepagent-workspace --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1
cargo clippy -p deepagent-workspace --all-targets --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 -- -D warnings
cargo test -p deepagent-workspace --test git_sdk_network --features git-network-worker --target-dir target/git-sdk-p1/build --offline -j 1 git_sdk_network_public_https_fetch -- --ignored --nocapture
cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_
cargo run -p deepagent-app-core --example git_fetch_acceptance --offline -j 1
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --bins --offline -j 1
cargo check -p deepagent-cli --bins --offline -j 1
cargo fmt --all -- --check
```

SDK **89 pass / 2 默认 ignore**，网络用例 **25 pass / 1 默认 ignore**，公开 HTTPS
用例显式执行 **1 pass**。SDK all-targets Clippy、Tauri/CLI bins check 和 root fmt 通过。
跨 workspace 的 Git 过滤回归 **51 pass / 36 个库测试程序**；这是针对 Git 的过滤回归，
不是 workspace 全量测试。排除宏包沿用前批 Windows DLL 加载阻塞的限制。
生产调用链按最终代码在空 PATH 下完成 fetch/push/pull 验收。
构建、日志和临时仓库均在 D 盘，没有修改真实仓库、系统 Git 配置或真实凭据。

## 尚未完成的验收

- 整个文件更新期间的断电/进程崩溃、磁盘写满、外部程序在最终写入窗口修改文件或
  index，尚未做完整故障注入和自动恢复。safe checkout 不能等同于文件系统事务，
  极端 I/O 故障仍可能留下部分文件更新；错误路径不谎报成功。
- 真实 Tauri 点击/重启、真实私有 HTTPS/SSH、macOS/Linux 实机未验收。
- 本轮没有重跑 AppCore 全量 lint；上批记录的 6 处既有问题保留，不能将 SDK lint
  通过表述为 AppCore 或 workspace 全量 lint 通过。
- P2 仍剩凭据设置界面/SSH、恢复治理、旧 worktree 与成果引用治理、最终合并队列和
  桌面实机验收。本批完成原生 pull，不代表整个 P2 完成。
