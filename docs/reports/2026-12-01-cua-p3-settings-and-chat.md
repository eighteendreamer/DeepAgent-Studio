# P3：浏览器设置与主聊天装配

日期：2026-12-01。本轮接入浏览器授权设置、Tauri 桥接和主聊天工具装配，并收窄首版为隔离浏览器的主框架文字树。仍不是完整 P3 验收；已有登录 Profile、截图模型、标签页切换、完整浏览器/后台兼容矩阵和真实供应商工具调用尚未验证。

## 用户入口与持久化

电脑操控设置新增浏览器可执行文件、每行一个精确 origin、观察/控制权限、有效期和单独撤销。复用 shadcn Input、Textarea、Select、Button 与统一 ApprovalDialog，不增加第二套审批界面。SelectValue 显式提供当前权限的中文/英文占位标签，避免首次打开菜单前显示内部枚举值。

`ComputerStatus` 新增 `browser_grant`，从 ComputerControlService 已发布状态读取；`SettingsService` 继续将浏览器授权保存在原数据库的独立文档。设置页没有新增定时刷新、环境扫描、安装或握手；首次显示和变更事件读取缓存，只有手动刷新走既有 `computer_refresh`。

沿用原 Tauri command，并作兼容扩展：

| 契约 | 行为 |
| --- | --- |
| `computer_authorize(executable, control, origins?)` | origins 缺省/空值走原桌面授权；提供列表走浏览器授权，空列表由后端拒绝 |
| `computer_revoke(scope?)` | 缺省/空值保持总撤销；browser/desktop 只清除对应授权，未知 scope 拒绝 |
| `computer_status` / `computer_refresh` | 增量返回 browser_grant；原字段保留 |

单独撤销先通过共用停止机制回收当前运行，再清除选中授权；另一种授权仍保留，可供新运行使用。总停止按钮继续停止并撤销全部授权。没有自动续期或替用户授权，也没有修改用户真实数据库。

Driver 无 PID 的隔离启动会选择其平台证明的系统浏览器；用户选择的 executable 仍是 hash 身份授权，不能强制 Driver 启动任意路径。若系统实际选择与授权不一致，宿主拒绝并清理。这一限制与前一轮一致，未伪造浏览器选择参数。

## 主聊天装配与权限

ComputerControlService 的缓存入口返回已获准的桌面/浏览器工具集合，经 ChatService、prepared_chat、prepared_tools、MainRunToolset 进入既有主注册表；没有增加 registry、模型循环或 run store。继续仅限本地、无沙箱的 AutoReview/FullAccess 主运行；子代理、远程与沙箱不获得这些工具。

真实注册表测试发现已有实现的工具清单仍使用固定 `PermissionSet::developer()` 过滤，导致 computer 工具虽然注册，却不出现在模型初始清单。现改为 `main_run_permissions` 按当前策略和已通过宿主门禁的工具描述计算权限，工具清单准备和实际运行共用它；`prepare_tool_manifest` 显式接收权限。工具搜索测试的默认开发者权限保持原义，未放宽发现结果的执行权限。浏览器只读授权不授予 ComputerControl；Network 继续由既有权限模型管理。

审批路由保留 single_call，`computer_browser` 不能通过旧会话级 grant 跳过 ChannelApprovalGate。新增测试明确验证策略、模型可见清单、主/子注册表和旧 standing grant 拒绝；没有以“已注册”等同“模型可见”。

## iframe 范围的红绿验证

生产装配前增加允许顶层页面嵌入未授权 loopback iframe 的真实测试。原宿主透传 Driver 合并语义树时，实际出现 `P3_FOREIGN_FRAME_CANARY`，测试失败，日志 `target/cua-p3-frame-boundary-red.log`。

固定 Driver 的行契约提供 frame kind，但没有足够的逐框架 origin 授权信息。首版宿主采用明确的本地设计：只接收 `frame=main` 的 action/content 行，按白名单字段重建文字树，不透传原合并 outline 或其他任意字段；继续为每次观察生成独立宿主 ref。iframe 内容和引用均不开放，同源 iframe 也不属于首版声明的操作范围。没有改成桌面观察或通用脚本绕过边界。

真实复测确认未授权 iframe 的正文和按钮名都不进入 ToolOutput，保留主页面观察和按钮引用；日志 `target/cua-p3-frame-boundary-green.log` 与最终复测 `target/cua-p3-settings-frame.log`。这覆盖实际测试的跨端口 iframe，不宣称穷尽所有跨站 OOPIF、动态 frame 或浏览器版本。

## 验证结果

| 验证 | 结果与证据 |
| --- | --- |
| 新设置契约 TDD | 初次 2 项失败；实现后本轮相关前端/审批/资源检查共 17 项通过，`cua-p3-settings-frontend-tests.log` |
| Rust 状态和单独撤销契约 | 初次缺少 browser_grant/revoke_browser 编译失败；最终默认 integration 4 通过、28 显式忽略，`cua-p3-settings-final-default.log` |
| 主注册表、模型清单、权限策略和子代理隔离 | 最终 3 项通过，`cua-p3-main-registry-green.log`；修复前真实模型清单断言失败 |
| 工具搜索/清单原有权限回归 | 4 项通过，`cua-p3-tool-manifest-green.log` |
| 统一审批与 standing grant 回归 | 25 项通过，`cua-p3-approvals-green.log` |
| 电脑控制原有单元测试 | 9 项通过，`cua-p3-settings-unit.log` |
| 只读、调用前取消、旧版本授权及缓存工具拒绝 | 最终 1 通过，5.34 秒，`cua-p3-settings-final-guards.log` |
| iframe 正文/引用隔离 | 1 通过，16.63 秒，`cua-p3-settings-frame.log` |
| 两个真实隔离浏览器、文字树、中文/emoji、stale ref 与总停止 | 1 通过，68.25 秒，`cua-p3-settings-host.log`；进程和临时目录回收断言保留 |
| 站外重定向、运行取消、Driver 崩溃后拒绝与回收 | 1 通过，141 秒，`cua-p3-settings-navigation-final.log`；断连包含既有默认调用超时等待，不能称为快速探活 |
| P2 私有运行/撤销/取消生命周期 | 最终 1 通过，12.33 秒，`cua-p3-settings-final-p2-lifecycle.log` |
| Tauri Rust 后端 | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline --locked --lib -j 1` 通过，最终增量 19.72 秒，`cua-p3-tauri-final-check.log` |
| TypeScript | `tsc --noEmit` 通过，`cua-p3-settings-typescript-final.log` |
| 独立 Vite 生产打包 | 通过，1 分 44 秒；输出到忽略的 target，`cua-p3-settings-vite.log` |
| 格式与 diff | `cargo fmt --all -- --check` 和本轮 diff 检查通过 |

Rust integration/unit runner 沿用前序精确依赖 fingerprint 的隔离构建，包含本轮源码，排除其他任务的 WIP；拥有的 22 份源码逐字节核对，run_assembler.rs 仅应用本轮权限计算替换，保留主工作区原有其他修改。额外的实际 Tauri cargo check 编译了当前工作区依赖。unit runner 保留既有重复 path 属性警告及 LNK4098；未修改第三方源码或链接器规则。没有执行全 workspace 测试或全量 clippy。

本轮新标签页探针最初错误假定合成 DOM click 一定能打开 target=_blank。实际未收到目标页面请求，原断言超时，日志 `target/cua-p3-navigation-boundaries.log`；这没有完成真实新标签页验收。没有关闭浏览器 popup 保护、改用前台输入或移除站点授权来强开；该假设不作为当前导航测试前提，最终用例明确只验证重定向、取消和断连。真实切 tab/新窗口矩阵仍留待后续，不计为通过。

## 真实 UI 检查与构建限制

使用真实 ComputerSettings React 组件、现有主题与 API 映射，只替换 IPC 为自有合成数据，在独立 loopback 预览检查了缓存状态、浏览器表单、统一审批、授权回显、单独撤销后桌面授权仍存在；没有连接实际用户数据库、授权真实应用或访问外部站点。预览初次误用已占用端口，随后独立端口启动；在项目目录启动后确认样式，临时服务已关闭。

完整 `pnpm build` 已执行，但在既有 `check-hover-info.test.cjs` 的 web_search `role="switch"` 断言失败，尚未完成整个 build 脚本。ConfigSettings.tsx 与该测试没有本轮修改；没有绕过检查宣称完整构建通过。另行 tsc 和 Vite 打包均通过。

插件描述与产品技能说明更新后，已复核原 LICENSE-CUA 并同步 computer-control 内容 hash：`sha256:f50a255a34997c41d3d4f1579b44ccc8dfbcb5aaccdb5b9084160a4ee1cad37e`。notice 同步说明当前实际按需下载的是已审查 DeepAgent P2.1 资源；本轮没有新增 Driver 二进制、许可证或外发数据。全局许可证检查仍因既有 superpowers 目录/manifest/LICENSE 缺失失败，最终日志不再含 computer-control hash 错误，不能宣称全局分发检查通过。

## 后续边界

现在可从设置显式授权临时浏览器主页面，并在新本地主聊天中按现有策略装配 `computer_browser`；未替用户启动或重启运行中的软件。授权不会让工具访问已有登录 Profile、任意 PID/window、脚本、截图或切换 tab。当前只是首版主页面能力接入，不宣布完整 P3 通过。

后续继续真实新标签页/新窗口与更多 iframe/OOPIF 范围、执行中取消/撤销、断连响应时延、冷启动和严格不抢鼠标/焦点矩阵，以及当前配置供应商的文字树工具调用。已有 Profile 与视觉模型另行验收。origin 约束仍是观察/控制边界，不是浏览器网络防火墙。
