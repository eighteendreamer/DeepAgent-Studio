# 子代理管理 P4：安装、更新、分级卸载与模型管理入口

## 实现范围

七类 CLI 共用 AppCore 的管理服务。设置页提供安装、检查更新、实例选择、操作预览、两档卸载、取消及失败后重新预览；模型通过 `subagent_manage` 调用同一服务。安装和启用相互独立，安装不会覆盖用户禁用的选择。

本期受管安装配方支持 Windows x64。跨平台执行及其他 CPU 架构不作已完成声明。

## 依据和边界

- 复用项目已有 `RuntimeService` 的下载、校验、解压、临时目录和取消机制，沿用 `RuntimeBroker` 的本机优先／受管回退规则。
- 复用 `install-ledger.json` 的相对路径、归属、来源、版本和 sidecars；SQLite 的 `agent_cli_installations` 是可恢复的界面和选择投影，不新增安装数据库。
- 沿用 P2/P3 的进程 Job、Codex app-server、Claude SDK 控制通道和官方 ACP Rust SDK。协议检查只 initialize，不创建会话、不发 prompt、不代登录。
- 参考本地 `借鉴/Tianshu-harness/src/tools/cli-discover.ts` 的固定 CLI 配方边界。没有复制其业务实现或允许模型提供安装命令。
- 预览票据、实例归属识别和两档删除计划属于本地设计：现有运行时安装服务不负责 CLI 用户数据及启用偏好，因此在现有服务之上补充可测试的管理边界。

## 官方来源

版本在用户请求预览时从官方源解析；下表为本次验收版本，不是生产代码中的固定版本。

| CLI | 本次版本 | 官方来源 |
| --- | --- | --- |
| Codex | 0.173.0 | [官方包](https://registry.npmjs.org/@openai/codex/latest)及匹配的平台包 |
| Claude Code | 2.1.335 | [官方 Windows 包](https://registry.npmjs.org/@anthropic-ai/claude-code-win32-x64/latest) |
| Gemini CLI | 0.72.0 | [官方包](https://registry.npmjs.org/@google/gemini-cli/latest) |
| Qwen Code | 0.29.3 | [官方包](https://registry.npmjs.org/@qwen-code/qwen-code/latest) |
| Kimi Code | 2.9.0 | [官方安装器](https://code.kimi.com/kimi-code/install.ps1)对应的 latest、manifest 及原生二进制 |
| Grok Build | 1.0.100 | [官方安装器](https://x.ai/cli/install.ps1)对应的 stable 和 Windows x86_64 二进制 |
| MiMo Code | 0.1.18 | [官方安装器](https://mimo.xiaomi.com/install.ps1)对应的官方 FDS 发行目录 |

npm 包使用 registry 的 SHA-512 SRI；Kimi 使用 manifest 中的 SHA-256。Grok、MiMo 的已核对安装脚本没有提供上游校验值，因此预览明确说明官方 HTTPS 和本地校验记录的区别，不将首次本地观察称为上游校验。

Gemini/Qwen 安装核心包。上游可选音频、剪贴板和原生扩展没有在本期全部安装，不声称这些可选能力已验收。运行需要的基础 SDK 仍由现有资源管理入口管理。

## 安装与更新

1. 预览记录官方版本、来源、资源目录和额外说明，不触发安装；票据有五分钟有效期，单次使用，最多保留 32 个。
2. 插件关闭或 CLI 启用状态变化会撤销旧票据。真正开始修改前，先撤销并等待该 CLI 的已有任务退出。
3. 下载、校验、解压、环境解析和账本操作在 blocking worker 中执行。版本元数据也复用资源下载通道，保留代理兼容性、30 秒请求截止、1 MiB 上限和取消清理，不放宽通用 HTTP 工具的公网地址规则。
4. 新包放到资源根目录下 `agent-clis/<cli>/version-*` 的独立目录。检查版本与协议；验证用 profile 放在临时目录中，与用户实际 profile 分开。
5. 验证通过后记入既有账本，再投影到 SQLite。数据库投影失败时，新版仍可由下次明确／启动发现从账本恢复；旧版暂不清理。
6. 数据库投影成功后清理账本记录的旧版目录。清理失败保留 sidecar 并返回说明；不先删除正在使用的旧版。

受管 JS 入口直接记录真实脚本路径，由共享 RuntimeBroker 解析有效 Node，不生成绑定某个绝对 Node 版本的永久 cmd 包装器。执行候选优先有效的外部安装，受管实例作为后备。

## 卸载

- **仅卸载 CLI，保留数据**：删除选定实例的程序与归属明确的专用资源，保留共享配置、登录和历史。
- **完全卸载**：展示已识别路径。共享数据需要额外选择，未选择的路径明确显示为保留。
- 受管实例只使用账本路径；已核实的 npm 全局实例通过同 prefix 的 npm 执行 uninstall，禁用生命周期脚本，并核对程序及 shim 是否实际消失。
- 外部 npm 实例必须同时匹配固定包名、package.json 和 shim 引用。官方 Grok/Kimi/MiMo 原生默认位置只删除明确识别的程序。未知安装来源、商店／桌面捆绑实例和不安全路径不猜测删除。
- 多实例只移除选中的实例；其他实例仍存在时保留启用偏好。
- 检查路径边界、已有祖先的 reparse/symlink、预览元数据和账本是否变化。包管理器返回 0 不直接等于卸载成功；残留和失败单独返回。
- 自定义 profile 根目录保留并显示路径，未知位置不扫描。Codex 共享 profile 目前受到保护，选择删除该目录会阻止执行，需要用户通过官方方式处理。系统凭据库内容不在本期删除范围内。

没有为了测试而卸载用户当前安装的 CLI，也没有删除真实账号数据。

## 模型、权限及事件

`subagent_discover` 返回管理入口提示。`subagent_manage` 固定为 preview／apply／cancel，参数没有任意 URL、命令或安装路径入口。apply 的审批上下文由宿主根据票据覆写，携带实际路径、共享数据和阻塞信息，模型提供的 review 无法替代宿主计划。

该工具使用已有 shell／network／write／subagent 能力和 High 风险门禁；仅注入符合现有本地 FullAccess、Direct、无显式沙箱及自定义权限规则的主运行。不进入远程或内部子代理的注册表，不新增审批路由。

操作进度由现有服务 watch 通知 Tauri 的 `agent-cli:changed`，下载通知节流到约 400ms。普通导航读取缓存，不增加空闲轮询或模型热路径探测。调用方 future 被丢弃时取消后台操作，但保留该 CLI 的操作租约直到清理实际完成，防止新任务抢先使用仍被修改的程序。

## 验证记录

先运行缺少管理接口的失败测试，再实现统一服务；另先验证 SHA-512 字段缺失的失败用例，然后扩展原资源安装器。主注册表验收还复现了工具能力声明超出现有 grant、导致工具未进入模型 manifest 的问题，随后将固定配方映射到既有 shell 能力，并保留 High 风险审批。

已执行：

- 管理服务回归，覆盖插件关闭、单次预览、保留显式禁用、取消、任务退出和调用方丢弃后的清理租约。
- 原资源安装器 SHA-512 校验与损坏包保留旧文件；原 LSP 安装集成回归。
- SQLite 单 CLI 投影、事务保护、多实例保留偏好及重开持久化。
- 前端状态／桥接／卡片测试，以及完整前端构建。
- 生产 React 组件的浏览器交互脚本：使用官方 Tauri `mockIPC`，验证七张卡片、安装保持禁用、最新版阻止重复下载、两档卸载、共享数据显式选择、错误后重新预览。零全局扫描、零 pageerror；截图和结果保存在忽略的 target 中。该测试不等同于真实 Tauri IPC 验收。
- 七类真实官方包经实际安装器与生产协议检查：安装、版本、initialize、跳过同版本更新、keep-data 卸载均通过。元数据与包由官方来源预下载到 D 盘、经既有校验逻辑验收，不发 prompt。

最终定向验收已确认：CLI 单元 25 通过／1 个显式发行版用例默认忽略；主注册表 3 通过；原运行时服务单元 19 通过／1 个子进程入口默认忽略；完整 subagent_runner 60 通过／1 个既有 H114 忽略；SQLite 4 通过。主注册表确认管理工具实际进入模型 manifest，且不进入内部子代理注册表。

前端 8 项测试通过。完整构建使用现有有效的 Node 和项目 pnpm 执行；pnpm 默认尝试自动 install 时命中了本机缺失的 Node 24.18.1 启动器，因此仅在本次构建进程设置 `pnpm_config_verify_deps_before_run=warn`，不修改项目或用户环境、不重新安装依赖。构建里的全部检查、TypeScript 和 Vite 生产输出通过；仍有既有的大 chunk 提示。

全仓 `cargo test --workspace --offline -j 1` 已实际执行，受既有 `tests/computer_control_all_apps.rs` 的 9 项编译错误阻塞（首行为 `use super::*` 越过集成测试 crate 根，随后缺失 Fixture、CountingGate 等类型）。本轮未修改该测试，不将全仓门禁记为通过。为控制运行期内存，全仓测试进程限制为两线程；Rust 构建始终单 job，未同时启动两个大型 Rust 构建。

最终管理集成 7 项、SHA-512 集成 1 项、LSP 安装集成 5 项通过。显式发行包验收额外把自有 Codex 测试实例的账本版本改成旧标签：先注入损坏下载，确认旧程序保留；再使用官方包重试，确认新版在不同目录发布、SQLite 更新、旧版目录清理。该用例验证实际安装器的失败回退和发布边界，不代表不同历史版本间的账户数据迁移验收。

`cargo fmt --all -- --check`、最终 TypeScript 检查和 `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 均通过。Tauri 全量格式检查仍包含该文件中既有的 computer-control 等格式差异，本轮没有重排这些无关代码；全特性 clippy 未执行。

当前运行的 Tauri 进程未替换成新版，本轮不声明新的原生 IPC／实机界面验收完成。前端行为已经用生产组件和官方 IPC mock 验证，原生版本需要重新启动 Tauri 开发进程后使用。真实账号任务、完整可选扩展、非 Windows 后端、未知安装来源的自动卸载和系统凭据库清理，不在本期通过声明中。

后续原生验收已执行，发现并修复了外部运行时跨宿主复用旧成功缓存的问题；真实安装、重启持久化及保留数据卸载通过。详见 [原生验收记录](2026-12-04-subagent-manager-p4-native-acceptance.md)。
