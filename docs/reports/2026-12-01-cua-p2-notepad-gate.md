# P2：记事本实机补验与 P3 准入

后续：文本回退寻址根因已复现，独立修复候选通过记事本与无焦点原生 Edit 验收；生产资源尚未替换。见 [精确文本目标候选](2026-12-01-cua-p2-exact-text-target.md)。下文保留本轮原始失败证据。

## 当前结论

用户要求“P2 的测试跑完就跑 P3”。P2 尚未完整通过，本轮不开始 P3：新加真实经典记事本的后台文字/换行验收有通过记录，但最终复测独立读回为空，当前状态为不稳定、未通过；完整 100%/150%/200% 系统缩放矩阵、正式 WGC 构建/分发验收仍待完成。

不把一次通过或 SDK/输入派发成功视为最终任务成功，不移除宿主旧式 DPI 的视觉限制，不新增前台重试、任意本地 Driver 信任入口或扩大应用授权。

## 本轮改动及测试边界

复用已有计算器 C# 夹具，改名为 computer_system_app_fixture.cs，增加 classic Notepad 模式；共用系统应用宿主授权准备、前台采样及退出核对。未改生产代码、前端、Tauri DTO 或运行时依赖。

本机 Windows 的 notepad.exe IFEO 设置为 UseFilter=1，三个 AppExecutionAliasRedirect 的 FilterFullPath 分别指向 Windows/System32、SysWOW64、Windows 根路径。夹具只读该配置，遇到全局 debugger/alias redirect、非路径过滤规则或匹配临时路径时拒绝运行；没有编辑注册表。

夹具把系统自带经典记事本及 zh-CN/en-US MUI 复制到自有临时目录，打开唯一合成文件，运行镜像字节与 System32 原镜像核对一致；版本 10.0.26100.9949。它不是新版 Store 记事本验收，也不恢复、枚举或修改用户已有文档/历史标签。

测试启动为 Hidden，只对本次进程中窗口类为 Notepad 的窗口执行 SW_SHOWNOACTIVATE。新建目标通过持有的进程句柄查询实际镜像路径；独立 UIA 找到编辑器后将选区设为文档末尾，建立已知插入点。该步骤只初始化测试目标，不宣称生产工具可以操作任意选区。

测试要求明确设置 DEEPAGENT_CUA_SYSTEM_APPS_ACCEPTANCE=1，并默认 ignore。用户已同意本轮打开临时记事本、不操作测试窗口。所有真正输入继续走 ComputerControlService、统一授权、实际固定官方 Driver 和 element_token。输入后必须独立读回准确全文、重新观察确认，并验证 Driver/helper 和自有应用退出。

## 实测记录与未确定原因

- 初版启动校验直接访问刚创建进程的 Process.MainModule.FileName，.NET Framework 抛 NullReferenceException。这是夹具失败，未调用产品工具，不作为产品红灯。改用已核对的 QueryFullProcessImageName 查询持有句柄，并在异常路径保留自有进程以便 finally 清理。
- 初版带种子文本的测试依赖未知光标位置，读回顺序不符合期望；它不能单独证明驱动换行缺陷。
- 空文档曾通过：中文/换行全文正确、153 次前台采样、17.95 秒（target/cua-p2-system-notepad-empty-green.log）。
- 改为独立 TextPattern 明确选区后，空文档和种子文档连续通过：136/137 次前台采样，整项 29.70 秒（target/cua-p2-system-notepad.log）。
- 最终同一流程复测失败：空文档输入返回 effect=unverifiable、route=synthetic_events，但等待独立 UIA 读回 10 秒后文本仍为空；未重放输入、未尝试前台模式。实际测试 25.58 秒（target/cua-p2-system-notepad-final.log）。因此前面的通过不是稳定验收通过。

已查固定源码 type_text.rs 与 input/keyboard.rs：element_token 优先尝试 ValuePattern，否则走 PostMessage 路径；后者重新寻找目标 GUI 线程的 focused_descendant，未必使用 token 对应编辑 HWND，回执也明确不保证插入点和内容。经典 Edit 在本机落入 synthetic_events 路径。目标以不激活方式启动，已知选区不等于目标线程焦点已建立，这是接下来需要独立验证的根因假设，尚未证实；不把当前问题直接归因于用户操作，也不声称已经修复。

同一路线已有多个失败，依照仓库修 Bug 纪律停止继续增加等待/特殊参数。后续应围绕“element_token 精确写入目标与内部焦点的关系”做最小可重复探针，核验后台写入的真实输入边界，再决定上游修复候选或结构化拒绝；不能靠激活窗口或放宽结果断言过关。

## 兼容与环境检查

共享夹具后的真实计算器回归通过：7 次 accessibility 点击、2222 次前台采样，独立结果为 42；整项 46.23 秒（target/cua-p2-system-app-shared-calculator.log）。这不覆盖最后只涉及 Notepad 的全局 IFEO 拒绝检查。

默认集成 2 通过、20 显式忽略，0.35 秒（target/cua-p2-notepad-default.log）。cargo fmt --all -- --check 通过（target/cua-p2-notepad-final-fmt.log），本轮 diff 检查通过。收口时 notepad、CalculatorApp、fixture-editor、cua-driver、cua-driver-uia 与自有 rustup 安装进程均无残留，借鉴/cua 工作树未修改。没有生产行为修改，未执行全工作区、全量 clippy、前端构建或静置全量原生回归。

固定 Rust 1.97.1 尝试原地修复，rustup 确认恢复部分安装并下载组件，长时间无完成后停止自有安装进程；使用命令级 RUSTUP_DOWNLOAD_TIMEOUT=60、RUSTUP_CONCURRENT_DOWNLOADS=1 及 180 秒总预算重试，仍超时。环境变量结束后恢复，未改默认工具链或仓库工具链文件。复查 rustc/cargo/rustfmt 版本已可运行，但 rustup component list --toolchain 1.97.1 --installed 仍报 missing manifest，所以不能宣称工具链完整恢复或正式构建已通过。

初版异常遗留的自有 Notepad 已按 PID、实际临时路径和创建时间核对后停止；后续测试由夹具 finally 回收。自动审批拒绝清理旧临时目录 C:/Users/ameth/AppData/Local/Temp/.tmpAYBppc，理由仅为策略拦截；另一次缩小到逐文件删除也被拒绝，未绕过审批。该目录保留系统镜像/MUI 与合成文本，不能声称本轮所有临时文件清零；与 Driver/helper 进程回收分别记录。

联网文档搜索服务本轮返回 503，未把搜索失败作为 API 依据；使用当前固定源码、锁定 Windows 绑定、本机 .NET 类型反射和真实窗口验证。对 TextPatternRangeEndpoint 使用本机实际类型 System.Windows.Automation.Text.TextPatternRangeEndpoint，没有根据记忆构造 SDK 名称。
