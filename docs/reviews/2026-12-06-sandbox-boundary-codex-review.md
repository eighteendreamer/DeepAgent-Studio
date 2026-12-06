# 沙箱执行边界复核：以 Codex 源码为参照

日期：2026-12-06。范围：权限状态、沙箱选择、Shell 准备、启动、取消与输出。
不涉及更换沙箱产品、重写 AgentKernel、增加设置页面或重建工具/审批中心。

## 依据与适用范围

本地参考是 `借鉴/codex`，提交 `ac2a31a717`，提交日期 2026-12-02。
下述结论描述该源码版本，不能据此断言当前安装版 Codex 启用了哪个后端。
参考目录只用于设计查证，没有复制其业务实现。

| 边界 | Codex 依据 | 本系统对应边界 |
| --- | --- | --- |
| 受约束的权限快照 | `core/src/config/resolved_permission_profile.rs` 的 `PermissionProfileState` | `SettingsService`、`RunConfigOverlay`、`RunEnvironment` |
| 审批编排 | `core/src/tools/orchestrator.rs` 的 `ToolOrchestrator::run` | 现有 Hook、PolicyGate、审批桥 |
| 沙箱选择与启动转换 | `sandboxing/src/manager.rs` 的 `SandboxManager::select_initial/should_sandbox/transform` | `SandboxBackendRegistry`、`SandboxBackendCommandExecutor` |
| Shell 解析 | `shell-command/src/shell_detect.rs` 的 `DetectedShell/get_shell_path` | `bash_tool.rs`、`sandboxie_service.rs` 中目前各自构造 |
| 已准备启动请求 | `sandboxing/src/launch.rs` 的 `WrappedSandboxCommand` | `CommandExecutor`、`SystemExecutor`、Sandboxie 适配器 |
| 取消及输出回收 | `core/src/exec.rs` 的进程组终止和输出读取 | Runtime 取消、SystemExecutor 进程回收、Sandboxie `/terminate` |

以上 Codex 路径均相对于 `借鉴/codex/codex-rs/`。

## Codex 的结构要点

1. **权限和审批分开。** 是否要用户批准，与文件/网络权限以及实际执行后端分别表达。
   `PermissionProfileState` 持有受约束的快照；传统配置入口也转换成同一个快照。
   审批允许不会自行变成另一套权限来源。
2. **后端先表达意图，再做能力检查。** `should_sandbox` 判断所需隔离，
   `select_initial` 按执行主机选实现，`transform` 构造可启动请求。
   强制隔离却没有可用后端时，转换返回错误。
3. **进程启动接收结构化输入。** `SandboxCommand` 包含 program、args、cwd、env；
   `SandboxExecRequest` 记录实际后端和权限。后端包装的是已准备的执行请求。
4. **Shell 解析只做一套。** `DetectedShell` 同时保存类型和路径。
   对 Windows Sandbox 不可访问的 Store PowerShell，有单独的兼容性判定，
   不把“宿主能找到”当作“隔离环境一定能启动”。
5. **失败重试受编排控制。** `ToolOrchestrator` 管审批、隔离尝试与拒绝后的重试；
   扩大权限的重试要按新的权限审核，不由底层启动器擅自决定。
6. **取消面向实际执行资源。** exec 持有本次进程/进程组，按取消或超时回收并读取输出。

源码中有 Windows RestrictedToken 和 Windows MXC 路径；本系统的
`WindowsSandboxBackend` 是 `.wsb` 虚拟桌面适配，不能把两者当成相同实现。
本轮问题不构成直接迁移到 MXC 的依据。

## 本次已确认的问题

### 1. 权限显示和执行使用不同来源

生产数据只读检查发现：

```text
active_permission_preset = full_access
approval_policy         = full_access
sandbox_mode            = workspace_write
```

对应运行的 `effective_profile` 日志实际为：

```text
local_execution_mode = SandboxiePreferred
sandbox_backend      = sandboxie
fs_access            = Workspace
```

`Composer.tsx` 读取 `getActivePermissionPreset` 显示预设；运行读取实际 policy/mode。
`set_active_permission_preset` 原子更新三个字段，但传统的
`set_approval_policy/set_sandbox_mode` 可以单独改变实际字段，预设仍保留旧值。
所以“完全访问”的标签不代表这次运行实际拥有完全访问。

快照及现有日志不足以识别最后一次写入这些字段的是哪个页面、脚本或进程。
不能据此把工作区限制自动升级成完全访问，也不能把所有问题归咎于沙箱产品。

### 2. Shell 构造重复且启动契约不完整

`deepagent-builtins/src/bash_tool.rs` 的宿主执行和
`deepagent-app-core/src/sandboxie_service.rs` 的沙箱执行分别进行：

- Shell 可用性探测与选择；
- PowerShell 编码和退出码包装；
- Cmd 参数与转义；
- cwd、输出捕获和长命令处理。

沙箱路径通过 `pwsh.exe --version` 探测宿主可用性，传给 Start.exe 的却仍是
`pwsh.exe` 裸名称。Start.exe 随后重新启动并解析这段命令，不能保证两边的解析环境相同。

本机最小实测：裸名称启动未返回并出现启动错误；指定绝对路径后退出码为 0，
标记文件写入了 Sandboxie overlay。只检查宿主路径是否有文件会误判没有输出。
增加的临时 Rust 断言也稳定失败于“收到裸 Shell 名称”，因此没有进入执行。
该临时断言已从正式文件撤下，复现日志保留在 D 盘测试目录。

**把这一处换成绝对路径只能解决触发点，不能解决两套启动准备逻辑的漂移。**

### 3. 同一个沙箱承载不同运行的可变配置

服务固定使用 `DeepAgentStudio` 作为 box 名称。
`initialize_for_project_with_mode` 反复向该 box 追加 OpenFilePath/ClosedFilePath；
初始化失败在 `run_command_in_box` 中通过 `let _ = ...` 忽略。
不同项目、不同模式的规则会进入同一个可变配置，没有按 run 撤销权限的生命周期。

这是源码确认的共享机制；本轮没有执行跨会话读写穿透实测，不把风险说成已发生的数据泄露。

### 4. 取消范围与单次运行不匹配

`run_controlled_with_environment_at_mode` 超时/取消调用
`terminate_box_processes`，终止固定 box 内的进程。
如果两个任务共享该 box，取消其中一个会扩大到另一个任务。
这是调用范围推导出的并发风险，本轮未运行双任务终止实验。

### 5. 下层仍有宿主降级开关

桌面设置 `with_direct_fallback(true)`，Sandboxie 执行失败后可以直接在宿主重试。
`SandboxBackendRegistry::resolve` 对不可用显式后端拒绝执行，但已选择的后端在启动失败后
仍可能走下层降级。启动失败与“用户批准取消隔离”不是同一事件。

不能仅移除这个开关就交付：需要先统一选择意图、能力检查与执行结果，
让审批和日志可追踪实际执行位置，保留明确授权的 Direct 路径。

## 建议改造边界

```text
已有设置/项目配置/单轮覆盖/管理策略
  → 统一解析的有效权限快照（包含来源和约束）
  → RunEnvironment：本次运行捕获快照
  → 现有审批和权限 Hook
  → 执行主机上的统一 Shell/进程准备
  → SandboxBackend：按已决策策略包装请求
  → 本次执行句柄：输出、退出码、取消、超时、回收
  → 现有 RuntimeEvent / run_events / UI
```

### 第一步：收敛权限状态

- 复用 `EffectivePermissionProfile`，在 Settings/RunConfig 层提供唯一解释。
- 三个 UI 预设作为写入意图，传统 setter 转换到同一个更新边界。
- 有效显示、运行选择、工具权限从相同快照派生；前端不复制权限组合判断。
- 保留项目/管理策略的来源；配置与运行实际状态都可区分，不能把受限状态标为完全访问。
- 历史混合配置按实际字段解释，不自动放宽，也不悄悄丢掉用户限制。
- 验证：三个预设、传统修改、跨实例更新、重启、项目限制和并发会话。

### 第二步：统一进程准备

- 在已有命令执行模块建立一处 Shell 解析和参数生成；所有本机后端复用。
- 准备结果包含可执行路径、argv、cwd、子进程环境及临时脚本所有权。
- Sandboxie 只处理它专属的 launcher/capture 适配，不再自选和重写 Shell。
- 根据后端检查可执行文件的可访问性；明确报告 Shell 不存在、权限拒绝、launcher 失败等阶段。
- 验证：包含空格和中文的路径、宿主 PATH 与箱内环境不同、PowerShell 5/7、Cmd、
  长命令、UTF-8/UTF-16、非零退出、输出捕获和启动失败。

### 第三步：收敛隔离资源生命周期

- 在 `SandboxBackend` 内管理本次运行的隔离资源和配置，不在 UI 或工具层创建 box。
- 优先按现有 run_id 分配专属资源；如后端做不到，明确串行或拒绝并发，不能伪装成隔离。
- 配置应用成功才执行，规则随资源回收；不通过全局 append 累积授权。
- 取消只回收本次资源；异常和重启遗留进入现有恢复/清理机制。
- 具体 Sandboxie API/命令需另查官方能力再实现，这是适配方案，不是已验证支持的承诺。
- 验证：A/B 项目隔离、模式切换、A 取消不影响 B、失败清理、崩溃恢复。

### 第四步：统一失败和授权

- Direct 与隔离路径的选择在执行前确定并记录；启动错误保持错误。
- 取消隔离的重试回到现有审批路由，按新权限执行，不能由后端默认重试到宿主。
- 复用现有 run_events、终态和取消机制；增加启动阶段信息时要覆盖 replay 和 UI 渲染。

这是针对本系统现有边界的本地改造方案，参照上述 Codex 的分层原则。
不需要复制 Codex 项目、增加第二套内核或为了本次错误直接替换 Sandboxie。

## 本轮交付及验证

- 只保留用户已明确要求的 Composer 单按钮修改，不提交沙箱侧局部候选或前端权限特判。
- 单按钮组件回归先复现失败，再修正；真实浏览器验证：停止 → 输入/发送 → 入队/停止
  → 停止后空输入禁用发送。
- 完整 `pnpm build` 通过；最终收敛后 `pnpm exec tsc --noEmit` 和 47 项相关测试通过。
- 沙箱结构改造尚未实施；本报告不表示沙箱问题已修复。
- 测试未发送模型请求，生产配置与生产数据检查为只读。
