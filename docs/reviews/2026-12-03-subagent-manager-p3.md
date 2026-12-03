# 子代理管理 P3：共用 ACP 执行后端

后续真实发行版、桌面和默认并发验收见 [2026-12-04 验收记录](2026-12-04-subagent-manager-p3-acceptance.md)。下文保留首次实现时的验证范围。

## 范围

Gemini CLI、Grok Build、Qwen Code、Kimi Code、MiMo Code 复用一个 ACP 客户端，接到原有 `task.cli_id` 路径。插件、CLI 启用开关、数据库发现快照、需求筛选、父任务审批、子任务记录、取消、进程树回收与 transcript 均沿用 P0–P2；不新增任务中心或单独的工具注册表。

本轮不安装真实 CLI、不修改用户登录及配置，不开放安装／卸载、原生会话恢复或其他操作系统的进程后端。

## 协议与启动

使用 ACP 官方 Rust SDK `agent-client-protocol = 5.6.1`，关闭默认特性，只使用 stable v1。协议类型、双向 RPC、请求关联与通知顺序由 SDK 负责；本地适配只负责受限 stdio、已有执行生命周期和业务投影。SDK 许可证为 Apache-2.0，声明的最低 Rust 为 1.88，与工作区一致。

| CLI ID | 固定启动参数 | 认证边界 |
| --- | --- | --- |
| `gemini` | `--acp` | 沿用 CLI 自身已有认证；缺少 API Key／登录时返回认证错误 |
| `grok-build` | `agent stdio` | 沿用 Grok 已配置账户；不加自动批准参数 |
| `qwen-code` | `--acp` | 沿用 Qwen 已有配置；不代为认证 |
| `kimi-code` | `acp` | 面向提供该子命令的当前 CLI；不把旧版 Python CLI 视为兼容保证 |
| `mimo-code` | `acp` | 沿用 MiMo 自身配置；其内部 HTTP 服务由 CLI 管理 |

启动路径仍只取数据库中已探测成功、用户启用且存在的安装实例，提示词只通过 stdin 发送。没有兼容参数回退、PATH 替换或偷偷改用内部模型。

执行顺序为 `initialize → session/new → session/prompt`。只收集本次 session 的文本增量及工具进度，只有 `end_turn` 返回成功；取消、拒绝、token 上限、断线和协议错误都不把半截答案当作成功。多个工具更新按工具 ID 去重计数。

显式模型选择只接受 agent 在 `configOptions` 中声明的 model/select 选项，并用 `session/set_config_option` 设置；支持分组／非分组选项。未声明该能力的版本会明确报 `ACP_MODEL_UNAVAILABLE`，不会忽略选择。默认不指定模型，沿用 CLI 配置。

## 权限、边界与诊断

- 保留 P2 的本机 FullAccess、Direct、无显式沙箱和不可映射自定义规则的准入要求；版本探测和后端已实现不等于当前账户执行就绪。
- `session/request_permission` 核对 session，再交给原有父任务 ApprovalGate。批准只选择 `allow_once`；拒绝选择 `reject_once` 或取消，不升级为永久授权。只有永久允许选项时直接取消，不打无效审批。
- 不声明宿主文件读写、终端、交互登录等未实现的客户端能力。反向宿主调用由 SDK 拒绝，不开第二条绕过权限的文件／命令执行通道。CLI 自身的本地工具、hooks、MCP 和配置仍由它管理，与 P2 一样不声称覆盖其所有内部操作。
- 不发送 `authenticate`、不启动登录窗口，不读取 token 文件。认证错误包含受限的认证方式 ID，提示用户在对应 CLI 完成认证。
- 共用 JSONL 单帧 1 MiB、结果 256 KiB、10 万帧、1024 个工具 ID 的预算。损坏 JSON、非 UTF-8、超长和半帧 EOF 明确失败；stderr 持续排空、保留前 8 KiB 并脱敏。
- 取消／超时／禁用沿用原有子取消信号与 Windows ProcessJob。正常、错误和 future 丢弃均回收所拥有的进程树。

## 一手依据

查证文件保存在 D 盘 `target/agent-cli-p3-reference/`，不提交上游源码和运行日志。

- [ACP 官方 Rust SDK](https://github.com/agentclientprotocol/rust-sdk)：5.6.1 的 `examples/yolo_one_shot_client.rs`、`concepts/ordering.rs`、v1 schema 和 transport 定义。
- [Gemini CLI](https://github.com/google-gemini/gemini-cli)：ACP mode 文档、ACP server 的认证与客户端 capability 分支。
- [Grok Build](https://github.com/xai-org/grok-build)：`grok agent stdio` 测试启动器与 ACP 测试客户端。
- [Qwen Code](https://github.com/QwenLM/qwen-code)：ACP bridge 文档及 `qwen --acp` 子进程入口说明。
- [Kimi Code](https://github.com/MoonshotAI/kimi-code)：README、`kimi acp` 参考与认证方式实现；不沿用旧版命令假设。
- [MiMo Code](https://github.com/XiaomiMiMo/MiMo-Code)：`acp` CLI 入口与 agent 的能力协商。

## 验证

TDD 红阶段已记录缺少 `run_acp` 的编译失败。合成 peer 只交换测试数据，不调用模型、不执行真实工具、不更改正式用户数据库或 CLI 开关。真实 CLI 账户及模型调用需要安装对应 CLI 后单独验收，不能用模拟测试代替。

本轮已运行：

- `cargo test -p deepagent-app-core --lib --offline -j 1 agent_cli`：18 项通过，包括 9 项共用 ACP 测试与既有 Codex／Claude 协议回归。
- `cargo test -p deepagent-app-core --lib --offline -j 1 subagent_runner -- --test-threads=1`：60 项通过、1 项原有 H-114 忽略。
- `cargo test -p deepagent-app-core --offline -j 1 --test agent_cli_catalog --test agent_cli_query --test agent_cli_execution --test agent_cli_process -- --test-threads=1`：22 项通过；本机版本扫描 1 项、需 Python 的进程测试 2 项在普通运行中明确忽略。
- `cargo test -p deepagent-app-core --test agent_cli_process --offline -j 1 -- --ignored --test-threads=1 --nocapture`：上述 2 项进程验收显式运行通过；七种启动配方均完成合成 stdio 回合、断线／超长输出／stderr 脱敏；Codex 与 ACP 的取消、超时和 future 丢弃均验证后代进程退出。
- 合计 102 项不同的相关 Rust 测试通过，重复运行不重复计数。`cargo fmt --all -- --check` 通过。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 通过，确认 Tauri 后端可编译。

默认并发执行整个 `subagent_runner` 时曾有 5 项限时／取消相关断言失败；串行完整复测 60 项全部通过，未修改产品超时、断言或这些既有测试。该结果保留为测试并发稳定性限制，不能表述为默认并发门禁通过。

当前 PATH 和常见安装目录未找到五类 ACP CLI，所以尚未执行真实账户握手／模型任务，不声明七个产品的所有版本均已验收。完整 workspace、全特性 clippy 和桌面交互本轮未重跑；没有改动前端组件、Tauri command 或 UI DTO。构建仍有原有重复 `#[path]` 属性及 LNK4098 提示。编译产物与日志保留在 D 盘 `target`，不提交。
