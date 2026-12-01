# 工具设计与调用能力对比：DeepAgent Studio、Claude Code、Codex

日期：2026-12-02。结论依据当前工作区源码、已下载的官方文档和本地参考实现。本轮是静态架构及工具契约审查，未修改产品代码，未运行三方相同任务的能力或性能基准。

可核对的分类名称与统计口径：[主聊天工具清单 JSON](2026-12-02-main-chat-tool-inventory.json)。

## 结论

DeepAgent Studio 的主要差距不是“缺少大量工具”，也不是“只有手写 function calling、没有运行内核”。已有统一工具契约、注册表、权限、审批、取消、结果持久化、并发执行、子代理、MCP 和工具发现。工具类型覆盖已经较广。

差距集中在**常用工具的执行深度、模型实际可见的工具组合，以及复杂任务中的编排接口**。同名工具不等价，同数量也不等价。例如本系统 grep 与 Claude Code Grep 的参数能力差距明显；本系统 bash 也不是 Codex 的可恢复交互终端。

不能据源码数量得出“达到 Claude Code 的 80%”或“只有 Codex 的一半”。没有相同模型、权限、任务、环境和重复运行的成功率、耗时、费用数据，这类百分比没有测量依据。

## 比较边界与资料版本

- 本系统：Tauri 主聊天的 `build_base_tool_registry`、`build_main_run_toolset`，及其实际接入的工具。以源码装配为准，未读取用户私有运行配置来计算当前会话数量。
- Claude Code：[官方 Tools reference](https://code.claude.com/docs/en/tools-reference) 当前工具表，54 个条目；表内包含 cloud / desktop / 订阅 / 平台 / 功能开关条件。不能视为默认 CLI 同时启用的 54 个工具。本地 `借鉴/claudecode/package/package.json` 为 2.1.88，还原源码仅辅助理解，不替代当前官方说明。
- Codex：本地 `借鉴/codex` 参考提交 `59ac39addb`，提交日期 2026-11-17；重点核对 `core/src/tools/spec_plan.rs`、各 handler spec、parallel 及 code_mode。结合[官方功能文档](https://learn.chatgpt.com/docs/features)、[MCP 文档](https://learn.chatgpt.com/docs/extend/mcp?surface=cli)、[子代理文档](https://learn.chatgpt.com/docs/agent-configuration/subagents)。本地参考提交不等于所有已发布产品能力。
- Codex CLI 核心、Codex 桌面插件、当前对话所启用的 MCP / Computer Use 不是同一工具集合。未将本聊天的工具数量冒充 Codex 默认工具数量。

官方资料通过只读 HTTPS 请求取得；内置 web 搜索接口当时返回 503，因此使用终端下载官方页面并提取工具表，没有以搜索摘要代替正文。

## 数量：先区分定义、注册、可见与能执行

|口径|数量|解释|
|---|---:|---|
|本系统基础包 `builtin_tools`|18|9 文件工具、1 shell、4 Git、2 worktree、2 checklist；源码现有测试明确断言 18|
|本系统主聊天装配基线|29|基础 18 + session_search + ask_user_question + 7 codegraph + task + snip_history，不含可选服务|
|本系统本地条件分支候选名称上界|54|额外服务、宿主功能、目标模式、权限、插件、工具发现等条件分支的联合；不是某一现实配置必然同时具备的数量|
|本系统本地 / 远程主聊天名称并集|59|在上述候选中加上 5 个远程运维工具；远程不暴露两个本地 computer 工具，因此不能把 59 当成单会话数量|
|Claude Code 当前官方工具目录|54|跨场景工具目录，包含条件能力；不是默认常驻数|
|Codex|无统一固定总数|本地实现按模型、平台、权限、功能、multi-agent 版本、Code Mode、MCP、extensions 动态装配，不提供一个误导的全产品总数|

本系统数量不包含用户 MCP / 插件动态工具、WASM 工具、工作流专用网关、移动设备独立入口；也不把一个 tool 的多个 action 计成多个工具。例如 task 的 run / status / cancel / resume / cleanup 只计一个，computer 的观察、点击等动作也只计一个。

单次真正可调用的工具是：构建注册表 → 宿主与权限过滤 → deferred / discovered 过滤 → provider 投影 → 外部服务就绪及调用时再次校验。这比统计 `impl Tool` 或文件夹数量更接近真实能力，但本轮未运行一个真实模型会话输出其最终 manifest，所以没有声称测到了当前会话的精确值。

### 本系统 59 个主聊天候选名称

|工具族|数量|名称|
|---|---:|---|
|文件与搜索|9|read_file、write_file、edit_file、multi_edit、delete_path、move_path、list_dir、glob、grep|
|命令|1|bash|
|Git|4|git_status、git_diff、git_log、git_commit|
|Worktree|2|enter_worktree、exit_worktree|
|任务清单|2|todo_write、task_list|
|会话检索与上下文|2|session_search、snip_history|
|用户提问|1|ask_user_question|
|代码图|7|codegraph_search、codegraph_explore、codegraph_callers、codegraph_callees、codegraph_impact、codegraph_node、codegraph_locate|
|项目地图|5|code_map_overview、code_map_search、code_map_neighbors、code_map_impact、code_map_refresh|
|子代理与计划执行|2|task、plan_execute|
|联网|2|web_fetch、web_search|
|知识库|2|knowledge_search、knowledge_write|
|记忆|2|memory_write、memory_recall|
|调度|2|cron_create、cron_delete|
|Office|3|office_read、office_docx_create、office_xlsx_create|
|技能与发现|2|skill、tool_search|
|宿主浏览器|1|workspace_browser|
|电脑控制|2|computer、computer_browser|
|屏幕|1|screen_capture|
|目标与桌宠|2|update_session_goal、pet_create|
|远程运维|5|remote_probe、remote_push_file、remote_push_bundle、remote_require、remote_install|

数量由逐项装配路径核对，并用离线脚本检查合计、重名和源码名称存在性。它证明清单口径一致，不等价于真实执行验收。

几个不能算进去的例子：

- `enter_plan_mode` / `exit_plan_mode` 有 builtins 实现，但未在上述主聊天注册路径接入；不能因为文件存在就计为聊天可用工具。
- mobile_tools 提供 8 个工具的构造集合，但没有在上述主聊天装配入口注册；移动端能力不应混入该清单。
- 工作流的 HTTP / code / 文档或媒体网关在专用路径注册，不等于主聊天有 Code Mode 或任意代码工具编排能力。
- `remote_interactive_tools.rs` 在目录中存在，但当前 builtins lib 没有声明该模块；不能按文件中的三个名字宣称当前已接入。

## 设计：已经具有的核心能力

|维度|当前证据|评价|
|---|---|---|
|统一契约|ToolDescriptor：名称、描述、JSON Schema、风险、权限；Tool 支持 validate_input、invoke_with_context|具备成熟 agent 系统的基本形态|
|注册与校验|ToolRegistry 拒绝重名、非法名称和 schema；调用前校验参数及权限|不是简单拼接工具列表|
|执行控制|主聊天共享 ToolPipeline：准备、hook、审批、运行、结果、后处理；工具超时及取消上下文|主干能力齐全，不应再另造第二套工具运行器|
|并发|连续的 concurrency-safe 工具组并发；有副作用的工具作为顺序屏障；事件按模型调用顺序记录|有真实并发实现，不能说所有工具都串行|
|文件修改保护|read-before-edit、已读范围检查、文件变化检测、路径锁、检查后发布|已有可靠设计，差距不在“没有编辑工具”|
|结果与进度|ToolStarted / ModelToolProgress、结构化结果、附件、action 持久化和结果策略|已有过程事件，UI 历史上的显示缺陷不等于后端缺工具|
|MCP|官方 Rust SDK、stdio / Streamable HTTP、adapter 汇入同一 ToolRegistry、图片结果落附件|接入主干已有；不必再换一套 MCP SDK|
|按需发现|tool_search 与 live schema source；按来源公告，命中后在后续请求开放 schema；应用新设置默认 Auto|不是缺少懒加载；需要进一步优化内置工具的常驻范围|
|子代理|task 支持后台、状态、取消、恢复、清理、模型 / 工具限制、worktree；主 run 注册，子 run 不递归开放 task|比只有一次性子代理调用完整|

依据位置：

- `crates/deepagent-tools/src/lib.rs:288`、`registry.rs:160`。
- `crates/deepagent-runtime/src/tool_pipeline.rs:546`、`:889`，`loop_engine.rs:1555`。
- `crates/deepagent-builtins/src/file_mutation.rs:31`。
- `crates/deepagent-app-core/src/tool_manifest.rs:64`、`:148`；`settings.rs:448`。
- `crates/deepagent-builtins/src/task_tool.rs:278`。

这里是静态能力评价，没有把源码中的测试函数当作本轮已执行测试；也没有据此保证所有入口和供应商的行为完全一致。

## 六个最值得补齐的差距

### 1. 交互式命令与后台进程：明显差距

本系统 bash 目前提供 command、shell、沙箱请求等参数，进程启动使用 stdin null。具备超时、取消和进程树清理，但不是模型可持有的 PTY 会话，没有在主聊天注册对应 exec_command / write_stdin / poll 接口。UI 已有终端，不代表模型工具可以使用同一终端会话。

Codex 本地 shell_spec 明确提供 exec_command 和 write_stdin，可返回 session_id，继续读取或写入进程。Claude Code 官方文档记录了后台任务与输出读取等工具。

影响：长编译、开发服务、持续日志、交互式 CLI 容易退回“写日志文件 + 再读文件 + PID 管理”的间接方式；增加调用次数与上下文负担。这里的差距是受控会话能力，不是“不能执行命令”。

证据：`crates/deepagent-builtins/src/bash_tool.rs:350`、`:376`、`:1003`；`借鉴/codex/codex-rs/core/src/tools/handlers/shell_spec.rs`。

### 2. 搜索工具：同名但参数深度差距明显

本系统 grep 明确是**字面子串**搜索，schema 主要为 query / glob；实现先枚举文件，遍历上限 5000，结果也有上限。当前没有在该接口暴露 regex、上下文行、大小写、多行、文件名 / 内容 / 计数输出模式。

Claude Code 本地 GrepTool 的 schema 与 prompt 明确使用 ripgrep 语义，提供 pattern、output_mode、上下文、多行、head_limit 等。Codex 经 shell 可直接调用 rg，本轮本地 Codex 参考不需要一个同名 grep 才具有这些能力。

影响：复杂检索需要更多轮请求，模型可能把正则传给字面搜索而得不到结果；大仓库的召回、性能和截断可见性值得优先测量。不能只凭源码断定目前用户某次慢回复就是 grep 导致。

证据：`crates/deepagent-builtins/src/file_tools.rs:884`；`借鉴/claudecode/restored-src/src/tools/GrepTool/GrepTool.ts`。遍历和结果上限的实际延迟仍需基准。

### 3. 语言服务：代码图不能替代 LSP

本系统 codegraph / code_map 已提供结构、调用边、影响与错误定位，这些是优势。但本轮没有找到主聊天接入一个语言服务器工具来处理实时 diagnostics、语言语义定义 / 引用、类型等查询。代码图中的跨文件调用还包含启发式解析，不能等同编译器或 LSP 语义。

Claude Code 当前官方目录明确列 LSP。Codex 核心也不能无条件宣称自带等价 LSP，具体依赖 CLI、插件或外部服务，因此这一项主要是对 Claude Code 的明确差距。

影响：类型密集、多包、泛型、重载等场景，需要依赖人工选择的编译命令补足语义反馈。建议复用现有代码导航入口接 LSP 后端，不把 7 个 codegraph 工具和 5 个 map 工具简单全部重建。

证据：`crates/deepagent-app-core/src/tool_runtime.rs:694`、`:720`；`crates/deepagent-codegraph/src/lib.rs`；[Claude Code 工具说明](https://code.claude.com/docs/en/tools-reference)。

### 4. 修改协议：已有安全编辑，缺少独立结构化补丁接口

本系统 write_file / edit_file / multi_edit 可创建和修改，且有保护；multi_edit 是一个文件内的多项 replacement，并不是通用多文件 patch 协议。主聊天没有注册 Codex 风格的 apply_patch 工具。

Codex 的 apply_patch 有独立 parser、patch grammar、handler 及测试，支持按模型适配 freeform patch。对于长代码和多文件修改，补丁形式能避免把大块代码放入 JSON 字符串的转义与匹配负担。

这是适配与任务形状上的差距，不代表 string replacement 天生不可用；Claude Code 的 Edit 本来也采用定向替换。是否能降低失败率需用同模型实测，不能简单断言 patch 总是更好。

建议 patch parser 接到现有文件 mutation / 权限 / checkpoint 路径；provider adapter 按供应商能力映射 JSON 或 freeform，不把 Codex 专用参数直接套给 DeepSeek。

证据：`crates/deepagent-builtins/src/file_tools.rs`、`file_mutation.rs`；`借鉴/codex/codex-rs/core/src/tools/handlers/apply_patch_spec.rs`。

### 5. 模型编排入口：尚未具备主聊天 Code Mode 等价能力

本系统支持同轮多个 tool_calls 以及 task / plan_execute；这与“模型写一段受控代码，组合和筛选多次工具调用”不同。主聊天 manifest 当前将工具映射为 function schema，未发现其注册 Code Mode 执行 / 等待工具。工作流 code gateway 不应算作这个能力。

Codex 本地 code_mode 提供 freeform 执行和 wait 规格；Claude Code 官方目录列 REPL，并明确只在 Code Mode 开启时可用。

影响：批量请求、分支查询、工具结果过滤等任务，模型可能需要更多往返或把大量结果送回上下文。效果取决于模型能力，不应为追平名称就暴露任意宿主代码。

另一个编排差异是，task 已有后台恢复，但未见与 Codex collaboration 或 Claude SendMessage / ListAgents 等价的主聊天同伴消息工具面。两者不应混成“完全没有多代理”。

建议优先完善现有 ToolPipeline 上的批量与结果投影；确有任务收益时再增加受控编排，调用仍必须逐项过原有权限和审计。

### 6. MCP 资源入口：tools/call 接入不等于完整 MCP 使用面

本系统已有 MCP 工具发现和调用、SDK transport 与图片输出。但在本轮检索的 MCP / AppCore 实现中，没有发现模型侧 list_mcp_resources / list_mcp_resource_templates / read_mcp_resource 的注册实现。

Codex 参考明确注册上述 3 个资源工具；Claude Code 官方目录列 ListMcpResourcesTool 和 ReadMcpResourceTool。

影响：主要以 MCP resources 暴露内容的服务，不能因为 tools/list 连接成功就宣称已完整可用。可以通过已有 MCP client / registry 增加资源适配，复用同一权限和结果链。

这是模型入口缺口；不是断言 rmcp SDK 本身不支持资源，也不是要求重新手写 MCP 协议。

## 其他边界：哪些不是简单落后

- 本系统知识库、跨会话检索、记忆、项目地图、Office 创建、SSH 运维和工作流有原生入口；不能只拿 Codex 的文件工具名称衡量这些产品方向。这证明覆盖广，不证明其质量超过第三方。
- 电脑控制已接入插件、设置和权限，且明确采取后台、不抢焦点、失败不前台重试的约束。这里部分“不能点”是产品边界，而不是遗漏安全绕过。Codex 桌面 Computer Use 也不能用 Codex 开源 CLI 的核心工具表替代评价。
- computer_browser 当前描述明确为独立浏览器主页面文字树，frames / screenshots 不可用；workspace_browser 则是另一个宿主侧栏工具。两者目标不同，不能混为全能力浏览器自动化。复杂 iframe、Canvas 或视觉验证仍有明确覆盖差距。
- 读图片 / PDF、Notebook 等不应仅按“能用 shell 安装库处理”算作一等工具。本系统 read_file 主要面向文本，office_read 是文字提取；未在主聊天找到独立 NotebookEdit 或通用 view_image 的等价接口。但附件、截图和模型视觉链已经存在，并非系统完全不能看图。
- `todo_write` / `task_list`、后台 `task` 和 DAG `plan_execute` 语义不同；目前没有必要为了工具计数复制 Claude Code 的 TaskCreate / TaskUpdate 等全部名称。
- 按需发现已经存在，应用默认为 Auto；目前 builtins 通常不声明 should_defer，因此部分低频内置工具和很长的描述仍可能常驻模型请求。需要测 schema 字节 / token 和选择正确率，才能决定分组发现策略，不能直接把首响慢全部归因于工具多。

## 建议优先级

|顺序|工作|目的与验证|
|---|---|---|
|P0|建立最终 manifest 与工具调用评测基线|同模型、同任务记录可见工具、schema token、发现命中、参数错误、工具正确选择、成功率、调用次数、P50 / P95 时间与费用；日志不记录密钥和用户正文|
|P1|受控进程会话工具|复用现有 TerminalKind / InputLeaseRegistry / SandboxBackend，补 exec / stdin / poll / stop；验证取消、断连、输出截断和清理|
|P1|grep 参数与底层搜索能力|引入 rg 后端或复用已有依赖，保持参数兼容；测试 regex、忽略规则、超大仓库、结果裁剪和路径权限|
|P1|低频内置工具的发现边界|保持核心工具直接可见，按实测将 Office / 远程 / 代码索引等分组；验证没有能力失联和错误发现|
|P2|LSP、patch、MCP resources|每次只闭环一个高价值工具面，分别测试语义查询、失败不写入、多文件行为、资源权限与分页|
|P3|Code Mode、同伴消息、Notebook / 视觉文件工具|以前面任务基准证明收益，复用当前内核；不为工具名数量添加第二套状态中心|

优先减少模型绕路与工具误用，再增加工具。当前最合理的定位是：**工具种类覆盖广、主运行设计已有基础；与 Claude Code / Codex 的差距主要落在几个高频工具的深度和整套调用体验，而不是还缺几十个普通工具。**

## 本轮验证与局限

- 核对基础装配、主 run / sub run 注册、权限过滤、按需发现、具体 schema、执行与持久化调用路径。
- 对 59 个候选名称进行合计、去重与源码存在性校验；提取 Claude 官方 HTML 工具表，54 个条目。
- 没有启动用户配置的 MCP、修改权限、调用真实模型、运行 Computer Use 或读取私有会话来评测。
- 没有运行 Cargo 全量测试或三方真实任务基准，因此所有质量、成功率、耗时与费用差距均未量化；忽略测试的存在不作为当前 bug 已复现的证据。
- 评审时工作区有并行未提交的 Rust / GPUI 等改动；结论描述该时刻源码，不表示这些改动已发布或验收。本轮仅提交报告和经过核对的清单。
