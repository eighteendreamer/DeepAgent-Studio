# 沙箱执行链路改造

本轮落实 `docs/reviews/2026-12-06-sandbox-boundary-codex-review.md` 中的执行边界，
沿用 AgentKernel、RunEnvironment、CommandExecutor、SandboxBackend、审批和 run_events。
没有替换 Sandboxie，也没有新增工具注册、取消或审批中心。

## 实现

### 权限状态

- 首次实现错误地把沙箱限制组合投影成“自定义权限”，现已撤除这个显示、翻译、
  可空 DTO 字段和匹配算法。界面只有请求批准、替我审批、完全访问权限三个选项。
- `approval_policy` 是审批方式唯一存储来源；`get_active_permission_preset` 从它映射，
  不再独立保存 `active_permission_preset`。既有命令名和三个枚举值保留。
- 历史文档通过既有 CAS 加载/更新边界移除旧重复字段；已存在的审批和文件范围优先，
  仅有旧预设字段时兼容转换审批选择。保留未知字段，不扩大已有文件访问范围。
- 两种受控模式使用相同的工作区文件范围，只区别审批由用户还是现有自动审核器处理。
  修正了自动审核预设对文件工具开放全盘、Shell 却仍隔离的不一致行为。
- `EffectivePermissionProfile::from_parts` 统一解释审批和实际文件范围，
  RunConfigOverlay 继续应用项目、单轮和管理策略；沙箱限制不变成新的 UI 权限。
- 选择一个预设仍原子更新审批方式和默认文件范围。完全访问默认直接执行；
  明确的项目/管理限制和单独设置的文件范围由运行时继续执行。
- 设置变动刷新投影；同一窗口的陈旧异步读取不能覆盖新结果。
- 执行适配器捕获不可变 SandboxMode。兼容宿主也获得本轮专用适配器，
  RunEnvironment 不再更新共用执行器的 atomic 模式。

| 用户选择 | 审批路径 | 默认文件范围 | Windows 默认命令后端 |
| --- | --- | --- | --- |
| 请求批准 | 既有 PolicyGate 转用户审批 | 当前工作区 | Sandboxie |
| 替我审批 | 既有 SafetyClassifier 审核，高风险可转用户审批 | 当前工作区 | Sandboxie |
| 完全访问权限 | 普通审批直接允许，仍保留明确规则和管理约束 | 全盘 | Direct |

这张表描述预设的默认值，不会把明确的只读策略当作执行器可自动解除的限制。
文件读取/写入工具继续使用既有 WorkspaceRoot/FsAccess 边界；本地 Shell 命令由
SandboxBackend 包装和执行，不为文件工具另开一套进程沙箱。

### 进程准备

- 在现有 bash_tool 内增加 `PreparedShellCommand`，宿主与 Sandboxie 共用可执行路径解析、
  参数构造、PowerShell 编码、Cmd raw 参数和长命令脚本所有权。
- Sandboxie 不再自行探测并选择 pwsh，也不再维护第二份 PowerShell 编码器。
  Start.exe 接收执行主机已解析的绝对 Shell 路径。
- Windows `Command::get_args()` 会包含 `raw_arg` 文本；转换时保留其 raw 属性且只附加一次，
  已用真实 Cmd 回归验证，避免引入第二次转义或重复执行。
- WSL 中的工作负载不能由宿主 Sandboxie 声称已隔离；该组合明确返回不支持，
  不自动换成宿主执行。

### 执行资源与恢复

- 每条 Sandboxie 命令使用一个随机、独占的 `DAStudio_…` box，
  准备、配置、输出、取消和清理都属于这次 invocation。
- 项目选择/兼容初始化入口只检查状态，不再向全局 DeepAgentStudio box 追加目录权限。
  运行不消费历史全局 box 的权限；历史 box 内容未自动删除。
- ReadOnly 用 ReadFilePath 保留读取、拒绝工作区写入；WorkspaceWrite 仅开放本次工作区。
  配置应用成功并能读回 Enabled 后才启动工作负载。
- stdout/stderr 和长脚本位于临时资源的 work 子目录，无需在用户项目中创建捕获文件。
  宿主所有权记录和排他文件锁位于其父目录，并作为 ClosedFilePath 保护。
- 取消、超时终止本次 box。不会对固定共享 box 执行 `/terminate`。
  deadline 包含准备阶段；放弃准备不会在后台继续启动工作负载。
- 正常结束后终止剩余子进程、删除本次 box 内容和配置、释放临时资源。
  后台常驻进程不能依赖这条一次性沙箱命令路径在返回后继续存活。
- 清理失败保留记录、记录错误，并向已完成的工具结果补充清理状态；
  不重跑已经执行的命令。下一次准备时只恢复同一临时资源根目录下有标记、
  未被活跃进程锁定的自有资源。恢复验证路径边界，不清理其他用户 box。

### 失败和授权

- 删除 Sandboxie 底层的宿主 fallback 开关及其重试分支。
- Windows Desktop 默认隔离意图保持为 Sandboxie；缺少后端时不在选择阶段自动改成 Direct。
  明确选择完全访问且没有更高层隔离约束时，仍由 RunEnvironment 解析为 Direct。
- Shell 启动未形成捕获文件时返回启动阶段错误，不把空结果伪装成执行完成。
- 现有审批 Hook、权限规则、运行终态、replay 和事件存储保持原链路。

## 官方实现依据

- Codex 本地参考提交 `ac2a31a717`：PermissionProfileState、SandboxManager、
  DetectedShell、SandboxCommand、WrappedSandboxCommand；详见前置复核报告。
- 本次重新核对 `sandboxing/src/manager.rs::should_sandbox/select_initial` 与
  `core/src/tools/orchestrator.rs`：审批编排决定是否允许操作，沙箱按有效文件/网络策略执行。
- Claude Code 本地还原源码 `src/tools/BashTool/shouldUseSandbox.ts` 与
  `src/utils/permissions/permissions.ts`：是否包装 Bash 与审批模式分别判断，
  明确的拒绝/询问规则优先于 bypass 模式。这是本地源码版本的依据，未声称覆盖最新发布版。
- Sandboxie 官方 `Sandboxie/apps/ini/update.c`：`set <section> *` 删除指定配置段。
- Sandboxie 官方 `Sandboxie/apps/ini/query.c`：query 查询指定段/设置。
- Sandboxie 官方 `Sandboxie/apps/start/start.cpp`：`/box`、`/wait`、`/silent`、
  `/terminate`、`delete_sandbox_silent` 的实际处理。
- [Sandboxie ReadFilePath 文档](https://sandboxie-plus.com/sandboxie/readfilepath/)。

具体资源所有权和文件锁布局属于本地设计：采用独占命名与恢复标记，
用于适配 Sandboxie 的 box 配置/终止粒度，并由并发取消及遗留恢复实测验证。

## 验证

测试输出放在 D 盘 `D:/DeepAgent-TestTemp/sandbox-refactor/`，不提交运行日志或用户数据。
下表记录首次执行链改造；撤除额外权限状态后的检查列在其后。

| 检查 | 结果 |
| --- | --- |
| 权限真实失败回归 | 改造前因缺少有效投影失败；改造后跨实例、限制修改、重启读取通过 |
| 进程执行回归 | 29 项通过，包括 PowerShell、Cmd、长脚本、Unicode 路径、取消与进程回收 |
| 权限/配置/后端定向回归 | 58 项通过；另有 8 项已有手动后端用例保持忽略 |
| 初轮真实 Sandboxie | 4 项通过：输出/退出码、并发取消、只读/可写、遗留恢复与活跃租约 |
| 恢复元数据保护后的复测 | 沙箱专项 11 项全部通过，包含 4 项真实 Sandboxie；结束后无临时 box/租约目录残留 |
| 前端定向回归 | 44 项通过 |
| 单按钮真实浏览器脚本 | 通过；没有调用模型或更改用户会话 |
| pnpm build | 通过，Vite 构建保留既有大 chunk/外部化提示 |
| pnpm exec tsc --noEmit | 通过 |
| Tauri 原生构建及启动 | 最终普通 `pnpm tauri dev` 编译通过，已启动更新后的 DeepAgent Studio 进程；未重新执行完整桌面 UI 验收 |
| AppCore 全量 | 1795 通过、22 失败、41 忽略，不能记为全量通过 |
| cargo test --workspace --offline | 已尝试，为先完成沙箱专项而中止；未获得 workspace 全通过结果 |
| 严格 Clippy | 被未修改的 deepagent-runtime/src/loop_engine.rs:55 type_complexity 阻断 |
| workspace fmt | 未通过，存在其他文件格式差异；本轮独立修改文件的定向 rustfmt 检查通过 |

全量失败包括 Hook、用量、会话记忆及编译时序测试；部分是缺少测试文件或超时，
本轮没有完成这些失败的基线归因，不把它们直接归类为已知旧问题。

三档权限收敛后的验证位于 `D:/DeepAgent-TestTemp/sandbox-three-modes/`：

| 检查 | 结果 |
| --- | --- |
| 设置、运行配置、运行环境、审批、catalog 定向 Rust 测试 | 111 项通过，1 项已有忽略；包含真实文件读写范围、重启、旧字段退役和并发设置检查 |
| 受影响的 skill activation 集成测试 | 2 项通过 |
| Composer 组件回归 | 5 项通过；改造前复现为 `custom`，改造后三个既有模式全部通过 |
| 真实浏览器脚本 | 单按钮、三个权限标签、菜单包含三项、Escape 关闭及后端状态刷新通过；使用合成 IPC，不改生产权限 |
| `pnpm build` | 完整通过，包含 TypeScript 检查及既有构建门禁 |
| CLI / Tauri 原生构建与启动 | 普通 `pnpm tauri dev` 的 sidecar、桌面构建通过，已启动更新后的桌面进程 |
| 工作区设置专项 | `cargo test --workspace --target x86_64-pc-windows-msvc --offline --lib settings:: -- --test-threads=1` 编译通过；运行参考依赖 `async-openai-macros` 的测试程序时报 `0xc0000135 / STATUS_DLL_NOT_FOUND`，未完成整组测试 |
| 定向 rustfmt / diff 检查 | 通过 |

工作区专项的 DLL 问题在补充测试进程 PATH 后仍存在；未修改产品代码或系统配置绕过。
此次没有重跑未筛选的 workspace 全量和严格 Clippy，不把上述定向通过视为全仓通过。
浏览器脚本使用独立 Composer 测试页，未验收所有真实桌面页面的菜单定位/点击区域。

## 兼容和边界

- 没有数据库表结构迁移；读取旧 settings 文档时经既有 CAS 边界移除重复预设字段，
  不自动改写已有审批/文件范围，也不改 Git 配置。
- 撤除本轮新增的 SettingsView 可空投影；三个 UI 选项与既有 Tauri command 保留。
  AppSettings 的重复预设 Rust 字段删除，仓库内构造方已更新；历史 JSON 经兼容加载转换。
  旧混合配置继续按实际限制运行，显式选择预设会应用对应默认范围。
- Rust 内部移除了直接 fallback 和共享模式句柄接口。仓库内消费方已更新；
  外部嵌入者应使用后端 registry 和运行捕获的权限，不再依赖修改共享执行器状态。
- 此次是 Windows Sandboxie 路径实机验收。未验收 macOS/Linux；未把 `.wsb`、MXC
  或交互 PTY 的支持算成本轮实现。
- 隔离资源恢复使用执行宿主的临时根目录；跨根目录搬迁或系统清空 TEMP 的情况不在本轮恢复验收内。
- 尚未运行长时间压力测试；不声称完成独立安全审计或所有沙箱能力的验收。
