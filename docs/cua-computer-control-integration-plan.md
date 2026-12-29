# Cua 电脑操控：插件与设置联合管理方案

## 当前实现 · 跨平台系统辅助功能

Windows 继续使用受管 Cua Driver。macOS 通过 Accessibility API 与 CGEvent，Linux X11 通过 AT-SPI 和受焦点校验的 XTEST，Linux Wayland 只开放 AT-SPI 观察。四个平台都复用同一个插件声明、`ComputerControlService` 生命周期、授权审批、取消、审计和前端设置桥接。系统后端不执行 shell、AppleScript、外部脚本或用户指定的动态库，输入只接受最新观察返回的元素标识。macOS 的辅助功能授权和 Linux 的 AT-SPI/X11 依赖由宿主环境提供，缺失时显示能力状态并拒绝输入。

## 当前实现 · Windows 前台协作

本节更新下文历史方案中仅支持后台输入的限制。电脑控制继续由内置插件管理。[桌面执行模块](../crates/deepagent-app-core/src/platform/computer_control/execution.rs) 复用同一份运行租约、取消和审批。[驱动适配器](../crates/deepagent-app-core/src/platform/computer_control/execution/backend.rs) 通过受管 MCP 实例使用 Cua 的光标和输入能力。当前驱动包仅覆盖 Windows x64。

- 在设置的「电脑控制 → 桌面自动化」选择「后台输入与前台协作」，再申请授权。确认后授权覆盖所有本地应用，持续到撤销。旧授权继续仅允许后台输入。隔离浏览器不会获得前台权限。
- 列举窗口只需 `{"action":"windows"}`。宿主忽略无关的进程和窗口占位值。随后对已打开的确切窗口执行 `observe`。每次输入消耗一次观察，后台是默认投递方式。
- 后台明确拒绝或确认未生效时，重新观察并显式指定 `delivery_mode=foreground`，同时带上本轮窗口最近 60 秒内返回的 `state_id`。前台坐标点击和滚动还需同一截图的 `capture_id` 及图内坐标。系统可能切换焦点或移动真实指针。
- 用户明确要求可见操作或连续前台协作时，已获前台授权的 Windows 会话可跳过后台试操作。先观察，再用 `bring_to_front`、`delivery_mode=foreground`、精确的 `pid`、`window_id` 和新鲜的 `state_id` 申请持续焦点。只有驱动返回 `landed_on_target=true` 且宿主核对前台窗口成功，才能继续。每次输入仍须重新观察并显式指定投递方式。
- 本地设计将持续协作绑定到本次运行的单个窗口。复用受管 Driver 的会话光标，启用自适应轨迹、点击波纹和按压反馈，等待模型期间不自动隐藏，遵循系统减少动态效果设置。其它运行不能同时投递桌面操作。用户切换窗口后，后续输入会被拒绝。结束、取消或撤销时关闭 Driver，只有目标仍在前台且原窗口身份有效、可见、未最小化时才尝试恢复焦点。Windows 可能拒绝恢复，此时记录警告并保留当前焦点。
- 持续协作的 `end` 回执包含 `focus_return`。只有 `restored` 表示确认返回原窗口。其余情况分别为无需返回（`not_needed`）、因安全检查跳过（`skipped`）、系统拒绝（`declined`）或尚未确认（`unconfirmed`）。不向模型暴露原窗口身份。
- 输入后宿主再次读取同一窗口，返回 `post_action`。其中 `observed` 表示取得了后续观察，`verified` 依据驱动确认。模型仍须核对操作目标。结果不明、部分执行或中断时禁止重放。
- 首次前台输入前注册 **Ctrl+Alt+Shift+F10**，注册失败则拒绝前台输入。快捷键在相应运行释放前有效，触发后停止并撤销桌面及隔离浏览器授权。设置页也可随时停止并撤销。

## 历史方案与验证记录

2026-12-01 授权范围调整：按用户要求，桌面授权改为 **所有本地应用**，不再要求填写可执行文件，也不按应用名称排除浏览器、终端等软件。实际执行仍受当前权限模式、插件开关、授权有效期、后台输入能力及软件/系统拒绝约束；不自动提权。宿主选择真实 PID/窗口后为该可执行文件按需准备 bounded Driver，切换应用先回收上一实例。旧单应用授权不自动扩大，需要在设置中重新申请“所有应用”。本段及 [全应用授权验证](reports/2026-12-01-cua-all-applications.md) 取代下文历史阶段对桌面应用白名单的限制。

日期：2026-11-30；2026-12-01 更新。最新状态：P0/P1 相关测试通过；P2 固定自建资源已发布、回下载校验并接入生产源码，真实 100%/150%/200% 双屏矩阵和宿主回归已验证，旧式 DPI 视觉路径随该受管 WGC 版本开放；P3 已完成隔离浏览器、授权设置、主聊天装配与当前配置模型的文字树验收，并增加宿主管理的多标签页/独立窗口目标选择。浏览器截图的 iframe 像素范围尚不满足当前授权，视觉路径保持关闭，完整 P3 仍未收口。最新边界见 [P3 标签页与视觉边界](reports/2026-12-01-cua-p3-tabs-and-visual-boundary.md)；前序记录见 [完整缩放与生产接入](reports/2026-12-01-cua-p2-scale-and-production.md)、[P3 可行性验证](reports/2026-12-01-cua-p3-isolated-browser-probe.md)、[P3 宿主后端](reports/2026-12-01-cua-p3-host-browser.md) 和 [P3 设置与聊天](reports/2026-12-01-cua-p3-settings-and-chat.md)。以下保留分阶段的诊断和验收记录。

最新进展：Spectre 构建阻塞已解除；WGC 开发候选通过四种 DPI awareness、双屏、遮挡与最小化的严格测试。用户确认旧鼠标/焦点失败受人工输入干扰；静置宿主回归现已 15 项全通过，另通过 WPF 后台拒绝及人工并行元素输入验收。候选尚未接入生产资源，P2 不记为完成。详见 [WGC 候选验证](reports/2026-12-01-cua-p2-wgc-candidate.md) 与 [静置/并行验收](reports/2026-12-01-cua-p2-idle-and-coexistence.md)。

管理员验收补充：已通过真实 UAC 目标的 TDD 红绿验证，在宿主身份边界拒绝提升权限/高于 Medium 完整性的目标；指定 PID 与窗口发现共用此规则，未提升 Driver 或放宽授权。详见 [管理员目标边界](reports/2026-12-01-cua-p2-admin-boundary.md)。

真实系统应用补充：计算器 18 + 24 后台按钮验收已得到 42，7 次 UIA 操作及 3075 次前台采样通过，测试实例和 Driver/helper 均回收。修复了 UWP 应用 PID 与系统外壳 PID 不同导致的窗口发现缺失，返回应用自身拥有的内容 HWND，保留精确 PID/HWND 校验和原授权边界；同名未授权应用过滤通过。详见 [系统应用与 UWP 身份](reports/2026-12-01-cua-p2-system-apps.md)。记事本、完整缩放矩阵与正式 WGC 分发仍待完成。

P3 准入复核：真实经典记事本补验曾通过空文档和已有内容两种场景，但最终复测后台投递后独立读回为空，当前为不稳定、未验收通过；P3 尚未开始。固定工具链部分命令恢复，组件清单仍缺 manifest，正式 WGC 构建未完成。详见 [记事本验收与 P3 准入](reports/2026-12-01-cua-p2-notepad-gate.md)。

文字根因后续：已复现 element_token 的文本回退重新按线程焦点寻址而未命中编辑器；独立修复候选共用原按键的精确原生目标检查，并对标准 Edit 使用有超时的选区插入。真实记事本多次追加、无焦点原生 Edit、未知结果不重放及 15 项上游回归通过。候选尚未接入生产受管资源，正式分发和完整缩放矩阵仍待完成，P2 不记为全部通过。详见 [精确文本目标候选](reports/2026-12-01-cua-p2-exact-text-target.md)。

发行候选补充：固定 Rust 1.97.1 的 release 构建已完成，四份 PE 均通过静态 CRT 检查；实际 ZIP 的来源、hash 与许可证材料复核通过，并补充仅手动触发的 CI 入口（远端未执行）。解压产物静置通过四种 DPI awareness、双屏、遮挡及最小化验收。记事本输入前成为前台已定位为测试启动假设错误：不启动 Driver 也稳定复现；夹具改为在 Driver 启动前用自有见证窗口建立后台前提后，真实记事本四次中文/换行/emoji 追加、独立全文读回与未知结果不重放均通过，原严格断言保留。尚未发布或更新生产资源，完整系统缩放矩阵仍待完成，P2 不记为全部通过、P3 未开始。详见 [发行候选与验证记录](reports/2026-12-01-cua-p2-release-package.md)。

完整缩放与生产接入：经用户授权，在真实 Windows 设置将双屏分别切换到 100%/150%/200%，通过 48 次截图/后台坐标点击和 12 次最小化检查；per-monitor 窗口实际 DPI 分别为 96/144/192，额外验证缩放未生效时测试会失败。结束已确认恢复主屏 150%、副屏 125%。新资源已获授权发布并公开回下载，固定 hash 与三份 exe 校验接入现有 RuntimeService；保留设置页稳定资源 ID，版本改为 0.69.0+deepagent.p2.1，旧授权需重新申请。16 个宿主用例均取得通过记录，另通过最终源码的资源/撤销/真实记事本验证及 11 项前端相关测试。P2 本轮剩余项已完成，P3 未开始。详见 [完整缩放与生产接入](reports/2026-12-01-cua-p2-scale-and-production.md)。

## 1. 结论与本轮范围

采用 **Computer Control 第一方插件 + 电脑操控设置 + Cua Driver Rust 可执行程序 + 既有 MCP/Tool/Approval/RunStore**。第一阶段支持 Windows x64，桌面原生应用和外部 Chrome/Edge 分阶段交付；既有内嵌 Browser 插件保留原来的语义。

Cua 是多语言 monorepo，不是一个单独的 Rust 包。本次接入对象为 `libs/cua-driver/rust`，不是虚拟机 SDK `libs/cua`、Spaces、旧 Python agent 或整套 Cua 产品。模型决策仍由 DeepAgent 的 AgentKernel 执行，Cua 只负责观察和动作。

第一版使用 Rust 编译的 `cua-driver.exe mcp`，复用 DeepAgent 的 MCP 传输、schema 验证、附件、取消树和事件持久化。暂不把上游内部 crate 加进主 workspace，不要求终端用户安装 Python、Node 或 Rust。

下面的 ComputerControlService、受管理 provider、资源授权 scope、设置字段、UI 状态等均为 **本地设计**，不是声称当前系统或 Cua 已提供这些产品 API。需要这些设计，是因为已有插件管理负责包和工具投影，尚未覆盖电脑控制的资源授权、跨对话隔离及即时撤销。

按第 8 节分步实施。P1 先收敛到单个应用、8 小时授权和后台输入；不修改现有用户授权配置或 `借鉴/` 源码，不提前接入外部浏览器。

## 2. 已核对的事实

### 2.1 本地 Cua 基线

- 本地 checkout：`借鉴/cua`，commit `d96a8caa6ef06502394b703d8f2ee263bdf4e42d`，2026-11-30。
- Driver workspace 版本为 `0.69.0`，工具链固定 `1.97.1`；这不代表已验证该 checkout 能在本机成功构建。
- `cua-driver` 提供 CLI/MCP；`cua-driver-sdk` 是 `rlib/cdylib`，并声明 `publish = false`，不能把内部 SDK 当成已发布 crates.io 接口。
- Windows/Linux 无显式服务端点时，stdio MCP 使用自己拥有的直接 runtime；不必连接用户系统中已有的全局 daemon。
- Driver 默认 `standard` 模式会放行多种观察和输入操作；DeepAgent 的 UI 授权不能靠上游默认模式自动实现。
- `bounded` 模式支持宿主提供 capability manifest，按工具、应用、文件及浏览器资源收窄；模式和 manifest 在 runtime 启动时确定，改变后需重启。
- Windows 输入默认尝试 `background`，不支持时返回 `background_unavailable`，不能静默切换到前台。
- Cua 已有 Chromium CDP 路径及 existing-profile 授权机制，接入它不以安装 Playwright 扩展为前提。

主要依据：

- [Driver README](../借鉴/cua/libs/cua-driver/README.md)
- [Driver Cargo workspace](../借鉴/cua/libs/cua-driver/rust/Cargo.toml)、[工具链](../借鉴/cua/libs/cua-driver/rust/rust-toolchain.toml)
- [SDK Cargo manifest](../借鉴/cua/libs/cua-driver/rust/crates/cua-driver-sdk/Cargo.toml)
- [直接 stdio runtime](../借鉴/cua/libs/cua-driver/rust/crates/cua-driver/src/proxy.rs)
- [权限模式与资源 manifest](../借鉴/cua/docs/content/docs/cua-driver/guides/permissions.mdx)
- [Windows 行为说明](../借鉴/cua/libs/cua-driver/rust/Skills/cua-driver/WINDOWS.md)
- [浏览器绑定与已有 Profile](../借鉴/cua/docs/content/docs/cua-driver/guides/browsers.mdx)

### 2.2 DeepAgent 现状与缺口

| 已有边界 | 当前事实 | 本次接入用途/缺口 |
| --- | --- | --- |
| ComputerSettings | Chrome 卡片与弹窗为静态 UI，安装按钮只关闭弹窗，保留了 Codex/OpenAI 专属文案 | 替换成真实状态、授权管理与动作 |
| PluginService / PluginPreparation | 具有插件启用、准备、健康、ready generation 和 MCP owner 管理 | 继续拥有包生命周期；不能在插件刚启用时启动宽权限 Driver |
| PluginRuntimeProjection | 已投影 skills、MCP 及 plugin 来源 | 复用来源信息，增加受信任 Cua provider 的受管理准备路径 |
| runtime_payload | 已验证、解压并恢复插件 `runtime.zip` | 可复用打包验证；第一版建议复用 RuntimeService 按需下载驱动，不同时维护两套安装路径 |
| RuntimeService | 支持按平台下载、校验、安装与取消；部分资源允许未固定 checksum | Cua 可执行代码必须固定发行版本和 SHA-256，不能沿用“首次下载记账即可信” |
| McpClient / rmcp | 已迁移至官方 Rust SDK；SDK 协商版本，宿主 LegacyVersionGuard 拒绝未知及 modern 协议；已有 `2024-11-05` / `2025-06-18` 回归 | 复用现有协商，补 Cua 实连与错误响应回归，不重写协议客户端 |
| McpToolAdapter | 统一 Medium 风险、Network 权限 | 电脑控制必须有宿主赋予的专用能力与资源检查，不能以普通 MCP 网络授权代替 |
| ApprovalScope::ToolSession | key 只有 `(tool, risk)`，进程内保存，没有参数/目标身份 | 不能用于“只允许这个应用/网站”的授权 |
| screen_capture / MCP images | 已有窗口截图、图片字节校验和附件存储 | 直接复用，不新增 screenshot store |
| InputLeaseRegistry | 管理同一聊天 session 的运行输入排队 | 不能充当全桌面、跨聊天的键鼠控制锁 |
| SandboxBackend | 当前边界主要是一发命令执行 | 不能宣称 shell 在 Sandboxie 中，Cua 的宿主桌面控制就自动被同样隔离 |

依据：[电脑设置页](../apps/desktop/src/components/settings/ComputerSettings.tsx)、[插件准备](../crates/deepagent-app-core/src/plugin_preparation.rs)、[插件投影](../crates/deepagent-app-core/src/plugin_runtime.rs)、[资源服务](../crates/deepagent-app-core/src/runtime_service.rs)、[MCP 版本](../crates/deepagent-mcp/src/protocol.rs)、[握手校验](../crates/deepagent-mcp/src/client.rs)、[MCP 工具适配](../crates/deepagent-mcp/src/adapters/adapter.rs)、[审批桥](../crates/deepagent-app-core/src/approval_bridge.rs)、[运行输入租约](../crates/deepagent-runtime/src/input.rs)。

## 3. 插件与设置各管什么

| 入口 | 职责 | 可信数据来源 |
| --- | --- | --- |
| 插件页 Computer Control 卡片 | 安装/启用/停用、版本、能力说明、依赖状态、跳转电脑操控设置 | 既有 PluginService |
| 电脑操控设置 | 桌面/浏览器授权、应用和网站范围、前台操作许可、查看控制归属、撤销与停止 | SettingsService + 运行时状态投影 |
| 按需下载资源 | 下载/取消/修复/移除 Driver，显示平台、版本和校验结果 | 既有 RuntimeService |
| MCP 页 | 展示来自 Computer Control 的受管理连接、状态与诊断，跳转设置 | 既有 MCP 状态，不复制为独立手工服务器 |

**插件启用位只有一份。** 设置页“启用电脑控制”若提供，应调用同一插件启停入口，不能另外写一个不同步的总开关。桌面/浏览器可有独立能力许可，但不能反向启用已停用插件。

有效操作必须同时满足：插件已启用、驱动产物通过校验、平台支持、当前 host/run 允许、目标授权有效、运行实例就绪、调用时 revision 未失效。

“已安装”“已启用”“已就绪”“当前正在控制”必须分开显示。授权被撤销后，旧 ready snapshot 不能继续执行。

沿用现有性能边界：设置页只读已发布状态与持久化结果，不在挂载时扫描驱动、探测环境或重新握手，不新增定时在线轮询。启动时的产物/能力检查放到后台，手动刷新按实际完成结果更新；缺少资源授权时不能以“启动探活”为由启动宽权限实例。AI 请求装配继续只读既有 ready snapshot，不能等待安装或驱动准备。

### 3.1 插件包建议

沿用 `.codex-plugin/plugin.json`、skills 和图标结构，新增第一方 `computer-control` 包，显示名“电脑控制”，说明执行后端来自 Cua。接口标签可显示 MCP / Interactive / Read / Control，但展示标签本身不授予权限。

驱动由 RuntimeService 管理为一个普通 capability 资源，不为它新增 Node/Python/Java 一类的 RuntimeKind。插件包携带固定版本、平台及完整性元数据；实际受管理资源路径由宿主解析成绝对可执行路径。

受信任内置插件进入专用准备边界，宿主在授权后生成配置、claim MCP owner 并调用现有 `prepare_server_with_cancel`。不能把静态 `.mcp.json` 直接作为全局宽权限 Cua 连接发布。该准备能力仅适用于校验过的内置 provider，不能因为用户插件叫 `computer-control` 或服务器名带 `cua` 就获得宿主信任。

插件不携带另一套 agent、任务循环、事件库或审批中心。若需要发布上游 skill，保留来源、许可证和固定版本，并按本系统已有 skill 选择机制加载；skill 文字不能成为权限执行边界。

## 4. 执行架构

```mermaid
flowchart TD
    P[插件页] --> PS[PluginService]
    UI[电脑操控设置] --> SS[SettingsService / 统一授权范围]
    PS --> CC[ComputerControlService：宿主编排]
    SS --> CC
    RS[RuntimeService：固定版本驱动] --> CC
    CC --> MS[既有 McpService / owner / stdio]
    MS --> D[私有 Cua desktop runtime]
    MS --> B[私有 Cua browser runtime]
    K[AgentKernel] --> T[既有 ToolRegistry + 资源授权适配]
    T --> A[既有 ApprovalGate]
    A --> MS
    MS --> E[既有 ToolOutput / 附件 / run_events]
```

ComputerControlService 是 app-core 内的小型宿主编排模块，不新建通信框架。只负责：派生状态、编译已授权资源范围、请求现有 MCP 管理器准备/回收实例、在撤销时关闭通道。它不拥有第二份插件开关、授权数据库、run store、工具注册表或取消树。

Tauri 只做状态、设置、授权响应和停止操作的桥接。模型调用仍走 ToolRegistry，不增加绕过运行内核的“前端直接点击电脑”执行入口。

### 4.1 实例隔离和配置

- Windows 第一版选择独立 stdio 直接 runtime，不接用户已有 daemon，不安装开机启动服务，不开额外 HTTP 监听。
- 按 `(host, chat/session, profile, authorization revision)` 隔离 owner/实例和 Driver 状态目录；MCP 实例的资源 scope 不按所有聊天授权的并集生成。
- Cua 的 `session` 字符串是生命周期标签，不能作为另一个聊天的凭证；模型不能指定/重用别人的 owner、授权 revision、profile 或 manifest 路径。
- `bounded` 模式和 capability manifest 由宿主生成，宿主控制 `CUA_DRIVER_PERMISSION_MODE`、`CUA_DRIVER_CAPABILITY_MANIFEST_FILE`、`CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED`、`CUA_DRIVER_RS_HOME` 等已核对的环境变量。
- 额外用 Cua policy 限制输入为 background；前台许可必须由宿主显式生成对应 policy，不能因模型传入 `delivery_mode: foreground` 就扩大授权。
- 首次安装、观察连接元数据、能力发现可以准备；尚未取得目标授权时，不启动能观察所有应用或点击全桌面的通用实例。
- 驱动状态、manifest、文件目录必须处于应用管理目录，做路径边界检查。该保护不声称隔离同用户恶意宿主进程。
- Cua 启动时读取的权限配置改变后，先使旧实例失效，关闭旧连接，生成新 revision，再准备新实例；不能只刷新设置 UI。
- 重启或自动重连不续期授权。宿主检查绝对过期时间，生成的 Driver TTL 只能是剩余有效期，过期/撤销不得重连恢复。

### 4.2 桌面与浏览器分开授权

**Desktop profile（当前）**：显式授权所有本地应用，运行时仍按真实可执行身份及精确 PID/window 绑定，每次仅准备一个应用的 bounded Driver。默认 background，不开放整屏截图或全局键鼠投递；不按应用名称排除浏览器、终端等软件。旧单应用授权兼容保留原范围，直到用户重新授权。

**Browser profile**：只暴露所需 typed `browser_*` 工具和最小生命周期工具，资源按 origin / profile / 绑定窗口或 tab 收窄；排除可读写任意页面的通用桌面输入、截图与 legacy page 路径。已有登录 Profile 单独授权，不因插件启用、MCP connect 或“允许点击”而自动放行。

Cua 的 origin 范围与通用桌面动作仍分 runtime。隔离浏览器工具保留精确 origin/profile 边界；但用户另行授予“所有应用”后，桌面工具可以观察和操作浏览器应用窗口，不受该独立浏览器授权的网站清单约束。不能把 origin 清单宣称为全应用授权下的全局站点隔离。Driver 保持 `desktop.display: false`。

设置页提供“所有应用”授权；它覆盖应用窗口，不等于复制桌面，也不增加整屏键鼠、自动启动应用或自动提权能力。

### 4.3 MCP 接入复用已完成的 SDK 版本协商

Cua legacy initialize 固定返回 `2025-06-18`，另有 modern `2026-07-28`。初稿所述“DeepAgent 只接受 `2024-11-05`”已因官方 SDK 迁移而过时。这次仍不能仅添加一份 `.mcp.json` 就视为可用。

继续使用 `sdk.rs` 的 SDK 配置、LegacyVersionGuard 以及每个物理连接唯一的 SDK session，验证响应形状和宿主版本准入。保持旧服务器兼容；同步核对 `2025-06-18` 的 stdio 生命周期及本项目实际使用的方法/结果，不以“放宽字符串比较”代替协议支持。[官方生命周期规范](https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle)要求客户端只在服务端选择的版本可被自身支持时继续，并在初始化成功后发送 initialized。

第一版使用已验证的 legacy tools/list + tools/call。暂不为 Cua 单独实现 modern discovery 或把所有 MCP 连接升级到 `2026-07-28`。相关版本协商补充上游官方规范依据与旧版回归后再落代码。

### 4.4 工具投影与结果

- 在现有 `attach_mcp_tools` 边界中，根据可信 provider 来源选择带资源授权检查的适配；默认 MCP 行为保持兼容。
- 增加宿主拥有的电脑观察/电脑控制能力（具体 Permission 枚举及序列化字段在实施时统一更新）；不把本地键鼠操作误表述成 Network 权限。
- 截图发送至模型另需符合模型/数据外发政策；浏览器外网访问也独立检查，不能混同本地控制授权。
- 第一版允许集只包含观察、选择目标、快照、点击、输入、按键、滚动和会话结束等已验证操作。排除 shell、外部进程终止、任意文件传输、感知扩展安装和权限自修改工具。
- 未分类工具默认不发布；上游新增工具或改变 schema 后，重新审查 allowlist，不能随 discovery 自动获得更大权限。
- 观察返回的 ref/element token/capture identity、窗口绑定及 stale 错误按上游契约保留；观察后操作，操作后验证。导航、重连或新快照后不得复用失效引用。
- 使用既有 MCP 图片适配与 AttachmentService；模型是否支持图片以及 tool-result 图片由现有 provider capability 判断。文字树可用时支持结构化观察，不能对不支持视觉的模型假定其能处理截图。
- 维持 `remote outcome unknown` 语义，失联或取消后不自动重放点击、输入、提交等动作。

## 5. 授权、接管和停止

### 5.1 统一授权范围

在现有 ApprovalGate / PendingApprovals / SettingsService 内增加资源范围，不再新建审批中心。一个电脑授权至少绑定：可信 provider 标识与版本、host、应用可执行身份或 browser origin/profile、动作类别、是否允许前台、授权期限及 revision。运行授权再绑定 chat/run。

现有 `(tool, risk)` 的 ToolSession 不能表达这些约束。实施时为电脑控制提供资源型 scope，限制审批 UI 可选项，并在每次派发前重新读取有效范围；不得把“允许记事本输入”存成“本进程所有 type_text 都允许”。

建议选项：本次操作、当前对话对这个目标允许、在设置中对这个目标持续允许。持续授权存放在已有设置/授权边界，只保存声明，不保存 PID、window id、capture token、CDP endpoint 或连接凭证；运行时重新校验目标身份。应用路径、签名/产物身份发生改变时重新确认，而不是仅凭显示名沿用授权。

用户明确限定：computer use 只允许现有 `AutoReview`（自动审核）和 `FullAccess`（完全访问）模式；`AlwaysAsk`（请求批准）模式不发布且不执行电脑工具，不能通过弹出一次审批绕过这个限制。这一准入检查必须独立于资源授权，在工具发现及派发时均执行。资源授权 UI 不改变当前运行权限模式。

FullAccess 等运行政策不能绕过用户明确关闭的插件、电脑控制资源范围、禁用的前台动作或已撤销授权。普通工具权限也不能由设置页悄悄放宽。

### 5.2 停用、撤销、取消与接管

顺序：先提高授权 revision/关闭派发门 → 使排队与旧 snapshot 的执行失效 → 触发既有取消树 → 结束目标 Cua session → 回收 MCP owner/stdio 连接和自有进程 → 发布真实终态。

不能等待一次正在阻塞的 GUI 调用返回后才使授权失效。第一版提供宿主级停止控制入口和可验证的进程关闭兜底；使用现有 stdio 子进程/Windows Job Object 边界，验证不会留下可以继续输入的子进程，也不得为结束控制而终止用户原有应用。

普通 MCP cancellation notification 不保证上游中止已执行的 native 动作。Cua 的 opt-in typed envelope 另有 cancel/close，但本版不把它当作已接入能力。先以独占执行和私有进程回收验证停止闭环；若需要更细粒度取消，再单独实现并测试该协议。

第一版同一宿主串行执行电脑变更操作，防止两个聊天争夺同一窗口或前台。此锁仅调度硬件资源，不复制 run/input 状态机。当前 InputLeaseRegistry 继续负责聊天输入排队。

用户停止、撤销、插件停用或授权过期后，不自动恢复控制。已产生的点击/输入不声称能够回滚；无法证明结果时标记未知并要求重新观察。

“后台”指上游在受支持窗口中使用后台输入路径，不表示复制用户当前桌面或应用状态，也不保证每个应用都支持最小化/遮挡操作。需要独立可视化工作环境时，必须另设计隔离浏览器 Profile、独立桌面或 VM，不能把它当作 Cua 已具备的通用克隆功能。结束时回收驱动、连接、临时 manifest 和自有资源，不终止用户应用。

手动接管以可见的“停止控制”和独立停止入口为第一版硬要求。物理键鼠输入自动暂停只有验证其可跨应用可靠检测后才在 UI 承诺；不能仅凭 Cua 演示默认具备。

## 6. 设置页和插件页交互

### 6.1 插件卡片

名称“电脑控制”；简介“控制你授权的桌面应用和浏览器”；显示插件启用状态和驱动依赖状态；提供“配置”跳转电脑操控设置。启用插件不等于授权全机，停用必须触发上一节停止流程。

### 6.2 电脑操控设置

沿现有工作台风格和 shadcn 组件实现四个平级区域：

1. **控制组件**：Cua Driver 的未下载/准备中/已安装/连接中/就绪/异常状态，真实版本，安装、取消、修复及诊断入口。
2. **桌面自动化**：显示“所有应用”，选择观察或观察与后台输入，经现有审批授权并显示有效期；支持撤销。未授权时不向模型发送窗口内容。
3. **浏览器**：Chrome/Edge 可用性、隔离 Profile 或已有登录 Profile、浏览器准备状态、站点授权和连接检查。使用 Cua CDP 方案时显示“配置浏览器连接”，不再显示不存在的“安装 Codex 扩展”。
4. **始终允许与当前控制**：目标、动作类别、范围与有效期；逐项撤销；显示当前对话/目标及“停止所有控制”。

“未下载”“插件停用”“未授权”“需要配置浏览器”“不支持后台输入”“连接失败”要给出不同恢复动作。能力状态由后端投影，前端不凭本地布尔值推断 ready。

删除当前弹窗里的 `openai-bundled`、Codex 扩展和 OpenAI 训练数据文案，改为 DeepAgent 的真实提供方和数据路径说明。截图/网页数据进入当前选择模型时，显示实际服务商语义。

MCP 管理页将连接标为插件管理，不能让用户另存一份同名宽权限 config 作为这个可信 provider 的替代。手工 MCP 属于另一来源，不能继承 Computer Control 的授权。

## 7. 文件落点与最小变更边界

| 位置 | 预计工作 |
| --- | --- |
| `apps/desktop/src-tauri/resources/plugins/computer-control/` | 第一方 manifest、图标、最小 skill、驱动依赖元数据及 notices |
| `apps/desktop/src-tauri/bundled-plugins.json`、`THIRD_PARTY_NOTICES.md` | 按实际分发方式登记 wrapper 与第三方 Driver，不把整个包错误分类为无第三方材料 |
| `crates/deepagent-app-core/src/runtime_service.rs` | 注册固定版本/平台产物，复用下载、校验、进度与取消 |
| `crates/deepagent-app-core/src/computer_control.rs`（拟新增） | 小型宿主编排与授权 revision、目标运行时准备/回收 |
| `settings.rs`、`approval_bridge.rs`、`dto.rs` | 设置持久化、资源型授权与状态投影；兼容老设置默认值 |
| `plugin_preparation.rs`、`mcp_preparation.rs`、`mcp_runtime.rs` | 可信 provider 按授权准备、按 owner 回收、只向对应 run 投影 |
| `crates/deepagent-mcp/src/client.rs`、`protocol.rs` 及相关测试 | 明确支持版本集合和协商、旧服务器回归 |
| `crates/deepagent-tools/src/permission.rs` 及全部消费方 | 电脑观察/输入能力，保持序列化及 CLI/SDK 契约同步 |
| Tauri command、`api.ts`、`types.ts`、`ComputerSettings.tsx`、插件页及 locale | 只增加必要的状态/配置/授权/停止桥接，同一插件启停来源 |

不修改 Cua 平台实现，不把 `借鉴/cua` 当生产运行路径，不复制其业务代码到本项目。内嵌 Browser 工具和其设置保留；外部浏览器的 origin 授权不得复用当前内嵌浏览器的简单域名列表而丢失 scheme/port/profile 语义。

## 8. 实施顺序与验收

### P0：协议和分发探针

- 优先验证固定版本官方产物；如需从本地固定 SHA 独立构建 Driver，不对主项目引入其工具链要求。构建依照上游 `rust/README.md`，先核对本机工具链和磁盘。本轮尝试独立构建，下载较慢，最终以校验过的官方产物完成 P0，不能声称本地源码构建成功。
- 原则上优先锁定经验证的官方稳定发行产物；若从本地 SHA 构建，则由项目 CI 留存产物、来源和 hash，不混称官方发布包。
- 对真实候选运行 initialize → tools/list → 只读调用 → 关闭进程，确认 wire framing、工具 schema、响应预算及退出行为；不进行真实桌面输入。
- 复用并补强 MCP 版本协商回归：老版本仍可连；已实现的新版本可连；未知版本和错误响应被拒绝。**P0 不通过不开始 UI 联调。**

### P1：插件、资源与设置闭环

- 插件默认不获得电脑资源授权；安装/下载、取消、修复、启停状态一致。
- 设置页替换静态内容；目标授权经统一审批生效；受限 runtime 按需准备。
- 先支持单个应用的观察与后台动作；实现停止控制和即时撤销，不把它们留到最后补。

### P2：Windows 真实桌面验收

- 计算器验证确定输出；记事本验证中文/换行；两个同名窗口验证选择和绑定。
- 验证 100%/150%/200% DPI、多屏、窗口被遮挡、最小化、管理员窗口拒绝及 PID/窗口失效。
- 后台不支持时得到结构化错误；未经批准不得自动前台操作。
- 两个聊天同时请求变更时串行；授权不能串用。
- 正在执行时撤销、插件停用、取消 run、关闭应用或驱动异常退出后，不能继续输入、不遗留进程；未知结果不重放。

### P3：外部浏览器

- 当前已通过首个固定 Driver + 系统 Edge 隔离 Profile 探针，覆盖文字树、合成页面独立输入结果、精确 origin、旧引用/错误目标/跨会话拒绝及会话结束清理；不等于完整 P3 验收。应用级 bootstrap 绑定范围、回执拒绝映射与后续宿主授权方案见 [验证报告](reports/2026-12-01-cua-p3-isolated-browser-probe.md)。
- 宿主首批后端已实现独立浏览器授权、同一租约生命周期、隐藏 PID/profile/target/tab 的最小文字树工具，以及每次观察独立的宿主 ref；真实双 Driver 测试先复现 `p1:0` 跨运行碰撞，再通过映射修复并回收两份实例。设置页与生产聊天尚未注册新工具，完整边界矩阵仍待完成；见 [宿主后端验证](reports/2026-12-01-cua-p3-host-browser.md)。
- 设置与主聊天接入：通过 iframe canary 红绿测试后收窄为主框架行重建文字树；授权、范围、有效期和单独撤销接入现有设置/审批。真实注册表测试发现并修复模型初始清单的固定 developer 权限过滤，清单和执行共用权限计算；主/子注册表隔离、重定向、取消、断连及双浏览器回收取得通过记录。Tauri check、tsc、独立 Vite 和相关测试通过；完整 pnpm build 仍有既有搜索设置断言未通过。按用户要求清除已删除的 superpowers 分发登记后，全局插件许可证检查通过（10 个插件、3 个第三方插件），未恢复该插件。完整 P3 和真实新标签页尚未完成；见 [设置与聊天验证](reports/2026-12-01-cua-p3-settings-and-chat.md)，当前模型验收见下文。
- 先隔离 Profile，再显式接入已有 Profile；确认所需 Chrome/Edge 版本和实际准备行为。
- 站点跳转、重定向、iframe、切 tab、stale ref、断连重连及错误 target 都做范围测试。
- 不允许网站时，typed browser 工具拒绝；不能改用通用桌面工具绕过。
- 验证当前配置模型的工具调用与文字树观察；视觉路径再单独验证，不假设所有 DeepSeek 型号都具备同样图片协议。
- 当前配置模型验收已通过：`qwen4-max`（chat_completions）沿用现有 ModelAgent/AgentKernel 完成 7 次工具调用，独立合成页面确认中文输入和一次点击，随后结束浏览器，租约/临时目录清空，运行终态持久化成功。真实运行 84.85 秒；本项不代表完整 P3。见 [真实模型验收](reports/2026-12-01-cua-p3-live-model.md)。
- 多标签页/独立窗口：固定 Driver 的 trusted 后台点击真实打开链接；同一个 computer_browser 增加 tabs / select_tab，用运行私有 ref 和选择前实时 URL 检查限定范围。真实宿主测试覆盖跨标签页中文输入、独立 popup 输入、跨运行/旧引用拒绝、未授权标签页过滤，以及 Driver/浏览器进程和目录回收，96.88 秒通过。视觉探针确认原始合成截图含未授权 iframe 像素，当前截图仍拒绝。见 [标签页与视觉边界](reports/2026-12-01-cua-p3-tabs-and-visual-boundary.md)。
- 当前模型多标签页验收也已通过：qwen4-max / chat_completions 使用 11 次工具调用完成开标签、列举/选择、输入、结果验证和结束，129.29 秒；独立 oracle 与成功终态一致。最终默认回归 4 项、原浏览器宿主回归 3 项及分发/前端检查 15 项通过。严格不抢焦点矩阵、冷启动和视觉路径仍未宣称完成。

### 必跑的项目检查（实施阶段）

按当前仓库配置执行相关 crate 测试、`cargo fmt --all -- --check`；跨 crate 权限/协议变更运行 workspace 回归；Tauri/前端契约变更运行 `pnpm build`。同时执行插件分发许可和 resource 可用性检查，并做真实桌面手动验收。环境阻塞须报告具体失败项，不能以静态检查代替桌面控制验证。

## 9. 分发、数据与明确限制

Driver 核心为 MIT；Spaces、Bench、可选感知扩展有其他许可证。第一版仅取 Driver 核心与经审查的必要依赖，不分发 Spaces、可选 OmniParser/perception 模型，不启用其额外安装工具。依据：[Cua 许可清单](../借鉴/cua/legal/LICENSING.md)。

关闭或按产品政策明确管理上游 telemetry/update 检查，按实际包核对可用开关，不能仅靠假设环境变量。版本更新由 DeepAgent 的资源发布流程拥有，必须重新校验和审查工具契约。

审计仅记录 run/tool call、provider/版本、授权 revision、目标身份摘要、动作类别、结果码、耗时及停止原因；避免将输入文本、cookies、截图 base64、页面正文或凭证写入普通日志。模型证据与截图仍通过现有附件和保留策略处理，不能声称它们从未保存。

Cua 在宿主交互桌面执行，不因本项目 shell 的 SandboxBackend 自动获得 OS 隔离。沙箱专属或远程执行 run 默认不发布本机控制工具；如将来需要 VM/远程桌面，通过明确 host/backend 映射另行设计，不能静默落到宿主桌面。

本方案基于本地源码阅读及 P0 实连。官方 Windows x64 0.69.0 已验证 legacy 握手、受限工具发现、元数据诊断、越界拒绝和 stdio 回收；本地源码构建、GUI 任务或许可证依赖全量审计尚未完成。后台输入、浏览器准备及执行中的停止/撤销均以 P1/P2 的实际证据决定能否进入发布。
