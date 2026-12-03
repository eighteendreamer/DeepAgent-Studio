# 子代理管理 P2：首批 CLI 执行后端

范围：Windows 本机 Codex app-server、Claude Code SDK 控制协议的任务执行；复用 `task`、子任务记录、`run_events`、审批、后台状态、取消和既有子会话视图。其余五项 ACP CLI 保留目录与缺口查询，本批不声明已经支持执行。安装、卸载、CLI 原生会话恢复和其他平台仍待后续阶段。

## 接入方式

`subagent_discover` 继续读取既有快照。对应后端已接入时返回 `backend_available`；启用且已发现的匹配项返回 `can_request_execution`。认证和当前任务权限仍需执行时检查，查询不能授予权限。

```json
{"action":"inspect","cli_id":"codex"}
```

主模型通过原来的 `task` 调用真实 CLI：

```json
{"cli_id":"codex","description":"检查构建错误","prompt":"检查当前工作区构建失败的原因并返回证据","background":true}
```

`cli_id` 与内部 `subagent_type` 分开，不把 CLI 伪装成内部角色。旧 JSON 请求和已有子任务记录不需要迁移；新增的 Rust 请求字段要求使用结构体字面量的调用方同步补充，仓库内调用已同步。CLI 使用自己的账户及默认模型；不把本系统的主模型配置、API Key 或历史会话自动传给它。可显式选择 CLI 模型，模型选择通过固定参数／协议字段传递，任务内容只走 stdin。

## 生命周期与权限

- P0 服务增加可注入的执行后端。路径只从数据库内已通过版本探测、明确启用且仍存在的安装实例选择；不接受模型提供路径、环境、任意启动参数或安装命令，不因目标失效改走 PATH 或内部代理。
- 外部后端在 `ChatSubagentRunner` 的同一 tracked lifecycle 内运行：沿用子任务 ID、终态、后台 status/cancel、worktree 和 transcript。恢复接口明确拒绝未接入的外部 CLI 原生会话恢复，不会改成内部模型继续执行。
- 首批只接入本机 FullAccess、Direct、无显式沙箱且无自定义权限规则的任务。其他配置在创建 worktree／启动 CLI 前拒绝，保留既有约束；不通过绕开 Sandboxie 或 Windows Sandbox 获得执行能力。后续需要有能力完整映射约束的适配器才能开放更多 profile。
- `allowed_tools`、内部角色、fork、skills、effort 和输出 schema 等尚不能等价映射到外部 CLI 的参数明确拒绝，不静默忽略。
- Codex 的命令／文件批准请求、Claude 的 `can_use_tool` 交给同一个父任务 ApprovalGate。没有 gate 时拒绝；未知 host 权限接口拒绝；Codex 的请求核对 thread／turn 作用域。不返回永久、会话级授权或权限规则修改。
- FullAccess 的自动批准仍由原有 PolicyGate 决定。外部 CLI 自身的配置、规则、MCP 与 hook 由它管理，因此本批不声称能够逐一代替其内置工具执行本系统的细粒度规则。
- 关闭插件或禁用对应 CLI 会取消正在运行的该任务；启用其他 CLI 不影响它。撤销代次避免快速关开后旧任务继续执行，使用现有工具上下文的子取消信号，不取消无关任务或父任务。
- 服务预检、调用期限和退出回收有边界。Windows 启动复用 MCP／LSP 的 `ProcessJob`：暂停创建后归属 Job，再恢复运行；正常结果、错误、取消和超时回收整个进程树。调用 future 被丢弃时，Job 的所有权释放也会终止后代。

## 协议、事件与诊断

- Codex 使用 `initialize → initialized → thread/start → turn/start`，创建 ephemeral thread，收集完成 item 和 `turn/completed`。处理 turn/start 应答之前到达的通知，按 thread／turn 过滤。CLI 请求的是 FullAccess 后端，只有上面的父任务权限准入通过后才会发出相应 sandbox 配置。
- Claude 使用 `--print --input-format stream-json --output-format stream-json --verbose --permission-prompt-tool stdio --permission-mode default --no-session-persistence`，初始化 SDK 控制通道后发送 user 消息，必须收到成功 `result` 才算成功。不传入 `--dangerously-skip-permissions`。
- JSONL 单帧最多 1 MiB、最终结果最多 256 KiB、事件数有上限。断线／非 JSON／错误终态不当作成功。stderr 持续排空并仅保留前 8 KiB，在错误返回前通过统一脱敏器处理。
- 初始化、已完成工具 item 和消息放入现有子会话 Surface，沿用原来的子会话查看和 transcript 持久化；不把外部代理输出插成父模型自己的流式正文。进度展示限定条目数和长度，终态保存既有 summary。
- 本批没有承诺外部 CLI 的所有内部增量、计费、checkpoint／撤销和 resume 已与内部代理等价；不创建第二套 run store 或虚构本系统模型费用。

## 查证依据

- 本地 `借鉴/codex/codex-rs/app-server-protocol/schema/typescript/` 的 InitializeParams、v2 ThreadStartParams、TurnStartParams、UserInput、审批与终态类型。
- 本地 `借鉴/claudecode/restored-src/src/entrypoints/sdk/controlSchemas.ts`、`coreSchemas.ts`、`cli/structuredIO.ts`、`cli/print.ts` 与权限结果 schema；只查证协议，没有复制业务执行代码。
- 本机 Codex `app-server --help` 与 Claude `--help`。两项真实 CLI 的 initialize 握手均通过，未发送 prompt、未发起模型任务。
- 启动与回收复用当前 MCP 的 Windows ProcessJob；运行环境复用 RuntimeBroker，保持用户环境优先、托管 SDK 兜底。

JSONL 的有限适配层属于本地设计。Codex 仓库的 app-server-client 同时依赖其 core、server、登录及配置等完整运行时，不适合作为本系统的轻量客户端直接嵌入；没有引入另一份 Codex 内核。Claude 协议适配也不另装 Node SDK 或绕过原有任务中心。

## 验证记录

TDD 首次验证缺少后端类型时失败；随后复现快速关开 CLI 导致旧任务未撤销的问题，并补充撤销代次修复。合成 CLI 只交换测试数据，权限请求不执行真实命令，不调用模型；它会启动自己的休眠子进程用于验证回收。

最终验证：

- AppCore 协议／CLI 底层 8 项、整个 `subagent_runner` 60 项、正常主运行注册 1 项通过；子代理模块另有 1 项既有用例保留忽略。
- AppCore 集成：P0 目录 5 项、P1 查询 12 项、执行与撤销 5 项通过。本机版本扫描用例保留忽略，没有重复探测正式环境。
- 两项依赖 Python 的合成进程验收在常规测试中明确忽略，并通过 `cargo test -p deepagent-app-core --test agent_cli_process --offline -j 1 -- --ignored --nocapture` 显式运行通过：两种 CLI 的 stdin/stdout 回合、断线、超长输出、stderr 脱敏，以及取消／超时／future 丢弃后的后代进程退出。
- 首轮进程验收的 5 秒就绪预算不足。最终观测到测试冷启动约 7.27 秒、后续热启动约 0.36 秒，因此调整的是合成测试的就绪预算；没有延长产品任务超时。测试使用单独创建的冷 RuntimeBroker，不把这个耗时当成共享预热 broker 下的生产延迟结论。
- Builtins CLI 路由集成 2 项和原有 task 相关单测 12 项通过。
- 合计 **107 项不同的相关 Rust 测试通过**，重复运行不重复计数；完整 workspace 和 clippy 门禁本轮未重跑，不能宣称全仓库通过。
- 前端 `pnpm build` 通过：947 项检查、TypeScript 和 Vite。Tauri `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1`、`cargo fmt --all -- --check` 和暂存 diff 检查通过。
- 两项本机真实 CLI 的 initialize 握手通过；没有发送 prompt。尚未验证本机账户执行真实模型任务、更多权限 profile、CLI 原生恢复或新桌面进程中的完整交互。

仍有既有的重复属性、Windows LNK4098 和前端 chunk 大小等构建提示。运行日志和真实握手脚本只保留在 D 盘 target 目录，不提交，不修改正式用户 CLI 开关与账户配置。与本轮无关的工作区改动继续保留，`run_assembler.rs` 只提交本轮的权限准入字段。
