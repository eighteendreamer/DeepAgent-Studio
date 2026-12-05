# Git Rust SDK：独立验证工程

只用于可执行验收，不被任何生产 crate 引用；生产迁移单独在共享 SDK 边界推进。
完整结论见 [P0 报告](../../docs/reports/2026-12-05-git-sdk-p0.md)。

后续独立研究增加 `tests/without_git.rs`，验证无可解析 Git 可执行文件时的本地版本管理、
用户配置读取、worktree 配置和签名边界，见 [无 Git 依赖研究](../../docs/reports/2026-12-05-git-sdk-without-git.md)。
同一脚本现运行原有 19 项与新增 8 项，共 27 项；父进程的 CLI 对照仍需要开发机安装 Git。

## 运行

从仓库根目录执行（需要 Rust MSVC 工具链、C 编译工具及 Git CLI）：

```powershell
# 首次下载固定依赖；之后可省略 -Fetch，离线复测。
./tools/git-sdk-probe/run.ps1 -Fetch
```

脚本依次检查格式、执行 Clippy（警告视为错误）、运行真实仓库测试。
构建产物、编译临时文件、测试仓库和日志位于仓库根目录的
`target/git-sdk-probe/`；在本机即 D 盘。脚本退出时恢复环境变量。
测试仓库由 `TempDir` 回收，日志和编译缓存保留供检查；不访问用户应用数据库。
Cargo 下载仍使用既有 registry 缓存，不修改全局 Cargo 或 Git 配置。

本工程有独立 `[workspace]` 和锁文件，避免更新主工程已有的 WIP 锁文件。
运行验证后的日志位于 `target/git-sdk-probe/{fmt,clippy,green}.log`。

## 范围与约束

- 固定 `git2 = 0.21.0`，关闭默认特性，启用 `vendored-libgit2`。
- 实测绑定 `libgit2 1.9.7`，不能把上游开发分支的 API/版本说明套到此版本。
- 仓库初始化、worktree、状态、提交、快照、合并、引用及本地远程传输使用 SDK。
- Git CLI 仅作为独立对照；hooks 用例还在临时仓库中执行一次 CLI 空提交，证明 hook 自身有效。
- 编译失败的合并样例是预期断言：验证无文本冲突仍可能存在语义错误。
- 快照、合并辅助函数仅证明原语组合可行，不是生产权限、审批、恢复或调度服务。
- 默认不启用 HTTPS/SSH，因此默认的本地 bare 测试不代表网络认证已通过。
- 部分用例有意记录危险的 SDK 原始行为，只操作测试自建仓库。

## 可选网络验证

`network` 特性仅在此独立工程启用 `git2/https` 和 `git2/ssh`，不改变生产依赖。
复用上述 D 盘构建目录后运行：

```powershell
$env:CARGO_TARGET_DIR = 'D:/code/DeepAgent-Studio/target/git-sdk-probe/build'
$env:TEMP = 'D:/code/DeepAgent-Studio/target/git-sdk-probe/tmp'
$env:TMP = $env:TEMP
cargo test --manifest-path tools/git-sdk-probe/Cargo.toml --features network --offline --locked -j 1
# 显式运行只读公开 HTTPS 引用查询，需要互联网；不使用用户账号。
cargo test --manifest-path tools/git-sdk-probe/Cargo.toml --features network --test network sdk_public_https --offline --locked -j 1 -- --ignored
```

Windows 开发机网络特性全套为 28 项通过、1 项公开 HTTPS 默认忽略；公开 HTTPS 已单独运行通过。
网络客户端在 PATH 为空的独立进程中运行，并断言不能启动 Git。HTTP 参考服务仅绑定回环地址，
由开发机 Git `http-backend` 服务测试自建 bare 仓库，使用合成认证；这个服务端依赖不属于客户端。
测试覆盖推送、克隆、非快进拒绝、拉取、错误密码，以及取消后重建操作级 Remote 句柄再拉取。
HTTPS 保留默认 TLS 验证。SSH 特性只验证编译，尚未验证 SSH 实连、私钥、agent 或 known_hosts。
详细边界见 [P2 hunk 与网络报告](../../docs/reports/2026-12-05-git-sdk-p2-hunks-and-network.md)。
