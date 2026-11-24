# Octopus、NextCoWork 架构与 DeepAgent Studio 对照分析

日期：2026-11-24。分析对象是用户刚拉取的本地代码快照，不代表上游后续版本。

## 1. 范围、证据与阅读方法

本轮只分析架构、功能和可借鉴设计，新增本文档，不修改产品代码，不运行参考项目的安装、迁移、登录或真实模型请求。

| 对象 | 本地位置 | 分析起点 HEAD |
| --- | --- | --- |
| Octopus | `借鉴/Octopus` | `a1ca41044e88fc20f749b8ceea8d55426686adf1` |
| NextCoWork | `借鉴/NextCoWork` | `ceb1d4fd6e7dd57b22cf46343059ca60e7bb1a02` |
| DeepAgent Studio | 本仓库 | `396198c2c65db5baa0e30b7cdbaa9109668244a7`；另有用户已有未提交改动 |

分析期间其他工作将本仓库推进到 `f8054d35d5a783fc101f1caf9d196bffa70aac39`（桌面 React/CSS Modules 变更）。本轮未修改这些文件；表中保留分析起点，最终源码链接和行号范围按交付时文件再次检查。两个参考项目工作区检查无改动。

证据标记：**代码**表示已追到实现；**测试源码**表示读到相关测试，不能等同于本轮测试通过；**设计**表示项目文档提出的目标；**建议**表示针对本系统的本地设计，尚未实施。引用路径均相对本仓库根目录，源码行号以本次快照为准。

本轮优先级：源码与调用方 → 测试与配置 → 设计文档 → README。特别注意：NextCoWork README 仍称处于 M2，AGENTS.md 已描述更多阶段；Octopus README 的依赖版本与 `Directory.Packages.props` 不一致，且结构列表遗漏了 ACP、SSH、插件等已存在项目。不能直接把 README 当成完整功能清单。

## 2. 当前已核实的总体定位

| 项目 | 核心定位 | Agent 的含义 | 对本系统的主要参考方向 |
| --- | --- | --- | --- |
| Octopus | 以项目组织终端和外部编码智能体的工作台 | 外部 CLI/ACP 程序、启动配置、会话与状态适配 | 外部 Agent 接入、项目工作区、终端生命周期、状态观测与远程终端 |
| NextCoWork 3.0 | GUI 控制端 + 独立 Agent 进程 | 自有模型调用、工具执行、会话、编排与扩展运行时 | Agent 核心边界、状态同步、执行环境、编排与协议治理 |
| DeepAgent Studio | Rust 运行时内核 + CLI/SDK/Tauri 工作台 | `AgentKernel` / `RuntimeEngine` 及其工具、事件、审批和存储 | 应在已有内核上吸收设计，不另造第二条运行链 |

### 主要判断

- **Octopus 最值得借鉴的是外部 Agent 的产品化接入。** 数据化能力目录、启动编译、PTY/视图分离、ACP 方言、外部会话交接形成了清晰工作台边界。
- **NextCoWork 最值得借鉴的是 Agent 内部的职责分离和一致性治理。** Loop/Session/Runs、扩展组合语义、子代理报告状态、权威快照与架构测试比单纯增加工具更有价值。
- **DeepAgent Studio 已有很多同类基础。** 包括唯一内核、持久账本、Harness、工具流水线、沙箱、子代理、SSH generation 和终端租约；不应重复建设。
- **没有证据证明参考项目整体更稳定或更快。** 本轮是代码与测试源码分析，不是实机功能验收或性能测评。

## 3. Octopus：外部 Agent 与终端工作台

### 3.1 分层与依赖

当前实现为 C#/.NET 11、Avalonia 桌面与移动端壳。以配置为准：`Directory.Packages.props` 使用 Avalonia `12.1.6`、Arc `1.3.1-preview.1`、MiniPty `1.7.1`；README 中的旧版本不作为本轮依据。

```mermaid
flowchart TB
    App[Octopus.App 组合根与工作台]
    App --> Workspace[项目 / 分支工作区 / TabContentRegistry]
    Workspace --> Agents[Agents: Catalog / Scanner / CommandCompiler]
    Agents --> Terminal[Terminal: LaunchPlanner / ITerminalConnection]
    Terminal --> Pty[MiniPty + 平台 shell / ConPTY]
    Workspace --> Acp[ACP: ProcessSession / Runtime / Dialect]
    Acp --> External[外部 ACP 智能体进程]
    Workspace --> Signals[Signals / Sessions / SubagentTracker]
    Signals --> CLI[外部 CLI 的 hook、通知、会话文件]
    App --> Plugins[Plugins: Manifest / Grants / Host]
    Plugins --> Jaunt[Jaunt 插件运行时]
    App --> Remote[Remote.Host / Remote.Client]
    Remote --> Transport[安全通道 + WebSocket / Relay]
    Workspace --> Storage[Storage / FileSystem / Git / Ssh]
```

核心边界有三条：

1. **启动什么**由 Agent 定义、用户 Profile、单次启动参数合成；**怎样启动**由 shell/platform/PTY 层处理。UI 不应为每种 CLI 手写命令拼接。
2. **终端进程及屏幕状态**由 Session 持有，视图负责显示；远程客户端可以在本机标签页尚未打开时启动并附着终端。
3. **图形聊天**通过 ACP 客户端驱动外部进程，模型循环仍在外部 Agent 中。`SubagentTracker` 是对外部子代理的观测，不等于自有的子代理调度器。

主要证据：`借鉴/Octopus/src/Octopus.App/Composition/AppHost.cs:36` 注册各层；`src/Octopus.Core/Agents/AgentDefinition.cs:10` 定义能力；`src/Octopus.Terminal/Abstractions.cs:10` 定义连接；`src/Octopus.Terminal.Avalonia/TerminalSessionRegistry.cs:12` 管理生命周期。此节后续省略重复前缀 `借鉴/Octopus/`。

### 3.2 两条实际 Agent 调用链

**终端模式：**

```text
AgentDefinition(JSON) + AgentProfile + 单次 Launch 参数
  → AgentCommandCompiler.Compile
  → AgentCommand(executable, argument array, environment)
  → TerminalLaunchPlanner
  → ITerminalConnectionFactory / MiniPty
  → 外部 CLI
  → TerminalSession / 屏幕 / 标签页 / 远程镜像
```

`src/Octopus.Agents/AgentCommandCompiler.cs:13` 的编译器处理 model、effort、权限映射、恢复、附加目录、额外参数和环境变量。最终保留参数数组，再由 shell 层引用，避免业务界面重复拼命令。

**ACP 模式：**

```text
TabContentRegistry 创建 AgentGuiTabViewModel
  → AcpLaunchResolver / IAcpSessionFactory
  → AcpProcessSession（stdio 子进程、stderr 有界快照）
  → AcpSessionRuntime（JSON-RPC / 初始化 / 会话 / prompt）
  → AcpRuntimeEvent → 图形会话显示
  ← permission / question 回调
```

入口不是设想：`src/Octopus.App/Workspace/TabContentRegistry.cs:84` 读取会话工厂；`src/Octopus.App/AgentGui/AgentGuiTabViewModel.cs:55` 持有工厂；`src/Octopus.Acp/Process/AcpSessionHost.cs:61` 是真实进程实现。

`src/Octopus.Acp/Protocol/AcpSessionRuntime.cs:80` 初始化，`:130` 创建/恢复会话，`:212` 发 prompt，`:232` 取消，`:239` 以后设置 mode/model/config；它还把文本、工具、计划、usage、命令与元数据更新分开成类型化事件。`Dialects/` 把不同 ACP 程序的差异留在适配层。不能由此推出所有目录中列出的 CLI 均已完成实机兼容：目录的 `Verified` 是项目自声明，部分定义的注释明确保留待验证信息。

### 3.3 已有功能清单与证据边界

| 功能 | 当前代码实现 | 本轮判断 |
| --- | --- | --- |
| Agent 目录与安装发现 | `Octopus.Agents/Catalog/*.json`、`AgentCatalog`、`AgentScanner` | 支持多种 CLI 的数据化声明、版本探测、安装提示、能力驱动配置；目录项存在不代表逐个实测 |
| 模型/权限/恢复参数 | `AgentCommandCompiler`、`AgentProfile`、`AgentDefinition` | 同一编译入口，启动参数不分散在 UI |
| ACP 图形聊天 | `Octopus.Acp`、`Octopus.App/AgentGui` | 已有进程、协议、UI 调用链；不只是预留接口 |
| 多账号与用量 | `Agents/Accounts`、`Agents/Probes`、`Plugins/Usage` | 账号隔离/切换、固定探测请求、用量与价格数据；依赖外部 CLI 和插件支持 |
| 状态与子代理观测 | `Agents/Signals`、`Agents/Subagents`、`Octopus.SignalForwarder` | 收集 hooks/status/notify 等信号；不能替代外部 Agent 自身运行时 |
| 外部历史与会话交接 | `Agents/Sessions` | 有 Claude/Codex/Agy 会话来源、Claude 账号复制转换与通用 Handoff；不同转换的语义并不相同 |
| 项目与分支工作区 | `App/Services/Workspaces/WorkspaceManager.cs`、`WorkspaceCleanupService.cs` | git worktree 创建、同步、移除、清理；可关联任务并启动初始终端/Agent |
| 文件与 Git 工作台 | `Octopus.FileSystem`、`Octopus.Git`、`App/Explorer` | 文件树、监听、搜索与 Git 操作；README 的“只读 git 状态”不足以描述当前 worktree 功能 |
| 本地/远程终端 | `Octopus.Terminal*`、`Octopus.Ssh` | 连接抽象、滚动历史、粘贴保护、搜索、SSH/mosh/telnet 启动规划；依赖本机对应程序 |
| 设备远程访问 | `Remote.Host/IHostWorkspace.cs`、`Remote.Client` | 项目、条目、终端附着、文件与 Git RPC；远程输入和窗口尺寸有专门契约 |
| 插件 | `Octopus.Plugins`、`Octopus.Plugins.Jaunt` | Manifest、贡献点、授权、安装、运行时与宿主模块；不是直接把 JS 放入 UI 线程执行 |
| 更新与移动端 | `Octopus.Updates`、`Octopus.Mobile*`、发布配置 | 已有源文件与工程；不据此声称各平台发布或手机端所有功能已验收 |

### 3.4 设计优秀在哪里

#### O-1：Agent 能力数据化，配置界面和命令编译使用同一份定义

`src/Octopus.Core/Agents/AgentDefinition.cs:10` 把 detect、capabilities、signals、accounts、ACP、probes 分开建模；缺失的能力不显示控件。`AgentCommandCompiler` 把这些描述变成执行参数。

优点在于新增外部 CLI 时，可以复用安装发现、配置、预览、启动和账号入口。相比在界面里堆各供应商分支，维护范围更明确。对于 DeepAgent Studio，这适合未来的**外部 Agent 接入**，不适合把 DeepSeek provider 参数也改成随意拼 CLI 参数。

#### O-2：终端生命周期与视图生命周期分开

`src/Octopus.Terminal.Avalonia/TerminalSessionRegistry.cs:12` 按条目 key 注册 Session；`GetOrStart` 保证同 key 复用，`CloseAsync` 可带原 Session 身份避免误关后来创建的连接。标签页创建/销毁与进程启动/退出不再是一件事。

远程契约 `src/Octopus.Remote.Host/IHostWorkspace.cs` 定义“取快照 + 快照之后的位置 + 后续输出”，尺寸、reset 与输出共享顺序位置。测试源码 `tests/Octopus.Terminal.Tests/SessionTapTests.cs:175` 专门覆盖大量输出时附着不重不漏，`:236` 覆盖 resize/restart 的顺序。这类明确的不变量非常值得借鉴，但仍需在本系统现有终端服务上实现。

#### O-3：外部状态用正式信号接入，且隔离身份与通道

`src/Octopus.Agents/Signals/SignalHub.cs` 使用本机 socket/named pipe，并校验带随机 token 的信号；保存 agent/channel/item 维度的状态。`SubagentTracker` 进一步归并子代理起止和 transcript 进度。相比仅从终端文本猜测“正在做什么”，可观测性更结构化。

限制是外部 Agent 只暴露多少，就能观测多少。例如目录定义自己说明某些通知只提供 turn 完成信号。不能据此推导完整、持久、可重放的运行事件账本。

#### O-4：会话迁移承认语义差异

`src/Octopus.Agents/Sessions/HandoffSessionConverter.cs:11` 明确：通用交接是生成 Markdown 记录和有长度预算的启动提示；`:14` 给出提示长度预算，`:32` 负责转换。它不假装能恢复另一种 Agent 的内部工具状态、审批或执行现场。

本系统可借鉴“可恢复原会话”和“导入上下文/交接”在产品和协议上的区分。12,000 字符是该项目的预算，不是本轮查证过的跨平台命令行长度保证；不能机械复制。

#### O-5：插件权限落到宿主 API 和真实路径

`src/Octopus.Plugins/Security/PluginAccessPolicy.cs` 解析真实路径，拒绝越出 scope、访问其他程序凭据、其他插件私有目录、部分系统写入和 `.git` 写入等。`src/Octopus.Plugins.Jaunt/JauntPluginRuntime.cs:13` 使用每插件独立引擎和串行 mailbox，设置执行预算。

价值是能力授权与调用点检查配套，而非只在安装时提示一次。也要看到限制：其引擎支持按配置从 Hardened 切到 Standard，内存累计指标有已记录的限制；不能把嵌入式 JS 引擎直接称为 OS 沙箱。

### 3.5 不应照搬的部分

- **不是替代内核的方案。** Octopus 托管外部 Agent，不能拿它的外部状态追踪替换本系统 `AgentKernel`、`RunStore`、取消与审批。
- **远程工作区仍依赖桌面宿主。** `IHostWorkspace` 由 App 实现，终端 Registry 位于 Avalonia 层；视图解耦不等于已脱离桌面进程、可作为独立 daemon 运行。
- **不复制远程密码协议。** `Octopus.Remote/Security/SecureChannel.cs` 和 `CryptoPrimitives.cs` 组合了自定义握手、身份签名和加密帧；本轮只确认实现存在，未做密码学审计。可参考身份/配对/传输的边界，不将其认定为更安全的协议。
- **不把 Handoff 当精确 replay。** 文本交接可能丢失结构化内容，需要明确来源、权限和用户可见语义。
- **不移植 UI 技术栈。** Avalonia/Arc 与本系统 React/Tauri 不同，吸收领域边界、生命周期与交互组织即可。

## 4. NextCoWork 3.0：具有明确分层的自有 Agent 平台

### 4.1 版本与实际完成范围

分析的是本地 **3.0 C# 主线**，不是历史 Electron/TypeScript 2.x。`global.json` 固定 SDK `11.0.100`；当前目录里有客户端、Agent、协议、Relay、Android 宿主和工具工程。README 的“M2 骨架”与源码、路线图存在明显时间差，AGENTS.md 对云端和回放测试的部分描述也已落后。

本次核查发现 `Ncw.Agent.Cloud`、`Ncw.Agent.Host/Cloud` 和真实 `--mode cloud` 装配已经存在；`docs/design/05-roadmap.md:20` 以后也将其区分为“Agent 侧已有”和“后端/客户端仍缺”。准确结论是：**云端 Agent 侧代码已经相当丰富，但生产云服务闭环未完成**。例如 `src/Ncw.Agent.Host/Cloud/CloudBoot.cs:36` 的 KMS 工厂只有受编译开关保护的开发适配，未内置真实云厂商 KMS。不能按旧 AGENTS.md 写成“完全没有云端模式”，也不能按模块名写成“云端能力已可生产使用”。

本节源码路径省略前缀 `借鉴/NextCoWork/`。描述的是静态代码事实，测试和平台可用性仍受第 8 节限制。

### 4.2 进程架构：控制端不直接拥有 Agent 事实

```mermaid
flowchart TB
    subgraph Control[控制端进程]
        UI[Avalonia UI]
        Actions[Client Actions / ViewModels]
        Stores[Client Stores / Reducers 镜像]
        Link[DeviceLink]
        UI --> Actions
        Actions --> Link
        Link --> Stores
        Stores --> UI
    end
    Link <-->|Ncw.Protocol: 请求、快照、增量、游标| Host
    subgraph Agent[Agent 进程]
        Host[Agent.Host 组合根 / 方法路由 / 主题]
        Runs[Runs: RunRegistry / 队列 / 订阅 / 终结]
        Session[Session: 历史 / 上下文 / 压缩 / 工具快照]
        Loop[Kernel.Loop: 调模型、调工具、发事件]
        Llm[Llm: 路由 / 编解码 / 流组装 / 历史适配]
        Extensions[一方扩展: 权限 / 计划 / 目标 / 待办]
        Tools[工具 / MCP / Skills / Hooks / JS 插件]
        Env[执行环境: Local / SSH]
        DB[SQLite / 凭据 / 领域仓储]
        Host --> Runs --> Session --> Loop --> Llm
        Extensions --> Session
        Extensions --> Loop
        Loop --> Tools --> Env
        Session --> DB
        Runs --> DB
    end
    Gateway[HTTP / SSE Gateway] --> Host
    Relay[Relay 承载] <--> Link
    Relay <--> Host
```

这不是简单的“前后端分离”。它把三种身份分开：

| 概念 | 含义 | 影响 |
| --- | --- | --- |
| 控制端 | 桌面或手机客户端 | 可同时观察/操作多个设备；仅保留 Agent 事实的镜像 |
| 设备 | 真正运行 Agent 的进程/机器 | 拥有会话、Run、审批与设置的权威状态 |
| 执行环境 | 该设备下的 Local 或 SSH 环境 | 决定文件、进程、PTY、路径规则和网络通道实际在哪里 |

项目不只是一条本地目录字符串，而与设备、环境、根目录关联。跨设备 key 带 `deviceId`，审批/工具事件带环境标记。这样“我在手机上批准了哪台机器上的操作”具有明确数据来源。

### 4.3 Agent 的四层核心

| 层 | 应该负责 | 明确不负责 | 直接证据 |
| --- | --- | --- | --- |
| Llm | 统一块消息、wire 编解码、模型路由、流组装、来源与 usage | UI、会话业务编排 | `Ncw.Agent.Llm/Messages.cs`、`Routing/LlmRouter.cs`、`Wire/*` |
| Loop | 模型→工具→模型的循环、事件配对、取消收尾、工具批次 | SQLite、权限规则、提示词业务 | `Ncw.Agent.Kernel/Loop/AgentLoop.cs:23`；`Ncw.Agent.Kernel.csproj` 只引用 Llm |
| Session | 加载/提交消息、请求组装、压缩、会话锁、扩展接线、工具快照 | 控制端协议 | `Ncw.Agent.Session/Session/AgentSession.cs`、`AgentSession.Turn.cs` |
| Runs | Run 登记、会话占用、输入队列、订阅、子级关系、终结与回收 | 供应商编码细节 | `Ncw.Agent.Runs/RunRegistry.cs`、`RunHandle.cs`、`SessionQueues.cs` |

Host 位于这些层上方做装配，将协议调用映射到领域能力；底层不反向依赖 Host 或 UI。设计文档 `docs/design/08-agent-runtime/00-overview.md` 给出的分层，在 `Kernel.csproj` 和相关架构测试中确有约束，不只是画图。

### 4.4 一次运行的实际调用链

```text
Client Action → DeviceLink → 协议 runs.start
  → MethodRouter：角色 / 承载 / command 幂等键
  → ConversationHandlers.StartAsync：会话、输入、权限模式、环境就绪、云端配额闸门
  → RunRegistry.SendAsync / Launch：登记 Run、保留会话、绑定订阅和取消
  → Run 扩展：绑定 ToolRuntime、环境租约和权限上下文
  → AgentSession.RunAsync：会话锁、历史、输入变换、上下文、扩展
  → AgentLoop.RunAsync：PrepareTurn → Llm stream → 工具预检/执行 → 下一轮
  → CommitMessage → message_end；结果和 usage 经 sink 交回 Runs
  → RunRegistry.Settle：记 Run 记录、释放会话占用、run_settled、处理队列
  → RunTopic / SessionTopic / Device 权威索引 → Client Reducer → UI
```

可直接阅读：`src/Ncw.Agent.Host/Conversation/ConversationHandlers.cs:223`、`src/Ncw.Agent.Runs/RunRegistry.cs:192`、`:329`、`src/Ncw.Agent.Host/Conversation/ConversationService.cs:590` 之后的装配、`src/Ncw.Agent.Session/Session/AgentSession.cs`、`src/Ncw.Agent.Kernel/Loop/RunExecution.cs`。

有两个细节需要保留：

- `run_end` 与 `run_settled` 语义不同。后者在编排层释放会话占用之后发，下一轮不能仅凭“模型不再输出”就抢跑。
- `RecordRun` 持久化异常会被记录后继续 settle（`RunRegistry.cs` 的 `RecordRun`）；因此这是明确的收尾顺序设计，**不是所有存储写入都成功的强事务保证**。不能把注释中的不变量直接当成异常环境下已证明的结果。

### 4.5 功能矩阵：不仅有聊天循环

| 领域 | 已追到的实现 | 覆盖能力与边界 |
| --- | --- | --- |
| 模型层 | `Ncw.Agent.Llm`、`Ncw.Agent.Catalog` | Anthropic、OpenAI Chat、Responses 编解码；来源、thinking、usage、路由、模型目录；本轮未连接真实供应商 |
| 会话 | `Ncw.Agent.Session`、`Storage/Sessions` | 历史、指令、Git 上下文、压缩、预览、消息编码；业务事实在 Agent |
| 运行编排 | `Ncw.Agent.Runs` | 顶层/内部/子代理/定时/工作流入口、队列、steer、取消、watchdog、订阅、回收 |
| 工具 | `Ncw.Agent.Tools`、`Kernel/Tools` | 读写编辑、命令、工具特性与校验、输出预算、后台 shell；经环境执行 |
| 权限与交互 | `Ncw.Agent.Extensions/Permissions`、`Interactions` | 规则、模式、AI reviewer、人工审批、用户问题、交互生命周期；权限扩展不可关闭，异常拒绝 |
| Local / SSH | `Ncw.Agent.Environments`、`Ncw.Agent.Terminal` | 文件、进程、PTY、转发、SSH 信任与凭据交互、路径风格、连接代次 |
| 子代理 | `Ncw.Agent.Subagents` | 定义、模型/工具/权限约束、深度与并发、前后台切换、worktree、持久回执和报告 |
| 计划、待办、目标 | `Ncw.Agent.Planning` | 计划批准/执行、待办对账、目标评估和继续运行；通过扩展接入 |
| Skills / Hooks / MCP | 对应三个 Agent 工程与 Host 扩展装配 | 扩展发现、指令/命令、hook 评估、MCP 工具登记；与统一工具快照接线 |
| JS 插件 | `Ncw.Agent.Plugins` | Manifest、权限、安装、贡献工具/命令/卡片、宿主绑定、预算、退役与故障处理 |
| 工作流 | `Ncw.Agent.Workflows`、`Host/Workflows/WorkflowService.cs` | 图节点执行、状态/序号、持久记录；Host 实现节点执行器并注册 `RunWorkflowTool`，不是孤立引擎 |
| Web / 浏览器 / 媒体 | `Ncw.Agent.WebTools`、`Ncw.Agent.Browser`、`Host/Conversation/Media` | 搜索、抓取、浏览器驱动及媒体生成装配；浏览器依赖设备已有程序，不据此认定每家媒体 API 可用 |
| 内联可视化 | `Ncw.Agent.Widgets`、UI widget 控件 | 生成/编辑可视化卡片、服务端内容处理、动作/交互；不是任意 HTML 直接获得宿主权限 |
| 文件与 Git / Review | `Ncw.Agent.Workspace` | 文件访问、Git、变更与审查服务；文件操作依赖环境接口 |
| 设备协议 | `Ncw.Protocol`、`Ncw.Agent.Host` | 方法/角色/承载、快照与增量、游标重同步、配对与信任、本机/LAN/Relay |
| 开放网关 | `Ncw.Agent.Gateway` | 同一方法表的 HTTP、SSE 与 OpenAPI 导出；当前实现明确为明文 HTTP，有部署限制 |
| 设置与后台服务 | `Ncw.Agent.Services` | 全局/项目设置、附件、备份/导入导出、存储维护、定时任务、输入辅助 |
| 桌面/移动/中继/云侧 | `Ncw.Desktop`、`Ncw.Mobile.*`、`Ncw.Relay`、`Ncw.Agent.Cloud` | 有具体工程和装配；生产后端、iOS、真机与正式发布不能按目录存在推定完成 |

Host 的真实注册在 `src/Ncw.Agent.Host/Conversation/ConversationService.cs:80` 之后：统一注册内置工具、Web、媒体、Widgets、浏览器，再接 Skills/Hooks/MCP；工作流在 `Host/Workflows/WorkflowService.cs:44`、`:48` 创建引擎和注册工具。

### 4.6 值得重点吸收的 Agent 设计

#### N-1：让 Loop 可独立测试，把产品规则放在已有扩展边界

`AgentLoop` 只接收 `ILlmClient`、ID、时钟、延迟器、输入与 `LoopHooks`。它不直接加载数据库，也不知道“计划模式的 UI 怎么画”。Session 提供 prepare/commit/context，权限、目标、计划等扩展提供业务决策。

与本系统相比，优秀之处在于职责和依赖非常显式。DeepAgent Studio 已有 `Agent`、`HookRegistry`、`RunContinuation`、`ToolResultDecorator`，应先按实际复杂度收敛这些边界，再考虑把过重逻辑下沉/上移；不能为了“学习 NextCoWork”再搭一个 Loop。

#### N-2：扩展不是一种回调，而是具有不同组合语义的类型

`src/Ncw.Agent.Kernel/Extensions/ExtensionPoints.cs` 与 `ExtensionHost.cs` 区分通知、就地修改、链式变换、闸门、最后者胜、工具/命令/提示词贡献。处理顺序按 Order + 注册顺序稳定排列；异常行为有默认规则，权限扩展显式覆盖为拒绝。

具体收益是：日志回调失败不应击穿 Run；权限失败不应放行；参数变换与通知不应混用；多个“继续运行”策略的优先级需要定义。`before_tool` 的拒绝短路、参数改写后重校验、`after_tool` 只允许受控追加，都具有清楚边界。

本系统已有 `Deny > Ask > Modify > Continue` 的 Hook 归并语义（`crates/deepagent-hooks/src/registry.rs`），所以可借鉴的是**补齐不同扩展点的契约与测试**，不是“新增 Hook 系统”。

#### N-3：先顺序预检，再按工具性质执行，工具快照贯穿整轮

`src/Ncw.Agent.Kernel/Loop/RunExecution.Tools.cs:55` 先为各调用预检，参数无效/未知工具/拒绝都形成结构化结果；权限改写后的参数再次校验。随后若有 `ConcurrencySafe == false`，该批顺序执行，否则并行。`FileMutationQueue` 给同一文件修改提供串行入口。

同一 `ToolSnapshot` 同时用于“给模型的工具声明”和“收到调用后查找工具”，避免扩展热更新让两者指向不同实现。工具完成后，晚到进度被忽略；取消前真正完成的结果仍保留，而未完成调用补中断结果。

本系统已经有统一 `ToolPipeline` 与读工具并发/独占屏障（`crates/deepagent-runtime/src/loop_engine.rs:1273`、`:1537`），其调度更细，不能改成“只要批中有一个非并发工具就全部串行”。借鉴的是**预检顺序、同轮快照和收尾不变量**。

#### N-4：运行结束、数据收尾、输入确认是不同事实

`AgentSession` 在取消时保存可见的半截回答、补齐工具结果；`RunRegistry.Settle` 在释放会话占用后发 `run_settled`。`RunInputQueues` 让排队输入 ID 与最终用户消息 ID 相同，以提交消息作为送达依据，而非“入队即成功”。

相关测试源码：`tests/Ncw.Agent.Kernel.Tests/AbortTests.cs:19`、`:119`、`:243`，`tests/Ncw.Agent.Runs.Tests/AbandonedWriteTests.cs:69`。后者还检查 watchdog 已放弃的旧驱动醒来后不能继续写库。

这类测试很适合成为本系统 Harness/桌面/子代理共用的契约用例。但本系统已有唯一终态与 lease 机制，应映射现有 `RunPhase`、`TerminalKind`、`InputLeaseRegistry`，不能照搬另一套状态机名称和终态存储。

#### N-5：子代理执行结果与“已经交回父会话”分开

`SubagentService` 在名额到手后创建子 Run，权限取父实时模式与定义约束的较小范围。子 Run 真正完成后才读取结果、更新回执。`SubagentReports` 用 `pending → injecting → reported / blocked` 区分报告投递进度，传给父代理的是全文；用户取消子代理时不自动再开一轮。

`ReceiptStore` 专门处理“子代理完成很快，父工具结果尚未落库”的竞态，使用待补更新和比较替换；终态不回退，reported 不退回 pending。证据：`src/Ncw.Agent.Subagents/Runtime/ReceiptStore.cs:37`；测试源码 `tests/Ncw.Agent.Subagents.Tests/ReceiptStoreTests.cs:64`、`:112`。

`SubagentQueue` 则把“并发名额满”视为排队，不把调度压力作为工具失败交给模型猜；它区分前台阻塞与后台等待，有父级/全局上限、取消出口和死锁判定。此设计比单纯限制同时 spawn 数量更完整。是否适合本系统，需要与现有 Task/后台事件和 DAG 调度逐条对照，不能据此断言现有子代理结果会丢失。

#### N-6：客户端通过单调 Reducer 和全量权威索引修正状态

`src/Ncw.Client/Stores/ConversationReducer.cs:117` 从 Run 快照重建镜像，并避免旧快照重新塞回已经被编辑/截断的消息。`DeviceLink.cs:390` 以后以版本化的设备索引对账；`:668` 在断开时把状态标为 unknown，而不是把断线解释为任务结束。

这对“侧边栏、聊天、子代理卡片、手机端同时显示同一运行状态”很有价值：增量负责及时，全量快照负责收敛，终态优先级和 revision 过滤都在可单测的函数里。DeepAgent Studio 已有持久 replay，前端仍可借鉴其归并位置和断线语义。

#### N-7：执行环境统一表达位置与资源，连接代次防止旧句柄复活

`src/Ncw.Agent.Environments/IExecutionEnvironment.cs` 统一 Fs、进程、PTY、TCP/转发、路径规则与 Facts；SSH 重连增加 Generation，旧进程/流/监视器应明确失败。

本系统的 `deepagent-ssh` 和 `deepagent-terminal` **已经存在 generation、租约和 epoch fencing**，这里不存在“完全缺少断线隔离”的结论。可借鉴的是把这些已经存在的资源身份进一步贯通到 Agent 工具、审批上下文和 UI 展示，而非重复新增一个 Generation 注册中心。执行环境也不是 OS 沙箱：它解决操作位置和生命周期，不能替代 `SandboxBackend` 的限制能力。

#### N-8：模型历史使用来源信息，在出站副本上适配

`src/Ncw.Agent.Llm/Messages.cs:17` 的 `Provenance(api, provider, model)` 与 `ProtocolOpaque` 保留来源和供应商私有信息。`History/HistoryTransform.cs` 在编码前生成副本：匹配来源才回放 thinking，工具 ID 转换保持调用/结果一致，孤儿调用补结果，不改原记录。

`ContextAssembler` 同样把项目指令、Git 状态、计划等附加到发送副本上，区分稳定前缀和动态内容；`Compactor` 把摘要、文件清单与压缩边界建模，并让自动/手动压缩复用核心实现。

可参考其“原始事实与出站表示分开”的原则，但**不能照搬 thinking 删除、错误消息过滤或协议字段规则到 DeepSeek**。必须由 `deepagent-models` 结合已有消息模型和 DeepSeek 依据显式适配，且不牺牲 reasoning/cache usage 信息。

#### N-9：协议方法表同时约束调用权限、传输和可扩展能力

`src/Ncw.Protocol/Methods/MethodDef.cs` 把 Query/Command、角色、允许的承载、capability、参数和结果类型放到同一定义。`Session/ServerSession.cs:85` 的 Router 做公共检查与幂等缓存，Gateway 复用 Router/TopicHub 导出 HTTP/SSE/OpenAPI；测试有按版本冻结的黄金向量。

真正值得借鉴的是**同一契约驱动多个入口**。本系统已有 `deepagent-harness-protocol`，应增强现有契约夹具与调度元数据，不改成 MessagePack、不按 NextCoWork 的能力范围缩减 CLI/SDK，也不提前扩展 HTTP/远程 daemon。

#### N-10：用架构测试防止新增功能绕过边界

`tests/Ncw.Agent.Tools.Tests/ArchitectureTests.cs:18` 检查程序集依赖；`:33` 以后扫描工具源码，禁止直接使用本机文件/进程 API；其他模块也有对应 `ArchitectureTests`。它把“工具经环境、客户端不引用 Agent、底层不认识协议”等规则变成可执行检查。

这比仅靠 AGENTS.md 提醒更可靠。扫描/正则测试存在误报和漏报边界，应与 Rust 依赖关系和集成测试组合使用；不能认为扫描通过就完成安全证明。

#### N-11：按订阅者合批增量，并定义慢消费者的处理

`src/Ncw.Agent.Runs/RunSubscription.cs:32` 的选项允许每个控制端设置合并窗口；只合并文本、thinking、工具参数增量，结构事件立即发并先冲刷之前的增量。原子“附着 + 快照”避免启动与订阅之间漏事件。

缓冲压力也有明确语义：只含增量的批允许丢弃，完成消息提供完整内容；结构事件送不出去就终止该订阅并要求 resync，不能悄悄遗漏审批或结束事件（同文件 `IRunListener` 契约）。这是值得参考的传输策略，不是“事件永不丢失”的承诺，也不是本轮测得的性能优势。本系统若采用，应把合批放在既有持久事件之后的推送层，保证 replay 账本不受影响。

### 4.7 不能直接当成优势或保证的地方

1. **事件日志的持久性不同。** `Ncw.Agent.Runs/RunEventLog.cs` 是 RunHandle 下的内存日志，会消除已提交消息的增量，并按条数/字节裁剪。游标丢失后快照重建是其设计；这不等于本系统 SQLite `run_events` 的完整持久重放。不能把本系统账本改为这种内存模型。
2. **协议幂等是有边界的。** Router 的结果缓存有 TTL/条数清理目标，保存在进程内；清理不是每刻严格硬上限，也不自动承诺跨进程重启后业务副作用恰好一次。第二轮还发现 GetOrAdd 工厂内直接启动 Execute 的同键并发重复执行风险；已用宿主 .NET 的字典语义探针复现重复副作用，尚未运行真实 Router 回归。关键命令仍需领域持久回执，详见[深入阅读 1.8](2026-11-24-agent-reference-deep-reading.md#18-methodrouter契约集中值得学幂等实现仍需审查)。
3. **权限模式不是沙箱。** `PermissionGate.Facts` 明确文件工具并非默认限制在工作区；Web 开关只控制指定的搜索/抓取工具。提示词中的“不要经 Bash 绕过”不是系统级出网封锁。云侧 EgressPolicy 的全部出口接线也仍有路线图待办。
4. **Gateway 当前为明文 HTTP。** `Ncw.Agent.Gateway/GatewayServer.cs` 自己注明可信网络限制。可以学习同一方法表复用，不能将它描述为已可安全暴露公网。
5. **原生 AOT 不等于更快、更省资源。** 工程有 AOT 构建目标和探针，但本轮没有本机编译、性能或内存实测，不做性能排名。
6. **JS 插件预算不是进程隔离。** Hardened、指令/时间/分配预算、超时重建和 Retire 是宿主防线，不能替代 OS 沙箱；插件 API 仍须在每次宿主调用检查权限和环境。
7. **功能广度不等于生产完成度。** 云端后端、更新服务、签名、公证、移动端真机、多平台验收都需要单独核实；本轮未复现其文档记录的测试结果。

## 5. 回到 DeepAgent Studio：已有能力与实际差异

### 5.1 当前生产链路，并非只有 UI 外壳

已从本仓库当前源码核对到：

```text
Desktop: start_chat_v2
  → ChatService.admit_run_input / RunCoordinator
  → 已有 RunAssembler（配置、模型、工具、Hooks、权限、上下文、验证装配）
  → AgentKernel.start
  → RuntimeEngine / canonical ToolPipeline
  → PersistentEventSink / RunStore / SQLite run_events
  → Tauri 事件 + 持久事件读取/等待 + 前端恢复投影

CLI/app-server:
  HarnessRequest → turn_start → 同一 ChatService 的 admission 与运行能力
  → HarnessEvent 投影 → stdio / JSONL / SDK stream
```

生产证据：`apps/desktop/src-tauri/src/lib.rs:2045` 和 `:2098`；`crates/deepagent-app-core/src/run_coordinator.rs:1`；`crates/deepagent-app-core/src/run_assembler.rs:1640` 创建内核并调用 start；`apps/cli/src/app_server.rs:797` 经 `ChatService` admission；`crates/deepagent-harness-protocol/src/lib.rs:1` 明确协议只投影、不拥有执行与存储。

这里的 `RunAssembler` 是已有生产边界，不能因为看到 NextCoWork 的 `ConversationService` 就重新建一个并行装配服务。Desktop 目前仍经 Tauri command 调 AppCore；这与“所有控制端统一经设备协议”的 NextCoWork 不同，但不等于 Desktop 绕开了内核。

### 5.2 逐项对照

“更值得参考”只针对下列具体设计，不给项目打无依据的总分。

| 维度 | Octopus | NextCoWork | DeepAgent Studio 当前代码事实 | 判断 |
| --- | --- | --- | --- | --- |
| 自有运行循环 | 依赖外部 Agent | Loop/Session/Runs 分层 | Kernel/RuntimeEngine/AppCore 已存在 | NextCoWork 是直接的分层参考，Octopus 不能替代内核 |
| 持久事件 | 外部会话/状态信号 + 终端状态 | 内存 RunEventLog + SQLite 领域记录 | `RunStore`、持久 `run_events` 与唯一终态 | 本系统应保留现有账本；不改成参考项目内存日志 |
| 运行控制 | 外部进程/协议取消 | Registry、会话占用、settled、watchdog | `RunCoordinator`、CancellationTree、InputLeaseRegistry | 已有核心能力；吸收边界用例与收尾契约 |
| 工具执行 | ACP 工具投影或外部 CLI 执行 | 顺序预检、快照、trait、批执行 | `ToolPipeline`、schema/权限/审批、并发屏障 | 同类能力已存在；适合做契约核对，不重建流水线 |
| UI 专用工具数据 | ACP/UI 模型 | ToolOutput.Details 与模型内容分开 | `ToolOutput.client_metadata` 已排除通用序列化和 Debug | 同类原则已落实，不能列为缺失功能 |
| 插件与扩展 | 外部 Agent/主题/用量等贡献 + JS 宿主 | 一方运行时扩展 + JS 插件宿主 | 插件投影、Skills/MCP/Hooks/工具和已有安全预检 | 插件语义不同；最值得吸收调用点授权和扩展契约 |
| 前端状态归并 | 项目/终端 ViewModel | 专门的 Stores/Reducers/权威索引 | `App.tsx` 有 replay、运行对账、事件和本地引用维护 | NextCoWork 的集中纯函数归并更适合作为治理参考 |
| SSH 连接身份 | CLI/SSH 工作台 | Environment.Generation | SSH 有连接代次/资源租约；Terminal 有 epoch | 不缺 generation；可改进统一携带和展示 |
| 执行环境 | 平台、终端、远程工作区接口 | 同一 IExecutionEnvironment 覆盖文件/进程/PTY/转发 | Remote/Local executor、FsAccess、SSH、终端、SandboxBackend 分别建模 | NextCoWork 的跨功能环境身份更集中；本系统有更明确沙箱适配边界 |
| 子代理 | 观测外部子代理 | 定义/队列/Worktree/前后台/报告回执 | TaskTool、后台状态/取消/恢复、持久子记录、DAG/worktree | NextCoWork 的结果投递状态很具体；已有能力必须保留 |
| 并发工作区 | 显式项目分支工作区与清理 | 子代理 Worktree 与工作流 | `deepagent-subagents/worktree`、DAG 输出交接 | Octopus 的人工工作区操作值得参考，不能说本系统没有隔离 |
| 协议与入口 | ACP + 自定义远程工作区协议 | 同一设备方法表驱动多控制端和网关 | Harness 协议、CLI/app-server、Rust/TS SDK 与 Tauri 接口 | 学契约统一与版本测试；继续本系统 stdio/JSONL/SDK 优先路线 |
| 客户端与宿主生命周期 | 终端 Session 脱离 View，仍由 App 托管 | LocalAgentSidecar 连接/守护独立 Agent | AppCore 可被 CLI/桌面共用，Desktop 生命周期仍有自身链路 | NextCoWork 守护契约可参考；本轮未认定需要拆桌面进程 |
| 安全隔离 | 插件权限/真实路径，远程自定义安全通道 | 权限/环境/JS Hardened，部分云侧出口未接齐 | PermissionSet/Risk/审批 + FsAccess + SandboxBackend | 无安全总排名；本系统不可放宽现有边界 |
| 模型适配 | 外部 Agent 处理 | 多 wire 和历史来源适配 | `deepagent-models` 供应商边界、reasoning/usage 与请求投影 | 可学来源保留和副本变换，不能套用 DeepSeek 字段 |
| 工作流与可视化 | 不是其主要运行时定位 | 工作流、Widgets、Agent 节点 | 已有 workflow runtime、canvas AppCore 与前端 | 同类能力都已有；优先看内核复用而非重复画布 |

当前对照源码还包括：

- `crates/deepagent-runtime/src/kernel.rs:27`、`:53`、`:576`：阶段、终态和内核；`crates/deepagent-persistence/src/run_store.rs:61` 开始定义持久事件。
- `crates/deepagent-runtime/src/tool_pipeline.rs:1`：共享工具执行链；`crates/deepagent-tools/src/lib.rs:86`：模型结果与 UI metadata 的分离。
- `crates/deepagent-hooks/src/registry.rs`：Hook 决策组合和取消控制；`crates/deepagent-runtime/src/loop_engine.rs:1537`：有序提交与受控并发。
- `crates/deepagent-app-core/src/subagent_runner.rs:148`：保存子代理结果并发完成/取消事件；`crates/deepagent-builtins/src/task_tool.rs:140`：运行、后台、查询、取消、恢复等 runner 契约。
- `crates/deepagent-subagents/src/lib.rs` 与 `scheduler.rs`：DAG、worktree、输出交接；本系统已有不止一种子代理使用场景。
- `crates/deepagent-ssh/src/connection/connection_lease.rs:1`：代次级资源所有权；`crates/deepagent-terminal/src/lib.rs:127`：输入 epoch；`crates/deepagent-app-core/src/terminal_lease.rs:1`：持久租约。
- `crates/deepagent-app-core/src/sandbox_backend.rs:1`：统一命令沙箱边界；`run_environment.rs`：每 Run 的有效权限与执行配置。
- `apps/desktop/src/App.tsx:319`、`:986`：恢复归并与对账；`apps/desktop/src/api.ts:275`、`apps/desktop/src-tauri/src/lib.rs:3327`：事件等待接口。

### 5.3 本系统应继续保留的强项

1. **运行事实可以持久重放。** 事件、运行终态和控制投影已经与 SQLite 结合；“新 UI 打开后继续看”应复用它，不由前端拼第二份事实。
2. **权限与 OS 沙箱有单独边界。** 环境在哪里、工具获准做什么、进程受到何种限制是三个问题；参考项目的环境接口不能把它们混在一起。
3. **CLI、SDK 和 Desktop 共用内核的方向已落地。** NextCoWork 选择 GUI-only 是自己的产品约束，不适合套到本系统。
4. **工具输出与 UI 元数据已有隔离。** 无需为了参考 Details 字段再增加一套平行结果类型。
5. **DAG、子代理 worktree、工作流与验证能力已有实现。** 后续应治理跨能力一致性，而不是用参考项目名词重新包装一次。

以上是源码中存在的能力和设计优势，不是本轮重新跑过全部回归后的质量承诺。

## 6. 借鉴优先级：围绕现有边界逐步治理

以下全部是**本地设计建议，尚未实施**。排序依据是对现有多入口一致性和可维护性的收益，不是工期估算；不包含未经请求的产品重构授权。

| 顺序 | 建议 | 参考 | 现有落点 | 完成标准 |
| --- | --- | --- | --- | --- |
| 1 | 把核心运行不变量整理成跨入口契约测试 | N-3、N-4、N-9、N-10 | Kernel/RunStore/RunCoordinator/ToolPipeline 与已有 Harness、SDK 测试 | 同一失败夹具用于桌面服务、CLI/app-server、SDK；终态一次、结果配对、取消后旧写入拒绝 |
| 2 | 收敛前端运行状态归并为可测试纯函数 | N-6 | 既有 `App.tsx` replay/事件/对账逻辑，已有 frontend tests | 重放幂等、旧快照不回退、断线标 unknown、编辑历史后不复活旧消息 |
| 3 | 明确已有 Hook/Decorator/Continuation 的组合契约 | N-1、N-2 | `deepagent-hooks`、`RunContinuation`、`ToolResultDecorator`、`RunAssembler` | 每个点的顺序、失败、修改范围、取消、拒绝优先级有表与用例；同类规则只有一份 |
| 4 | 将设备/环境/连接代次贯穿工具与审批视图 | N-7 | RunEnvironment + SSH 资源租约 + ToolExecutionContext + SandboxBackend | 本地/远程不可串用，重连旧句柄失败，审批显示准确环境，旧沙箱策略不变 |
| 5 | 为需要自动回传的后台子任务补明确投递状态 | N-5 | TaskTool、SubagentRunStore、RunStore 与现有内部输入机制 | “已执行”和“已送达父会话”分开；取消不复活；快完成竞态、重复/重启可恢复 |
| 6 | 将传输合批与慢消费者策略写成契约 | N-11、O-2 | 已有 runtime event 持久化后投影、Tauri/SDK stream、终端 cursor | 文本合批仍保序，结构事件不能静默丢失，溢出可 resync，账本不降级 |
| 7 | 如产品确需接入外部 CLI，再做能力目录和 ACP 适配 | O-1、O-3、O-4 | 已有 Harness/工具/权限/插件边界下的显式适配 | 能力驱动 UI，参数编译可测，取消与审批可追踪，交接与恢复语义分开 |
| 8 | 将手动分支工作区操作接到已有 worktree 服务 | O-2、Octopus WorkspaceManager | 现有项目、Git/worktree、终端服务 | 外部改名/删除可对账，脏目录清理可预览，移除不伤已有改动 |

### 6.1 第一批最有价值的测试场景

这批用例的目的，是先确认本系统已经守住哪些性质，再决定是否需要改代码：

| 场景 | 必须观察的事实 | 参考源码 |
| --- | --- | --- |
| 同批工具 A 完成、B 挂起后取消 | A 的真实结果保留，B 有中断结果，调用/结果配对，终态唯一 | NextCoWork `AbortTests.cs:119` |
| 消费者停止读取 stream | 不能泄漏 Run；消费者断线与用户主动取消必须按本系统既有契约区分 | NextCoWork `AgentLoop`/`AbortTests`；本系统 Harness 持久事件契约 |
| 原驱动卡住、控制面结束后驱动醒来 | 旧驱动不能写回消息或再次发起工具；不能只靠 UI 隐藏 | NextCoWork `AbandonedWriteTests.cs` |
| 子代理在父工具结果提交前完成 | 最终回执仍为完成，全文可读取，报告只提交一次 | NextCoWork `ReceiptStoreTests.cs:112` |
| 后台报告刚入队即退出/重启 | 不把入队当送达；依据持久事实恢复/重试 | NextCoWork `RunInputQueues`、`SubagentReports` |
| 先收到终态，再收到旧 running 快照 | 聊天、侧栏和卡片一致保持终态 | NextCoWork `ConversationReducer` |
| 编辑重发后旧快照抵达 | 不能把截断的历史重新插入当前分支 | NextCoWork `ConversationReducer.ApplyRunSnapshot` |
| SSH 重连后使用旧进程/终端/文件句柄 | 旧 generation 明确失败，新资源使用新身份，审批不串设备 | NextCoWork 环境契约；本系统 SSH/终端租约 |
| 终端持续输出中附着第二视图 | 快照与后续位置衔接；输出、resize、reset 顺序一致 | Octopus `SessionTapTests.cs:175`、`:236` |
| 用户审批改写参数 | 重校验与重新判断权限，不能沿用旧参数的批准范围 | NextCoWork `RunExecution.Tools.PreflightAsync` |
| 慢消费者收到关键结构事件前满缓冲 | 请求 resync 或用持久游标恢复；不能静默丢失审批/终态 | NextCoWork `RunSubscription` |

### 6.2 采纳时必须保留的行为差异

- **消费者断线不必取消业务运行。** NextCoWork 的 Loop 枚举被放弃视为取消，但其编排层持续消费 Loop、对外只取消订阅。本系统 SDK stream 断开要继续依原有持久重放契约，不能照搬“客户端停读即取消”。
- **不是所有后台任务都应自动回传。** 本系统 `TaskTool` 的 fork 已明确输出不回到父上下文。建议中的报告状态只适用于需要回传的任务，必须保留 fork 的现有语义。
- **Hook 拒绝优先级和已有外部协议保持兼容。** 改契约前先查调用方与测试；不能用新扩展类型改变既有授权范围。
- **环境与沙箱分开组合。** Local/SSH 接口可以统一资源访问，但现有 sandbox profile、有效权限、日志脱敏与真实路径检查仍是约束。
- **外部 Agent 是不同的执行责任边界。** 只有能核实并约束的能力才声明为受本系统控制，外部 full-access 配置不能被包装成内部沙箱保障。

## 7. 建议的后续阅读顺序

2026-11-24 第二轮已按下列 10 + 6 组入口继续阅读，形成[源码深入阅读记录](2026-11-24-agent-reference-deep-reading.md)。其中逐组记录实际调用顺序、不变量、失败/取消/断线分支、测试断言与本系统落点；新增结论包括幂等缓存并发风险、终端 Native/VT 恢复精度差异、回执待补和报告确认的崩溃边界。下表继续作为源码导航；第二轮验证范围见配套文档第 4 节，第一轮第 8 节保留其原始口径。

### 7.1 NextCoWork：优先读 Agent 与状态链路

| 顺序 | 文件入口 | 要回答的问题 |
| --- | --- | --- |
| 1 | [AgentLoop](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/AgentLoop.cs) → [RunExecution.Tools](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/RunExecution.Tools.cs) | 纯循环依赖什么？取消与工具结果怎么配对？ |
| 2 | [AgentSession](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Session/AgentSession.cs) → [Turn](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Session/AgentSession.Turn.cs) | 谁组装上下文、谁写消息、工具快照在哪里？ |
| 3 | [ExtensionPoints](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Extensions/ExtensionPoints.cs) → [ExtensionHost](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Extensions/ExtensionHost.cs) → [PermissionExtension](../../借鉴/NextCoWork/src/Ncw.Agent.Extensions/Permissions/PermissionExtension.cs) | 同一扩展宿主怎样区分通知、变换与安全闸门？ |
| 4 | [RunRegistry](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunRegistry.cs) → [RunSubscription](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunSubscription.cs) → [RunEventLog](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunEventLog.cs) | 谁释放占用？怎么订阅？游标失效与缓冲溢出怎么办？ |
| 5 | [SubagentService](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/SubagentService.cs) → [Queue](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Queue/SubagentQueue.cs) → [ReceiptStore](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/ReceiptStore.cs) → [Reports](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/SubagentReports.cs) | 调度、完成、回执与报告为什么是不同状态？ |
| 6 | [IExecutionEnvironment](../../借鉴/NextCoWork/src/Ncw.Agent.Environments/IExecutionEnvironment.cs) → [工具架构测试](../../借鉴/NextCoWork/tests/Ncw.Agent.Tools.Tests/ArchitectureTests.cs) | “只访问目标环境”如何被接口与测试约束？ |
| 7 | [ConversationReducer](../../借鉴/NextCoWork/src/Ncw.Client/Stores/ConversationReducer.cs) → [DeviceLink](../../借鉴/NextCoWork/src/Ncw.Client/Devices/DeviceLink.cs) | UI 怎样应对重放、乱序与断线？ |
| 8 | [MethodDef](../../借鉴/NextCoWork/src/Ncw.Protocol/Methods/MethodDef.cs) → [MethodRouter](../../借鉴/NextCoWork/src/Ncw.Protocol/Session/ServerSession.cs) → [GoldenV1](../../借鉴/NextCoWork/tests/Ncw.Protocol.Tests/GoldenV1.cs) | 方法的权限、幂等、版本格式怎样集中定义？ |
| 9 | [HistoryTransform](../../借鉴/NextCoWork/src/Ncw.Agent.Llm/History/HistoryTransform.cs) → [ContextAssembler](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Context/ContextAssembler.cs) → [Compactor](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Compaction/Compactor.cs) | 原始记录与出站消息怎样分离？ |
| 10 | [ConversationService](../../借鉴/NextCoWork/src/Ncw.Agent.Host/Conversation/ConversationService.cs) → [LocalAgentSidecar](../../借鉴/NextCoWork/src/Ncw.Desktop/LocalAgentSidecar.cs) | 前面各层是否真的接在一起？进程退出后谁接管？ |

### 7.2 Octopus：优先读接入与终端生命周期

| 顺序 | 文件入口 | 要回答的问题 |
| --- | --- | --- |
| 1 | [AgentDefinition](../../借鉴/Octopus/src/Octopus.Core/Agents/AgentDefinition.cs) → [CommandCompiler](../../借鉴/Octopus/src/Octopus.Agents/AgentCommandCompiler.cs) | 外部 CLI 的差异如何收敛到数据和一个编译器？ |
| 2 | [终端接口](../../借鉴/Octopus/src/Octopus.Terminal/Abstractions.cs) → [SessionRegistry](../../借鉴/Octopus/src/Octopus.Terminal.Avalonia/TerminalSessionRegistry.cs) → [SessionTapTests](../../借鉴/Octopus/tests/Octopus.Terminal.Tests/SessionTapTests.cs) | 进程、视图和远程附着的生命周期如何分开？ |
| 3 | [AcpSessionHost](../../借鉴/Octopus/src/Octopus.Acp/Process/AcpSessionHost.cs) → [AcpSessionRuntime](../../借鉴/Octopus/src/Octopus.Acp/Protocol/AcpSessionRuntime.cs) → [AgentGuiTabViewModel](../../借鉴/Octopus/src/Octopus.App/AgentGui/AgentGuiTabViewModel.cs) | 外部 Agent 的结构化图形会话怎样落地？ |
| 4 | [SignalHub](../../借鉴/Octopus/src/Octopus.Agents/Signals/SignalHub.cs) → [SubagentTracker](../../借鉴/Octopus/src/Octopus.Agents/Subagents/SubagentTracker.cs) → [Handoff](../../借鉴/Octopus/src/Octopus.Agents/Sessions/HandoffSessionConverter.cs) | 什么能精确观测？什么只能文本交接？ |
| 5 | [WorkspaceManager](../../借鉴/Octopus/src/Octopus.App/Services/Workspaces/WorkspaceManager.cs) → [IHostWorkspace](../../借鉴/Octopus/src/Octopus.Remote.Host/IHostWorkspace.cs) | 手动分支工作区与远程项目操作复用了哪些领域边界？ |
| 6 | [PluginAccessPolicy](../../借鉴/Octopus/src/Octopus.Plugins/Security/PluginAccessPolicy.cs) → [JauntPluginRuntime](../../借鉴/Octopus/src/Octopus.Plugins.Jaunt/JauntPluginRuntime.cs) | 插件的声明授权怎样变成调用时的实际检查？ |

## 8. 本轮验证、局限与交付

### 8.1 已进行的分析检查

- 读取根 `AGENTS.md`、workspace `Cargo.toml`、`rustfmt.toml`、desktop `package.json` 和 CI 工作流，确认本轮为文档任务。
- 记录三仓库起始 HEAD；检查两个参考项目的 remote、manifest、solution、README、设计/规则与测试目录。
- 追踪两项目的核心调用链与主要消费方，并用 DeepAgent Studio 的生产装配、存储、协议、工具、子代理、终端、SSH 和前端源码逐项对照。
- 读取关键测试源码与断言，将其作为设计证据，未把测试存在当成本轮测试通过。
- 本地文档检查通过：41 个 Markdown 源码链接存在，48 处可解析的完整路径/行号引用均存在且未越界；12 个代码围栏成对，11 张表格列数一致。此检查只证明可定位，不自动证明文字判断正确，关键结论已另行回读调用方和相关断言。
- 已运行 `git diff --check`、`git diff --cached --check`、`git status --short` 和两个参考项目的 `git status --short`；暂存 diff 仅包含本文，参考源码没有改动。

### 8.2 未执行的验证

本轮未执行两参考项目的 build/test、桌面/移动端启动、真实模型/ACP/账号/中继/SSH 验收、云端部署、性能或安全审计。环境探测 `Get-Command dotnet` 未在 PATH 找到命令；两参考项目都要求 .NET 11 SDK，因此没有尝试安装依赖或伪称构建通过。本轮只新增文档，因此不运行与文档无关的本系统 Rust workspace 和前端全量构建，也不复述历史运行结果为本轮结论。

本轮结论适合用于后续方案取舍和定向验证，不足以给任何一方“全功能可用”“性能更好”“安全性更强”的认证。
