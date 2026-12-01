# P2 继续：视觉资格限制与跨聊天排队

后续状态：用户补装 Spectre 库后，固定源码构建已成功，WGC 开发候选通过严格截图/后台点击测试；生产资源尚未替换。本文的构建失败为历史记录，当前证据见 [WGC 候选验证](2026-12-01-cua-p2-wgc-candidate.md)。

## 本轮结果边界

本轮继续 [P2 TDD 原生验收](2026-12-01-cua-p2-tdd.md)。旧式 DPI 目标的 Driver 截图缺陷尚未修复；当前产品先增加明确的能力限制，避免把已知可能失真的图像/坐标当作可用结果。该限制不能记作 Driver 截图修复，更不能把受限验收通过解释为原 P2 全量通过。

固定的官方 0.69.0 产物、资源下载地址、哈希校验和插件授权保持原契约。没有加入候选二进制的生产信任入口，也没有改用户显示设置、安装系统组件或操作用户文档。

## TDD：宿主拒绝未经验证的视觉路径

先写 `legacy_screenshot_does_not_start_driver_or_create_image_attachments`：要求旧式 DPI 窗口的首次截图在进入 Driver 前拒绝。旧实现实际返回成功，因此测试失败（`target/cua-p2-visual-guard-red.log`），证明旧链路会发布这个未经验证的视觉结果。

随后只在已有原生身份检查边界增加窗口级资格检查：

- 使用 `GetWindowThreadProcessId` 确认目标 HWND 归属当前授权 PID。
- 用 `GetWindowDpiAwarenessContext` / `GetAwarenessFromDpiAwarenessContext` 读取真实窗口模式。当前固定 Driver 的截图、坐标点击只接受 Per-Monitor DPI-aware 窗口；旧式、system-aware 或无法确定的模式拒绝。这个策略是本地保守能力限制，并非声称所有其他 DPI 模式均已逐项测出缺陷。
- 拒绝发生在原有 blocking pool 身份校验中、私有 Driver 准备之前，不产生截图附件，也不启动新实例。没有把探测放进设置页或模型请求装配路径。
- 返回稳定诊断码 `computer_visual_target_unsupported`，并在工具描述/错误中指向文字树和新鲜 `element_token` 操作。截图与像素点击不会自动切前台或改用另一控制入口。
- 文字观察、元素点击/输入不受这个视觉限制影响。已有“每次输入前观察”及失败后的旧租约失效规则保持原样。

首次截图拒绝和文字观察后拒绝两项真实 Driver/原生窗口测试随后通过（`target/cua-p2-visual-guard-green.log`）。后者特意先成功取得文字树，再确认这不能授予像素操作能力。

微软的窗口 API 说明支持这个检查边界：[窗口 DPI 上下文](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowdpiawarenesscontext)在 HWND 无效时返回 NULL；[读取 awareness](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getawarenessfromdpiawarenesscontext)在上下文无效时返回 INVALID。因此未知模式不默认放行。这里新增的是已锁定 windows-sys 的 feature，不是新依赖版本。

## 保留 Driver 原始失败，不用限制掩盖它

新增独立 opt-in 候选验收 `candidate_capture_pixels_match_native_geometry`。它通过生产 StdioTransport/McpClient 直连显式选定且哈希核对过的 Driver，使用仅限本次合成应用、两个工具的 bounded manifest；它不经过宿主视觉限制，也不会扩大生产信任。

测试继续对照真实 PNG 标记与原生几何，再在一致时执行后台像素点击。每个候选同时验证 legacy 和 aware 模式、现有连接显示器、前台窗口与鼠标不变。这样后续 Driver 更新必须真正修复原来的问题，不能仅靠宿主拒绝让候选测试变绿。

普通宿主验收显式 `--skip candidate_capture`；候选测试另行运行，并必须配置独立的候选二进制和 SHA-256。它不是普通验收的通过项，不设置候选环境变量时也不会被伪装成成功。

实际使用固定官方 exe（SHA-256 `71c6a8f85f42b5c46c657e2eb277516d44e540b0eeddf197ac4ed6a60dc9b70f`）运行，握手、工具发现和截图均完成；在 legacy 首屏得到图像标记 `(363.0, 252.5)`，原生几何映射位置 `(542.32, 368.92)`，因超出 12 像素容差而失败。没有派发该像素点击，关闭连接并删除私有状态后才报告失败。日志：`target/cua-p2-driver-capture-red.log`。这是实际截图一致性的红灯，不是配置/构建失败。

## Driver 构建验证的实际阻塞

本轮从已固定的官方 tag revision `4faf963cb8744a104d920ad1a822a13d02a219d3`，导出源码至忽略的 `target/cua-p2-candidate/`，包含其实际需要的 `libs/cua-driver`、`libs/cua/crates` 及 workspace manifest；原 `借鉴/cua` 未修改。

按上游 README 用本机 stable、固定 lockfile 构建 baseline。离线首次提示缺失 crate，正常联网下载后继续；最终在 `msvc_spectre_libs 0.1.3` 的 build script 处失败：

```text
No spectre-mitigated libs were found. Please modify the VS Installation to add these.
```

依赖链来自上游 regorus；它明确启用了缺失缓解库即报错的构建检查。没有禁用 feature、替换 build script 或假冒目录绕过，也没有生成或注册替代 Driver。完整日志在 `target/cua-p2-candidate-baseline-build.log`。

当前候选方向是复用 Driver 已有的、按真实窗口几何校验的 WGC 路径，替换不可靠的旧式窗口 GDI 捕获。源码中的 `normalize_wgc_frame` 会拒绝未知尺寸/resize race；[PrintWindow 官方文档](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-printwindow)则说明目标应用负责向提供的 DC 绘制。**这仍是待试验的修复方向，因 baseline 无法构建，尚未编写并宣称验证了上游补丁。**

后续先补齐该工具链组件或使用具备它的受控 Windows 构建环境，再以独立候选测试验证；候选通过后才进入资源版本/分发和 P0 回归。不能把本地源码编译失败转化为降低生产产物校验。

## 跨聊天排队的真实输入测试

新增两聊天独立实例共用一个目标窗口的验收：两者各自取得自己的新鲜元素 token。第一聊天派发的写入进入夹具真实 WM_SETTEXT 处理器并阻塞，测试亲眼看到 entered 标记后才启动第二聊天输入。

要求第二调用在硬件锁处等待；取消第二调用不必等第一聊天的原生处理器返回，且返回 `before dispatch`。随后取消第一聊天并回收 Driver，夹具稍后恢复，原生写入计数和文本只能出现 `FIRST_ONLY` 一次，不能出现第二聊天的内容。这不改变“已进入目标原生处理器的输入可能稍后完成”的未知结果语义。

该测试复用现有硬件锁、取消、MCP 和资源回收，生产调度逻辑未新增状态机。

## 验证命令与剩余工作

```powershell
$env:DEEPAGENT_CUA_TEST_ARCHIVE = (Resolve-Path target/cua-p0-official-0.69.0/verified-driver.zip).Path
cargo test -p deepagent-app-core --test computer_control --offline -j 1 -- --include-ignored --skip candidate_capture --skip human_mouse_activity --skip manual_admin_target --nocapture --test-threads=1

# 原始 Driver/未来候选的独立验收；当前官方产物应保留 DPI 红灯。
$env:DEEPAGENT_CUA_CANDIDATE_BINARY = (Resolve-Path target/cua-p0-official-0.69.0/verified/cua-driver.exe).Path
$env:DEEPAGENT_CUA_CANDIDATE_SHA256 = '71c6a8f85f42b5c46c657e2eb277516d44e540b0eeddf197ac4ed6a60dc9b70f'
cargo test -p deepagent-app-core --test computer_control --offline -j 1 candidate_capture -- --ignored --nocapture
```

本轮实际结果：

| 验证 | 结果 |
| --- | --- |
| `cargo test -p deepagent-app-core --lib --offline -j 1 --config 'profile.test.package.deepagent-app-core.debug=0' computer_control:: -- --nocapture` | 7 通过；仅降低本次测试调试信息，未修改构建配置 |
| 上述受限宿主完整验收 | 15 通过、0 失败、1 候选测试过滤；206.05 秒 |
| `cargo test -p deepagent-app-core --test computer_control --offline -j 1` | 2 通过、14 原生/候选测试忽略；普通 CI 不打开目标窗口 |
| 独立官方 Driver 截图验收 | 1 失败，复现上述 legacy DPI 坐标失配；P2 阻塞保留 |
| `cargo fmt --all -- --check`、本轮文件 `git diff --check` | 通过 |
| 官方固定源码 baseline 构建 | 失败；缺少 Visual C++ Spectre 缓解库 |

本机双屏的 Per-Monitor V2 严格图像判据及后台像素点击均通过；另查看保存的合成窗口 PNG，确认窗口内容完整、洋红标记可见。证据位于忽略目录 `target/cua-p2-current-evidence/aware-monitor-{0,1}.png`；完整宿主验收日志在 `target/cua-p2-qualified-acceptance.log`。这些结果仅证明已测窗口和当前显示配置。

收口时原生进程检查确认 `fixture-editor`、`cua-driver`、`cua-driver-uia` 均无残留；`借鉴/cua` 工作树无修改。

真实系统记事本/计算器、管理员窗口拒绝、完整 100%/150%/200% DPI 矩阵及不支持后台输入目标仍未验收。本轮没有 Tauri/前端契约变更，未重新运行前端构建、全 crate/全 workspace 测试或全量 clippy；已有 lib test 未使用代码等警告及链接器 LNK4098 警告未在本轮治理。**宿主限制通过不等于 Driver 缺陷修复，P2 仍未全量完成。**
