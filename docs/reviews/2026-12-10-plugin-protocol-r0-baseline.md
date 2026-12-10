# DAS 插件协议重构：R0 基线

目标：**全部内置插件，以及之后通过安装接入的插件，使用同一套版本化的插件协议。** 电脑控制是第一个迁移样本，不是重构范围的上限。安装来源、宿主信任和运行权限可以不同；发现、能力声明、归属、激活、可用性查询和注销遵循同一协议。

R0 只盘点生产接线并补测试；不修改清单、启停默认值、授权、UI、模型协议或独立无限画布。本文记录当前行为，不把已有特判当成兼容要求。

## 当前接入链

1. **发现和启停。** [`PluginLoader`](../../crates/deepagent-app-core/src/plugin_loader.rs) 从内置、个人、工作区和会话目录找包；[`plugin/dialect`](../../crates/deepagent-app-core/src/plugin/dialect/mod.rs) 处理支持的清单格式。目录、ZIP 安装最终进入个人插件目录。`PluginService` 按插件 ID 管依赖、安装和启停，状态保存在数据根下 `plugins/state.json`。来源是身份和信任的一部分；管理页隐藏不能充当禁用。
2. **声明与就绪。** [`configured_projection` / `ready_snapshot`](../../crates/deepagent-app-core/src/plugin_preparation.rs) 分别用于读取已启用的声明和后台验证后的快照。快照包含 MCP 目录与可调用路由。当前 `invalidate()` 会先清空整份就绪快照，再后台重建；关闭一个插件导致无关能力短暂消失是后续要消除的行为，不能作为验收标准。
3. **进 Harness。** [`ChatService` / `RunAssembler`](../../crates/deepagent-app-core/src/run_assembler/prepared_chat.rs) 成轮时读取就绪快照。Skills 进技能目录，MCP 经过 [`McpToolAdapter`](../../crates/deepagent-app-core/src/mcp_runtime.rs) 进本轮 `ToolRegistry`；Hooks、命令、子代理和输出样式各有消费者。`AgentKernel` 消费组装后的工具和权限，不负责扫包。Tauri、CLI、stdio app-server 和 GPUI 共用 AppCore 的插件服务；这不表示各端都有相同的宿主能力。
4. **进桌面。** 插件包的 `.app.json` 可声明面板入口；[宿主能力清单](../../apps/desktop/src-tauri/host-plugin-registry.json)和[前端组件映射](../../apps/desktop/src/components/plugins/pluginRegistry.tsx)决定能渲染哪些组件，现阶段主要指向已编译的 `builtin:*`。设置侧栏、内置资源目录没有统一的插件贡献接口。声明了 Connector 元数据也不代表已经具备通用调用或协议驱动接口。

DeepSeek Harness 对照（本地参考检出 `39163dd30f`）：[组合包与 profile](../../借鉴/deepseek-harness/docs/user/develop/basic/publish.zh.md) 决定加载入口，[工具与协议扩展](../../借鉴/deepseek-harness/docs/cookbook/extension-cookbook.zh.md) 由入口注册，[客户端入口](../../借鉴/deepseek-harness/docs/cookbook/adding-a-settings-card.zh.md) 由启用条目挂载。DAS 借鉴「入口可发现、贡献有归属、注销跟随启停」；已有清单方言、状态和注册表仍是迁移起点。

[早期 Cordis 重构文档](../cordis-plugin-refactor-plan.md)属于设计参考。其中新建容器和替换启停状态文件的提议不属于本轮 R0–R5 执行范围。

## 12 个随包插件盘点

范围以 [bundled-plugins.json](../../apps/desktop/src-tauri/bundled-plugins.json) 和[真实包回归](../../crates/deepagent-app-core/tests/plugin_real_fixtures.rs)为准。安装目录中的第三方包不预先枚举，应由协议兼容性测试覆盖。

| 插件 | 包本身提供 | 目前接到哪里；需要收敛的边界 |
| --- | --- | --- |
| Browser | `inspect`、`builtin:browser` | 命令及右侧面板走清单；浏览器访问、会话工具和启停联动还有宿主专门接线。 |
| Computer Control | 电脑控制 Skill | `computer` / `computer_browser` 由 AppCore 会话组装专门取得；「电脑操控」在设置目录静态注册，Cua Driver 在 `RuntimeService` 静态登记；MCP 设置另补一条展示记录。工具内部受管 MCP 与这条展示记录是两回事。 |
| Files | `find-context`、`builtin:files` | 面板通过 `.app.json` 挂载；宿主文件服务和模型基础文件工具不能因为名称相似就视为该插件提供。 |
| Meeting Recorder | `minutes`、`builtin:recording` | 面板由宿主实现，命令由插件包声明；录音服务和资源仍由宿主提供，迁移时核实哪些是插件专属。 |
| Office Agent | `document-work`、`builtin:file-preview`、输出样式 | 清单接入命令、预览面板和样式；Office 工具有宿主启停门禁。清单的展示标签写了 `Skill`，实际没有 Skill 目录。共享预览和文档资源需要与插件专属能力分开。 |
| Project Map | `impact`、`builtin:project-map` | 面板和命令通过声明接入；AppCore 基础工具组装另外注册项目地图工具，需明确归属与禁用语义。 |
| REA | Skill、`.mcp.json`、随包运行载荷 | 后台准备载荷、发现 MCP 工具，再进本轮注册表。作为迁移前后的通用 MCP 对照。 |
| Side Chat | `side-note`、`builtin:side-chat` | 命令和宿主面板由包声明；底层聊天继续复用 Harness。 |
| Subagent Manager | 基础清单和展示信息 | CLI 发现、管理工具、子代理设置和开关联动在宿主接线；不同于插件清单贡献的子代理定义。 |
| Terminal | `command-plan`、`builtin:terminal` | 命令、面板和已登记绑定；会话的终端工具、命令执行与权限仍由宿主组装。迁移中区分插件入口与 Harness 基础命令能力。 |
| Utilities | `builtin:utilities` | 清单声明后映射到宿主小工具面板。 |
| Wedecode | `unpack`、随包运行载荷 | 命令和载荷通过现有插件路径准备；没有 MCP、独立设置页或模型原生工具声明。 |

目前最明显的缺口是同一个插件的启停状态和贡献归属没有贯穿各消费层。例如，电脑控制工具有授权和驱动检查，但设置页和下载项依然来自独立的静态目录。R1 不应把 `computer-control` 加成全局协议里的专用分支；也不能把基础设施因为存在相似面板就一并移到某个插件名下。

## 后续阶段约束

- **同一份协议，两类执行实现。** 内置模块可以提供编译进宿主的工厂或组件；外部包通过受支持的 MCP、声明式页面或其他明确开放的接口实现。两者的贡献身份、状态查询、启停与注销相同。外部包不能只靠声明一个内置入口 ID 获得宿主权限。
- **来源、能力类型、可用性分别记录。** `builtin` / `personal` 是安装来源，宿主工具 / MCP 工具 / Skill / 页面 / 资源是能力类型，插件 ID 表示提供者。目录可展示已声明项，模型只看到当前会话允许调用的工具及可用 Skill；页面与下载项不要求驱动先装好。
- **分批迁移，全量销账。** 第一批电脑控制和 REA；之后按本表核对其余 10 个内置插件，迁走拥有者专属的工具、页面与资源接线。再以外部包验证只安装即可接入协议，无需改 Harness、设置列表或资源页。两类来源及全部内置插件验收前，不能称重构完成。
- **注销必须验证运行时。** 新运行不再发现已禁用贡献，旧运行不能继续调用已撤下的工具，无关插件继续可用；禁用与重启不卸载驱动或插件文件。电脑控制现有撤权和取消语义由权限边界测试保护。

## 测试基线

| 验证 | 断言边界 |
| --- | --- |
| `plugin_real_fixtures` | 真实 12 个包的组件计数、内置面板、既有状态与数据，逐个核验开关持久化；同一测试包从内置和个人安装进入已配置投影，禁用、服务重建和重新启用行为一致；真实 REA 包的 Skill、MCP 归属跟随开关，Browser 的声明保留。 |
| `computer_control::execution::tests` | 用 Harness 的 `modelSchema.tools` 检查发布能力；插件启用时缺驱动或授权均不发布电脑工具。写入真实内置清单并禁用后，已持有的工具入口拒绝调用。夹具不启动驱动或控制实际桌面。 |
| `plugin_conformance`、`check-computer-control.test.cjs`、插件页面与浏览器权限专项 | 覆盖旧清单兼容和前端现有行为。它们不能证明插件禁用时三个桌面入口已经统一注销；这是后续验收项。 |
| `rea_plugin_artifact` | 可选真实 Node stdio 连接验收；R0 在临时缓存完成内置 REA 的握手和 `tools/list`，得到 170 项工具。没有执行分析目标或修改用户安装。 |
