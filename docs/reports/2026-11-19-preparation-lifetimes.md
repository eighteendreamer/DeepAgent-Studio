# 请求准备的生命周期核查

## 结论与范围

本报告对照本地 DeepSeek Harness、天枢 Harness 和 Codex 源码，区分两个问题：向供应商发送哪些上下文，以及发送前在本地构造哪些资源。发送完整历史并不要求每轮重新初始化服务；也不能仅凭全量历史认定第三方适配错误。

当前核查延续 H033 的真实计时。四场景系统准备为 929～2439 ms，工具准备五段累计约 211～342 ms；模型绑定为 1～29 ms。首次登录、向导不计入。各阶段存在包含关系，不能把事件间隔全部相加。

本轮不调整远程连接、供应商路由、思考参数、审批或沙箱语义，也不引入第二套工具注册表或运行链。

## 参考源码事实

| 项目 | 稳定生命周期 | 仍按轮次执行的工作 | 边界 |
| --- | --- | --- | --- |
| DeepSeek Harness | `ToolsService` 持有注册定义、执行器与 ScopedLayers；`SystemPrompt` 持有各层 provider | `agent.ts::preStep` 仍调用 `tools.resolve` 和 `systemPrompt.assemble`，解析当前激活状态；`refreshContext` 只刷新 runtime context | 不应把长期注册与每步权限/激活判断混为一谈 |
| 天枢 | 创建 agent 时构造 `PromptEngine`、静态 system prompt 和 `RuntimeHookPipeline`；缓存 frozen render state、appendix | 工具续写复用当前用户消息冻结的 appendix；新用户边界/显式失效刷新；请求仍构造 tools 和完整 messages | 静态数据可以复用，volatile 数据需有更新边界 |
| Codex | `SessionServices` 持有 MCP runtime、handler cache、hooks、skills/plugins manager 和 session ModelClient | 请求仍可 `build_tool_router`；StepContext/TurnContext 绑定当前轮次和实时 grant | 长期 services、turn snapshot 与 request projection 分层；不能缓存旧授权 |

主要本地依据：

- `借鉴/deepseek-harness/packages/core/agent-loop/src/agent.ts`：`preStep`、`toolsChanged`、`buildRequest`。
- `借鉴/deepseek-harness/packages/core/tools/src/index.ts`：`ToolsService`、`resolve`、`ResolvedToolSet.view`。
- `借鉴/deepseek-harness/packages/core/system-prompt/src/index.ts`：`SystemPrompt`、`refreshContext`、`assemble`。
- `借鉴/deepseek-harness/packages/core/session/src/request-header.ts`：header 比较依然检查工具 schema，不是无成本复用。
- `借鉴/Tianshu-harness/src/prompt/engine.ts`：构造时 `buildSystemPrompt`、用户边界冻结、`buildOaiToolDefinitions`、`invalidateFreshCache`。
- `借鉴/Tianshu-harness/src/agent/loop.ts`：构造时 `createRuntimeHooksPipeline`；配置 watcher 更新禁用项。
- `借鉴/Tianshu-harness/src/agent/runtime-hooks.ts`：持有 handler 列表，每次派发检查启用状态。
- `借鉴/codex/codex-rs/core/src/state/service.rs`：`SessionServices`。
- `借鉴/codex/codex-rs/core/src/session/turn.rs`：请求构造 tool router。
- `借鉴/codex/codex-rs/core/src/client.rs`：session/turn client 边界以及增量请求前置条件。

### Hook 不能直接整体跨轮缓存

天枢的内置 `RuntimeHookPipeline` 是长期对象，但外部 Hook host 的 `submit` 仍调用 `loadHooksConfig`，读取当前可信项目的配置；不是所有 Hook 数据只读取一次。`ExternalHookHost` 独立管理 runtime/run 所有权、取消与子进程回收。

本系统 `hook_assembly.rs::assemble_run_hooks` 每轮组装策略和扩展包装，其中包含当前模型、registry、权限、plan、事件 sink 弱引用、usage owner、运行环境和输入作用域。`ProjectHookTrust` 在派发时仍读取实时 grant，使撤销对已注册 Hook 生效。直接缓存整份 HookRegistry 会带入旧 run 绑定，不能照搬。

可以另行评估稳定 Hook 定义/解析结果的复用；必须以配置版本与信任状态为边界。H033 中 `registry_ready → hooks_registered` 约 100 ms 的事件间隔还包含组装、上下文准备和日志，不能将其全部称为 Hook 纯执行耗时。本轮不改变 Hook 刷新语义。

## 无状态请求与第三方模型

[DeepSeek 多轮对话文档](https://api-docs.deepseek.com/guides/multi_round_chat)说明其标准接口不保存会话状态，调用方需提交此前消息。[Anthropic Messages 示例](https://platform.claude.com/docs/en/api/messages-examples)同样采用客户端提交历史的多轮方式。

OpenAI Responses 有可选的 [conversation state](https://developers.openai.com/api/docs/guides/conversation-state)，但兼容第三方是否支持这些能力必须单独验证。Codex 的 WebSocket 增量路径要求其他请求属性一致、输入严格延长，以及可用的 previous response id；鉴权 owner 变化还会丢弃连接和增量状态。

[Prompt caching](https://developers.openai.com/api/docs/guides/prompt-caching)依赖相同前缀，是服务端复用计算，不等于客户端任意省略历史。本系统三种 codec 当前使用完整请求，不能为了减少本地组装而直接删除历史、工具、系统提示词，或假定第三方已经持久化它们。

## 本系统可验证的重复工作

本系统已有部分正确的复用边界：`system_prompt.rs::system_prompt_base` 用 OnceLock 保存进程级静态前缀；`RunAssembler` 构造一次当前 run 的上下文后交给 ModelAgent，工具续写沿用这份运行上下文。`context_runtime.rs::build_run_context` 仍按新 run 读取当期项目指令、权限、MCP/Skill 目录和动态工作区事实。不能把这些阶段描述成每个工具 step 都重新安装全部资源。

`tool_runtime.rs::register_skill_tool` 每轮在 SkillsService 锁内执行 `Arc::new(manager.registry().clone())`，深拷贝所有 Skill 内容与资源元数据。`prepared_chat.rs::prepare_chat_tools` 随后从这份冻结 registry 再枚举所有 Skill 并计算 catalog hash。稳定数据的构造成本被放到了每轮准备中。

SkillsService 已是注册数据的长期 owner；外部 `manager()` 只有只读借用。它的写入口为 reload、插件 roots 同步、安装与卸载。因此可在原 owner 上保留不可变 catalog 快照与同一代 hash，实际注册数据变化时失效；新 run 只获取快照引用。旧 run 继续持有旧代，保证 SkillTool、上下文与能力记录一致。

这是本地设计：参考项目提供生命周期分层依据，但本系统的 Rust owner、能力哈希与持久化屏障不同，不复制其实现。不能缓存整个执行 registry、审批、权限、取消或 event sink。

## 待验证边界

- 同一 Skill 目录版本多次准备应复用同一不可变对象，hash 只计算一次。
- 安装、卸载、显式 reload、插件 roots 变化后，新 run 看到新版本；已冻结 run 的 body/hash 不变。
- body 或模型可调用性变化即使 schema 不变，也必须改变 catalog hash。
- 失败操作不能产生 registry 与 hash 不匹配；无变化的插件同步不应迫使重新复制。
- 保留能力快照持久化与发送屏障，以及每轮权限、审批、取消、MCP 激活检查。
- 局部基准与真实原生结果分别报告，不将局部节省外推为整个请求已达到 10 ms。

## 暂停交接（2026-11-19）

用户在目标第 5 项明确要求“该停下了”，本轮在此暂停；没有继续提交 Skill 快照改动或重启验收软件。

已经落地但尚未提交的代码：

- `crates/deepagent-app-core/src/skills_service.rs`：现有 owner 缓存不可变 SkillCatalogSnapshot；成功 reload、安装、卸载后失效。失败的 registry 更新保留原快照，沿用原有刷新时机。
- `crates/deepagent-app-core/src/tool_runtime.rs`：获取同一代 registry 与 hash；仍按 run 创建 SkillTool 和执行 registry。
- `crates/deepagent-app-core/src/run_assembler/prepared_chat.rs`：使用工具准备时冻结的 catalog hash，不再再次遍历计算。
- `crates/deepagent-app-core/src/skills_service/snapshot_tests.rs`：同代复用、变更失效、失败一致性、旧 run 冻结、工具权限回归和显式局部基准。
- 本报告：参考源码事实、设计边界与验证记录。

实际验证：

- `skill-snapshot/red.log`：保持原每次复制/哈希行为，5 项回归全部因未复用不可变目录失败，1 项基准忽略。
- `skill-snapshot/green.log`：修复后 5 通过、1 忽略。
- `skill-snapshot/skills-service.log`：SkillsService 全部 31 通过、1 忽略。
- `skill-snapshot/tools-profile.log`：实际 ChatService 准备诊断回归 1 通过。
- `skill-snapshot/capability-regression.log`：H219 集成回归 16 通过，覆盖 Skill/插件冻结、下一轮身份更新、权限和持久化屏障等。
- 四个 Rust 文件定向 rustfmt 与本轮 diff 检查通过。
- `probe-before.log` / `probe-after.log`：100 个合成 Skill、预热后连续获取 100 次，原实现 2860599 µs，复用后 53 µs。原实现计入重复深拷贝和哈希；不是原生请求总耗时对照。

上述证据均在忽略目录 `target/chat-prep-audit-20261119/skill-snapshot/`。原生构建在用户要求暂停后主动停止，退出 -1/编译子进程被终止；不能记为源码编译失败或成功。未完成这份 Skill 改动的原生重启和真实请求验收，也未完成最终 Clippy 或改动后的全仓测试。

此前目录扫描与分段计时已独立提交 `289cb40f`。此前全仓命令结果为 AppCore 1744 通过、1 失败、45 忽略；唯一失败是宿主 Node 优先级断言，后续测试未继续，详情见 H033 报告。它不代替本次 Skill 改动的全仓验证。其他会话的远程连接测试进程保持运行。

恢复时先重新检查工作区、相关文件和验收窗口状态，再完成剩余构建/原生验证，之后才决定提交这份改动；不能把较早原生四场景当成本次快照优化的验收结果。
