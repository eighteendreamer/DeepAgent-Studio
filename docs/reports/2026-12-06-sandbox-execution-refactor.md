# 沙箱执行链路改造

本轮落实 `docs/reviews/2026-12-06-sandbox-boundary-codex-review.md` 中的执行边界，
沿用 AgentKernel、RunEnvironment、CommandExecutor、SandboxBackend、审批和 run_events。
没有替换 Sandboxie，也没有新增工具注册、取消或审批中心。

## 实现

### 权限状态

- `EffectivePermissionProfile::from_parts` 成为实际权限字段的统一解释入口，
  SettingsService、预设和 RunConfigOverlay 共用它。
- SettingsView 增加可空的 `effective_permission_preset`，由后端与实际权限匹配。
  Composer 只投影这个结果，不再用旧的 `active_permission_preset` 冒充实际状态，
  也不在前端复制权限组合算法。
- 不匹配任何预设的已有配置显示“自定义权限”；下拉仍保留原来的三个预设。
  选择一个预设仍原子更新权限字段，未自动把混合配置升级为完全访问。
- 设置变动刷新投影；同一窗口的陈旧异步读取不能覆盖新结果。
- 执行适配器捕获不可变 SandboxMode。兼容宿主也获得本轮专用适配器，
  RunEnvironment 不再更新共用执行器的 atomic 模式。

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
- Sandboxie 官方 `Sandboxie/apps/ini/update.c`：`set <section> *` 删除指定配置段。
- Sandboxie 官方 `Sandboxie/apps/ini/query.c`：query 查询指定段/设置。
- Sandboxie 官方 `Sandboxie/apps/start/start.cpp`：`/box`、`/wait`、`/silent`、
  `/terminate`、`delete_sandbox_silent` 的实际处理。
- [Sandboxie ReadFilePath 文档](https://sandboxie-plus.com/sandboxie/readfilepath/)。

具体资源所有权和文件锁布局属于本地设计：采用独占命名与恢复标记，
用于适配 Sandboxie 的 box 配置/终止粒度，并由并发取消及遗留恢复实测验证。

## 验证

测试输出放在 D 盘 `D:/DeepAgent-TestTemp/sandbox-refactor/`，不提交运行日志或用户数据。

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

## 兼容和边界

- 没有数据库迁移，也没有自动改写用户当前权限或 Git 配置。
- SettingsView 新字段为可空投影，已有 JSON 字段保留；旧混合配置继续按实际限制运行。
- Rust 内部移除了直接 fallback 和共享模式句柄接口。仓库内消费方已更新；
  外部嵌入者应使用后端 registry 和运行捕获的权限，不再依赖修改共享执行器状态。
- 此次是 Windows Sandboxie 路径实机验收。未验收 macOS/Linux；未把 `.wsb`、MXC
  或交互 PTY 的支持算成本轮实现。
- 隔离资源恢复使用执行宿主的临时根目录；跨根目录搬迁或系统清空 TEMP 的情况不在本轮恢复验收内。
- 尚未运行长时间压力测试；不声称完成独立安全审计或所有沙箱能力的验收。
