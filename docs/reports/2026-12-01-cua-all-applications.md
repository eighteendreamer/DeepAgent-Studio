# Computer Control 全应用授权

日期：2026-12-01。

## 需求与实现边界

用户要求移除桌面应用白名单，允许自动化所有软件，仅尊重软件与系统的实际拒绝。当前设置页改为“桌面自动化 / 所有应用”，默认选择“观察与后台输入”，无需填写桌面应用可执行文件。

这是既有 ComputerControlService 内的本地设计：`ComputerGrant.all_applications` 明确表达全应用范围，沿用 SettingsService、ApprovalGate、权限模式、授权 revision、8 小时期限、运行租约、取消和私有 MCP owner。没有另建授权表、工具注册表或 Driver 协议。插件启用、资源校验和 AutoReview / FullAccess 准入仍生效；AlwaysAsk 仍不能发布或执行 computer 工具。

旧授权缺少新字段时按 `false` 反序列化，保持单应用范围；现有用户数据库不会被自动修改。用户需要在设置中申请一次“所有应用”，通过原有授权界面替换旧范围。

## 执行与回收

- 全应用授权不按浏览器、终端或宿主名称排除软件。窗口清单在后台读取原生元数据，不启动 Driver，也不读取 UIA 内容或截图。
- 选择具体 PID / HWND 后，读取真实可执行文件路径及 SHA-256，复用现有 bounded manifest，仅包含当前应用，保持 `desktop.display: false`。
- 同一个可执行身份复用实例；切换应用或文件身份改变时，先关闭旧 MCP 连接、Driver 及临时目录，再准备新实例。不会为每个软件保留常驻 Driver。
- 全应用窗口发现复用既有可信 ApplicationFrameHost / CoreWindow 映射，避免将 UWP 内容窗口误绑定到系统外壳。
- 每次输入仍要求精确窗口和新观察引用；坐标输入仍要求同窗口的新 capture_id。不增加前台输入、自动提权或自动启动目标应用。软件/系统拒绝和后台能力不足返回实际错误。
- 撤销、过期、停用、停止和运行结束仍通过既有取消、owner 关闭及临时目录回收链路。

## 浏览器语义

`computer_browser` 仍是可选的临时隔离 Profile 路径，保留精确 origin、标签页引用和自有进程生命周期。全应用桌面授权独立允许观察/操作浏览器原生窗口；其范围不受隔离浏览器授权中的网站清单约束。不能宣称该网站清单为全应用授权提供全局站点隔离。

## 验证记录

先补全应用授权及无路径 UI 测试，确认缺少后端方法/字段以及旧 UI 路径要求导致失败，再实现正式逻辑。

- 默认 `computer_control` 集成测试：最终源码重跑 6 通过，33 个需显式环境的真实 GUI 用例保持 ignored，1.18 秒；新增覆盖统一审批、AlwaysAsk 拒绝、授权持久化/刷新/撤销和旧数据兼容。
- 真实双应用验收：同一全应用授权，两个不同路径的自有编辑器，按第一→第二→第一切换，三次精确窗口中文/emoji 输入；同标题相邻窗口未被写入；切换后旧进程退出、仅一个实例目录，撤销后进程/目录/注册表全部回收。首轮完整通过耗时 25.38 秒。最终复核版本另将第二个夹具的产品身份改为含 Browser / terminal，确认不再继承旧名称排除规则，23.47 秒通过。
- 原单应用私有实例生命周期实测：1 通过，21.64 秒。
- `cargo test -p deepagent-app-core --features keychain,web --lib --offline -j 1 computer_control::execution::tests`：7 通过，覆盖取消、排队、超时、结束回收、精确窗口输入前置条件及参数边界，运行耗时 1.10 秒。
- 前端 ComputerSettings 行为及插件 checkout hash：13 通过；许可证检查通过，10 个插件、3 个第三方插件。
- 使用真实 ComputerSettings、样式和翻译的独立合成页面截图验证：展示“所有应用”、无桌面路径输入；撤销后原授权行消失。只使用合成状态，未操作用户实际授权。
- 最终 TypeScript、`cargo fmt --all -- --check` 和 Tauri `cargo check --offline --locked --lib -j 1` 通过；独立 Vite 生产打包通过，耗时 86 秒，仍有既有大 chunk 和浏览器模块外置警告。
- 完整 `pnpm build` 已执行，被既有 `check-hover-info.test.cjs:49` 的搜索设置开关断言拦住，本轮未修改该功能。

工作区 `cargo test --workspace --offline -j 1` 因大量集成目标链接耗时而主动中止，随后执行 `cargo test --workspace --lib --offline -j 1`，完成编译后在参考依赖 `async-openai-macros` 的测试进程启动时被 `0xc0000135 / STATUS_DLL_NOT_FOUND` 阻塞。该命令未取得全仓通过结果；本轮没有修改该依赖或处理其 DLL 环境。相关电脑控制测试按上文独立执行并通过。

此前 P2 全部缩放、UAC 和真实系统应用矩阵本轮不重复执行，不能将双自有应用实测表述为已验证所有第三方软件兼容；未运行完整 clippy。编译仍有仓库原有的重复 `#[path]` 属性及 CRT 链接等警告。

## 主要改动

AppCore 的授权、运行实例及原生窗口发现；Tauri command 与前端类型/API；ComputerSettings 与中英文文案；内置插件说明及源内容 hash；新增全应用授权/原生双应用回归，以及本方案与集成计划。
