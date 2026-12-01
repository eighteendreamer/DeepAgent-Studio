# P2：真实系统应用与 UWP 窗口身份

## 范围与根因

本轮继续真实 Windows 计算器验收。用户明确同意打开测试计算器，并切回其他应用；测试不打开用户文档，已有 CalculatorApp 进程存在时直接拒绝启动测试。系统记事本尚未执行：本机安装的版本会涉及恢复历史标签，尚未确认独立测试实例的安全启动契约，不能用合成编辑器代替后宣称真实记事本已通过。

独立夹具通过 Windows IApplicationActivationManager 启动真实 Microsoft.WindowsCalculator 包，校验返回进程的创建时间、实际路径及 CalculatorApp.exe 身份，并持有进程句柄。它通过原生子窗口归属确认目标后才读取该计算器的 UIA 按钮与结果。关闭仅针对本轮新建实例，不按进程名批量结束应用。

初版夹具按顶层 HWND 的 PID 查找计算器，等待 60 秒失败，属于夹具问题，不作为产品红灯。修正独立归属检查、等待 CalculatorResults/clearButton 就绪后，原生产实现仍返回空窗口列表；对同一已授权 PID/HWND 的精确观察成功。这个对照才是实际产品回归：身份、资源授权和 UIA 观察可用，但发现链路丢失 UWP 窗口。

固定 Cua 0.69.0 的 list_windows 按顶层窗口拥有者 PID 过滤；Windows 计算器内容属于 CalculatorApp，外层 ApplicationFrameWindow 属于系统 ApplicationFrameHost。按应用 PID 查询因而丢失外壳。固定源码还明确要求每次工具调用的 PID 与 HWND 真实所有者一致，不能把外壳 HWND 简单改标为计算器 PID。

试验中不指定 PID 的 Driver 窗口请求被受限 manifest 拒绝；这个拒绝是正确的，最终实现不保留该请求，也不扩大 desktop.display、修改固定 Driver 资源或关闭校验。

## 最终边界

窗口发现统一收敛到现有宿主 native 应用身份边界，作为本地设计：需要解决固定 Driver 无法在应用授权范围内发现 UWP 内容 HWND 的问题，不另建工具注册、审批或执行链。

- 原有插件、权限模式、授权 revision、可执行文件 hash 和进程安全资格检查继续生效。
- 只对已经通过检查的进程返回窗口。普通窗口按真实拥有者匹配；UWP 外壳同时验证系统目录 ApplicationFrameHost.exe、外壳类、CoreWindow 子窗口类和精确子进程归属；归属不明确时不返回。
- UWP 返回应用自身拥有的内容 HWND，保留 Cua 的精确 PID/HWND 校验。标题仅在目标资格确认后读取，几何来自所选内容 HWND；同一 HWND 去重。独立夹具在发现完成后重新验证当前内容 HWND 与外层前台 HWND，避免把启动早期句柄顺序当成固定身份。
- 进程资格再次验证后才投影窗口元数据；不返回 Driver 的前台应用提示。观察树、截图、输入、stale token、运行串行与回收仍走原 Cua/MCP 链路。
- 原生检查运行在既有工具调用的 spawn_blocking 内；物理几何查询临时切换该工作线程的 DPI 上下文并在退出时恢复。不增加设置轮询、开机扫描或模型请求装配探测。

实现依据：当前宿主 process_path/安全资格检查、固定 Cua 的 win32/windows.rs（系统宿主及 CoreWindow 归属）、tools/impl_.rs（精确拥有者检查）、本机锁定 windows-sys 0.59 生成绑定，以及独立计算器实测。未引入依赖或更改前端/Tauri DTO。

## 验收与限制

真实系统应用测试默认 ignore，并要求 DEEPAGENT_CUA_SYSTEM_APPS_ACCEPTANCE=1；普通 CI 不会打开计算器。它从当前独立 UIA 结果取得本地化按钮名称，每次输入前重新观察并取得 element_token，计算 18 + 24。结果同时由独立 UIA 和宿主观察确认，点击回执要求 accessibility 路径；另以 5ms 调度间隔采样前台 HWND，检查计算器未成为前台。采样不是全局焦点事件的完整追踪，不能据此声称检测到每一次瞬时焦点变化。

同名异路径 WPF 应用测试验证窗口发现只包含已授权实例；普通 WPF 输入回归与默认集成测试用于检查兼容性。管理员 UAC 不在本轮重复运行，之前的两次人工授权已经使用；之前静置全量测试也不冒充本次修改后的结果。

真实计算器首次操作验收在第二次点击附近检测到目标成为前台；用户随后明确确认主动点击/切换过计算器。该轮保留为人工干扰记录（target/cua-p2-system-calculator-human-interference.log），不归因为 Driver 缺陷，也未放宽断言。重跑完全相同的测试后通过：7 次点击均为 accessibility 路径，3075 次前台采样没有检测到目标成为前台，独立 UIA 为“显示为 42”，宿主最新观察也包含 42，最后 Driver/helper、临时状态和本次计算器实例均完成清理；完整测试耗时 63.66 秒（target/cua-p2-system-calculator.log）。

点击回执的 effect 仍为 unverifiable；本轮以独立实际结果与重新观察确认任务完成，未把 Invoke 已派发当作每个动作都由回执确认，未重放任何未知结果动作。前台采样只覆盖后台动作阶段，不把人工同意的系统应用启动算作后台启动能力验收。

本轮实际验证：

| 验证 | 结果 | 证据 |
| --- | --- | --- |
| 真实计算器发现、后台计算、结果与清理 | 1 通过，63.66 秒；7 次 UIA 点击、3075 次前台采样 | target/cua-p2-system-calculator.log |
| 同名异路径 WPF 应用的授权过滤 | 1 通过，8.24 秒 | target/cua-p2-system-scope.log |
| 普通 WPF 拒绝后台不支持的输入、元素输入仍可用 | 1 通过，21.20 秒 | target/cua-p2-system-wpf.log |
| 实际 Driver 的运行隔离、撤销与回收 | 1 通过，19.39 秒 | target/cua-p2-system-ownership.log |
| 相关权限、取消、排队、窗口观察及安全单元 | 9 通过，1.25 秒 | target/cua-p2-system-unit.log |
| 默认集成，不开启原生窗口 | 2 通过、19 显式忽略，0.36 秒 | target/cua-p2-system-default.log |
| cargo fmt --all -- --check、本轮 diff 检查 | 通过 | target/cua-p2-system-apps-fmt.log |

集成编译与单元编译使用 --offline -j 1 --config profile.test.debug=0，没有更改全局 Cargo 配置。既有 LNK4098 和 lib-test 重复属性警告仍存在；未扩范围修改其他模块。未运行全工作区、全量 clippy、前端构建或修改后的静置全量原生回归；本轮没有前端/桥接契约变更。原生测试结束后确认 CalculatorApp、fixture-editor、cua-driver 与 cua-driver-uia 无残留；借鉴/cua 工作树保持干净。

日志位于忽略的 target/cua-p2-system-*，只包含本轮测试目标及合成内容。

P2 仍有真实记事本、完整 100%/150%/200% 系统缩放矩阵、正式 WGC 构建和分发接入待完成。当前生产资源仍为严格校验的官方 0.69.0 ZIP，旧式 DPI 视觉保护保留。固定 Rust 1.97.1 的本机安装仍缺失 manifest，本轮未将 stable 开发候选冒充正式发行包。
