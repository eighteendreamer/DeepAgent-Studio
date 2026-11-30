# MCP 设置状态持久化与启动响应（2026-11-30）

## 本轮约定

设置页面展示最近一次检查结果，不建立定时在线状态轮询。软件启动时，复用已有 host/plugin preparation 在后台建立连接并记录结果；利用启动动画期间的时间，但不延长动画等待 MCP。手动刷新主动检查，单个服务器完成即可更新对应行。修改配置、启停服务器仍沿用现有生命周期。

此前性能治理依据为 `2026-11-19-runtime-probe-cache.md` 与 `2026-11-19-context-preparation-profile.md`。本轮没有修改 `mcp_runtime.rs` 的请求装配：AI 继续读取已发布的 ready snapshot，不等待 MCP 检查、安装或握手。

## 实现与边界

- `mcp_status.rs` 复用 DocumentStore，将配置摘要、最终状态、工具数量、检查时间存入 `mcp_status/latest_v1`；这是本地展示数据设计，不新增运行存储或工具注册表。原始配置、凭据、错误正文及工具描述不进入该记录。重启时历史结果标记为待复查，不能冒充当前在线事实。
- `mcp_preparation.rs` 在现有连接 slot 完成后保存结果。配置更改时校验声明摘要，已替换的 slot 不发布结果。`mcp_service.rs` 修复 initialize future 延长借用导致的 E0505，删除无用导入。
- 设置列表使用插件 configured projection，插件尚未 ready 时也能展示声明。页面读取、启动检查完成通知和显式刷新均复用现有服务；没有新增定时器。批量刷新期间，完成事件仍能更新已经检查完的行。加载失败保留已有数据并显示局部重试。
- 手动检查复用现有连接及 slot，以最多 5 秒的 ping 检查已建立连接，不重新发现工具。明确的 ping method-not-found 响应作为存活证据；其他错误与超时均报失败。尚未建立的连接继续受既有启动预算限制，首次 npx 安装不承诺 5 秒完成。
- 状态完成事件为 `deepagent:mcp-status-checked`。运行层原有心跳/恢复机制保留，但不会持续重写设置状态；设置显示的是最近一次检查结果。
- 环境解析、配置 I/O、缓存扫描和原生进程创建移到 blocking pool；桌面启动的全局进程环境初始化也移出窗口 setup 线程，保留进程级环境回退。用户/系统 PATH 没有被修改。
- 复用现有运行时版本持久化记录，保留 schema v2 的有效成功记录；新增失败记录 60 秒缓存。候选文件身份变化立即失效。探针 3 秒超时，缓存锁收窄到单个可执行文件，避免坏 wrapper 阻塞其他已缓存 SDK。

## 验证

通过：

- `cargo check --offline -j1 -p deepagent-app-core --lib`。
- `cargo check --offline -j1 --manifest-path apps/desktop/src-tauri/Cargo.toml`。
- `cargo clippy --offline -j1 -p deepagent-mcp --all-targets --all-features -- -D warnings`。
- MCP 全 feature 测试：193 项通过，2 项忽略。
- AppCore 集成测试：`mcp_npx_startup`、`mcp_environment`、`mcp_stdio_dispatch`、`runtime_environment`。
- 新增 `mcp_settings_status`：真实子进程门控握手、持久化与重启复查、手动 ping 复用连接、不轮询/重复落库、错误响应判别、敏感字段不落记录。握手未完成时 ready snapshot 读取断言小于 100 ms。
- 新增 `runtime_probe_responsiveness`：失败探测跨服务实例复用、到期重试、3 秒挂起探针不阻塞另一 SDK 的缓存读取（断言小于 200 ms）。
- 前端 MCP 测试 8/8；TypeScript `tsc --noEmit`；单独 `vite build`。
- 本地浏览器手动进入设置/MCP，确认列表展示、工具数量与刷新按钮可用。此验证使用普通浏览器 mock，不代表原生 Tauri 重启或真实数据库的 UI 验收。
- `cargo fmt --all -- --check`、`git diff --check`。

已有阻塞，未宣称全量验证通过：

- 完整 `pnpm build` 在 bundled plugin inventory 校验失败：预期 10、实际 9；单独前端编译打包通过。
- AppCore lib 测试编译被 `subagent_resume_tests.rs:449` 的 `TrackedSubagent` 缺少 `view` 阻塞，因此 workspace 全量测试未完成。
- AppCore 严格 Clippy 被已有 `subagent_view.rs:302` 单字符 `push_str` 阻塞。
- 尚未实测真实桌面重启后的窗口拖动流畅度与端到端 AI 回复耗时。版本探针超时只终止根进程，尚未新增 wrapper 子进程树收容。

构建验证使用临时 target 与命令行 test debug 参数；没有修改仓库 profile 或系统虚拟内存。默认 pnpm shim 仍报告未安装的 Node，前端验证使用可用的绝对 Node 路径与 bundled pnpm。
