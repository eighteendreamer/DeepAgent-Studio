# P3：隔离浏览器可行性探针

日期：2026-12-01。P2 已完成生产受管资源接入与真实双屏缩放矩阵；本轮开始 P3，先完成实际 Driver 的接口与范围验证。没有接入正式浏览器工具、BrowserGrant、设置页、既有登录 Profile 或模型调用。

## 实际环境与证据来源

- 使用已发布的 `0.69.0+deepagent.p2.1` Driver，测试硬编码校验 exe SHA-256 `8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896`，不是任意 PATH 程序。
- 本机系统 Edge `158.0.4370.45`；本轮不声称其他浏览器或版本通过。
- 按发行固定源码 revision `4faf963cb8744a104d920ad1a822a13d02a219d3` 核对 `browser/tools.rs`、`browser/prepare.rs`、`browser/engine.rs`、`session_manifest.rs`、Windows 平台实现以及上游真实浏览器用例；另执行发行 exe 的 `describe browser_prepare`。
- 复用本项目 `McpClient` / `StdioTransport` 与现有 integration test 入口，不新增生产 transport、工具注册或运行链。
- 本地测试设计：两个临时 loopback HTTP 服务与独立事件 oracle，只导航合成页面。隔离 Profile、Driver state、manifest 和 policy 均在自有临时目录；使用源码确认的 `CUA_DRIVER_BROWSER_PROFILE_ROOT`，不使用用户 Profile。

## 探针覆盖

新增 `tests/computer_control_desktop/browser_probe.rs` 及其 `fixture.rs`，默认忽略，须显式设置 `DEEPAGENT_CUA_BROWSER_ACCEPTANCE=1` 与 `DEEPAGENT_CUA_CANDIDATE_BINARY` 才启动真实浏览器。

1. bounded manifest 只发现七个明确的 typed browser / session 工具；通用 `click` 无法调用，`desktop.display` 为 false。
2. 无 PID 的 `browser_prepare` 创建 `isolated_new`，返回自有 PID 和临时生命周期；按该 PID 的可见 HWND 做 exact 绑定，初始只存在一个 tab。
3. 没有 existing-profile grant 时，以自有测试窗口申请 `existing_profile` 也被拒绝；没有探测用户现有浏览器。
4. 授权包含精确 loopback origin 与启动所需 `about:blank`。不同端口、`localhost` 与 `127.0.0.1` 的差异、http/https 差异均拒绝。未授权端口的首次显式导航没有产生 fixture 页面请求。
5. `semantic_v2` 返回文字树和 ref；新快照后旧 ref 返回 `browser_ref_stale`，独立 oracle 确认没有点击副作用；新 ref 的 DOM click 后计数为 1，中文及 emoji 输入独立读回一致。
6. 错误 target、错误 tab、跨 session 的观察被拒绝。
7. 允许站点的 HTTP redirect 可使浏览器请求未授权 origin，但后续观察被拒绝。这里的 origin 授权是控制和内容读取边界，不能当作网络防火墙。没有向模型提交页面内容。
8. `end_session` 后、MCP transport 关闭前，自有浏览器进程已退出，临时 Profile 已消失。使用 launch 后立即持有的 Windows process handle 验证退出，避免 PID 重用或仅隐藏窗口导致假通过。失败路径仍调用 session end 和 transport close。

本轮没有做严格鼠标/焦点不变验收，也没有声明所有 P3 输入都支持后台。本轮 click 显式选择 `dom_event`；后续需要单独验证 trusted 输入、后台窗口及并行人工操作。

## 红灯与接入判断

初次启动因测试 policy 使用 `.json` 扩展名失败；Driver 只接受规定的 policy 扩展名，改为既有示例使用的 `.yaml` 后启动成功。这是测试配置错误，不是产品缺陷。

仅 browser origins/profiles 的 manifest 实际失败于首次 native bind：`bounded_resource_outside_manifest`，原因是此时尚未生成 typed browser target，Driver 仍按 desktop window 校验。补充绑定日志后确认了具体原因，没有靠加长等待解决。

当前探针为固定系统 Edge 可执行路径声明 `resources.apps` / `windows: all`，同时不允许通用桌面动作。**这个可执行路径授权自身仍覆盖同一 Edge 的其他实例，不能单独作为正式宿主隔离证明。** 探针只向本轮 `prepared_pid` 的窗口发起 bind；正式宿主必须封装这个 bootstrap，不向模型开放任意 PID/HWND 的 browser bind，并测试伪造目标、跨 run 和用户已有实例无法绑定。若不能在既有所有权边界完成这一点，则不得开放生产工具。

另一个实际回执差异：stale ref 返回的 MCP `isError` 是 false，但 `structuredContent.effect` 是 `refused`，带 `error.code=browser_ref_stale`。可行性探针按真实协议识别拒绝，同时保留独立副作用断言；正式适配器必须显式映射这类结果，不能仅根据 `isError` 判断成功，也不能采用上游建议的通用桌面回退绕过站点限制。

## 实际执行与结果

由于工作区有其他任务的 AppCore/MCP/SSH 等 WIP，沿用 P2 的隔离已提交 AppCore 库及其精确依赖 fingerprint，重新编译当前工作区的 integration test 源码。未重新编译或验证那些无关修改，不能把本次结果解释为整个工作区构建通过。测试 runner 仍有已知 LNK4098 链接警告；本轮没有修改链接器规则。

- `E:/miniconda3/python.exe target/cua-p2-compile-production-proposal.py --test-only`：通过。
- `computer-control-proposal-tests.exe isolated_browser_scope_and_cleanup --ignored --nocapture`：最终 1 通过，6.63 秒，日志 `target/cua-p3-isolated-probe-green.log`（后续源码收口复测见同前缀 final 日志）。
- 默认 integration target：2 通过、24 显式忽略；P3 不会在默认测试中自动打开浏览器。
- `cargo fmt --all -- --check`：通过。
- 本轮未运行全 workspace 测试、全量 clippy、完整前端构建；没有修改生产代码、Tauri DTO 或前端。

初次 policy、绑定与回执格式失败记录分别保留在 `target/cua-p3-isolated-probe-{first,binding,scoped}.log`。没有将测试配置和回执断言的修正描述为生产修复。

## 下一步

先为现有 ComputerControlService 增加浏览器所有权与精确 origin 的宿主失败测试，再接入隔离浏览器最小 typed 工具；沿用插件、AutoReview/FullAccess 门槛、统一审批、取消与审计。AlwaysAsk 不执行，设置装配不触发实时探测或安装。授权/站点/版本变化必须停止旧 run，不能复用过期 target。

完整 P3 仍需 iframe / 新 tab 范围、导航后 stale ref、断连重连、取消/撤销、异常退出清理、真实后台与人工并行、当前模型文字树工具调用等测试；视觉模型能力另行检验。已有用户 Profile 排在隔离 Profile 正式闭环之后，不能从本探针通过推定其已获授权或安全可用。
