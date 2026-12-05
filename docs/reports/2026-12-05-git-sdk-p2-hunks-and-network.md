# Git SDK P2：代码块暂存与独立网络验证

日期：2026-12-05。接续 [P2 第一批](2026-12-05-git-sdk-p2.md)。

后续已迁移子代理 provider 的 worktree 生命周期，详见 [worktree 批次](2026-12-05-git-sdk-p2-worktrees.md)。
下文阶段边界记录本批次交付时的状态。

## 生产变化

`GitService::apply_hunk` 已收敛到共享 `WriteRequest::ApplyHunk`，移除旧 CLI stdin
执行链和手写 patch 路径解析。既有 command、DTO、前端和权限入口保持兼容。
返回值中的 `git apply --cached` 仅作操作展示，实际不启动 Git。

原生实现复用写锁、GitContextMutation、hooks/filters 与索引冲突保护：

- libgit2 解析 patch，核对单文件、字面量路径、普通文本模式、坐标及原始行字节。
- 拒绝过期、越界、`.git`、重复坐标、跨文件、空 hunk 和超过 4 MiB 预算的补丁。
- 对完整当前 SDK diff 使用 hunk callback 选择，保留前序未选 hunk 的行号偏移语义。
- 取消暂存使用 SDK 反向 diff，不自行反转 unified patch 字符串。
- 无末尾换行标记仅用于内容比较归一化；实际应用仍交给 libgit2。
- untracked diff 的完整 SDK Patch 原始字节经 SDK parser 转为 Added delta 后应用。
- 仅写 Index，不修改工作文件；固定 libgit2 的 index writer 在全部选中 hunk 成功后提交。

依据是当前固定 `git2 0.21.0`、`libgit2 1.9.7` 的 apply、patch、diff API 与 `apply.c`，
以及前端现有 buildSingleHunkPatch 的传输形状。

## TDD 与验收范围

先添加未实现入口和真实仓库测试：首轮正向 2 项因未实现失败，负向 2 项通过；随后实现，
补齐 CRLF 等边界。新增 5 项覆盖多 hunk 偏移、保留其他暂存、过期/跨文件拒绝、失败不写半个索引、
首次提交前的新增/删除、无末尾换行、CRLF/LF，以及中文、空格、方括号路径。
AppCore 现有清空 PATH 的子进程服务测试新增 hunk 暂存/取消往返，确认工作文件不变。

## 独立网络验证

仅 `tools/git-sdk-probe` 增加可选 `network = [git2/https, git2/ssh]`，生产特性未改。
本地 HTTP→CGI 桥为本地测试设计，用 Git 官方 http-backend 提供参考服务，
不是第二个生产后端。仅服务端需要开发机 Git；客户端独立进程 PATH 为空，实际断言无法启动 Git。
测试自建仓库与合成认证不使用用户账号，隔离本地 HTTP 测试的代理和配置，服务仅绑定回环地址。
子进程超过 45 秒则终止自己的测试进程。

已验证推送、克隆、非快进拒绝、拉取最新 OID、错误密码拒绝、取消时不更新跟踪引用，
以及取消后重新创建 Remote 句柄再拉取。初次验证发现复用被取消的 Remote 返回 invalid response；
重建操作级句柄后通过。生产适配必须保留这个生命周期边界。
公开 GitHub HTTPS 引用查询单独通过，保留默认 TLS 验证，不克隆、不推送、不使用账号。
SSH 仅确认 Windows 编译支持，未进行真实握手、私钥、agent 或 known_hosts 验收。

## 阶段边界

P2 尚未全部完成。生产 fetch/pull/push、凭据安全存储、签名/hooks 支持、完整取消与恢复，
普通会话和子代理 worktree 生命周期及集成队列仍需推进。未迁移入口的 CLI 实现暂时保留，
远程与受限执行器不得改读宿主机仓库。本轮无 Tauri/TypeScript 契约或 UI 修改，未重打包桌面。

构建、日志和临时仓库位于 D 盘。未修改用户 Git 配置、应用数据库或真实远程仓库。

## 验证结果

- 根工作区 `cargo fmt --all -- --check`：通过。
- `cargo test -p deepagent-workspace --offline -j 1`：48 通过、1 项原有忽略。
- workspace crate 的 `cargo clippy --all-targets --offline -j 1 -- -D warnings`：通过。
- 独立 probe 默认 `run.ps1`：格式、Clippy、27 项测试通过。
- probe `--features network` 全套：28 通过、1 项公开 HTTPS 默认忽略。
- 公开 HTTPS `--ignored` 单独运行：1 通过。
- 最新 HTTP fixture 配置隔离后网络测试：1 通过、1 默认忽略；network all-target Clippy 通过。
- AppCore/builtins 的 `--lib git_` 回归：33 通过；存在既有重复属性和 MSVC 默认库链接警告。
- 最终源码 `cargo test -p deepagent-app-core --test git_sdk_p2 --offline -j 1`：2 通过，包含 PATH 为空的 hunk 往返。
- `cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_`：36 个测试程序正常退出，47 通过、0 失败。
  数量比第一批少 3 项，因为删除了已被 SDK 真实仓库测试替代的旧手写 parser 单元测试；
  仍排除 P1 已记录的 Windows DLL 加载失败宏包，并非完整工作区全量验收。

完整结果以本轮最终交付记录为准；过滤的 Git 回归不等于完整工作区所有测试通过。
