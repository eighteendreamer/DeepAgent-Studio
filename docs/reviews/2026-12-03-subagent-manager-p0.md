# 子代理管理 P0

日期：2026-12-03。范围为 Tauri 桌面端的插件入口、设置页面、CLI 目录、数据库和后台发现；不包含外部代理执行、登录、安装及卸载。

## 实现

- 新增内置插件 `subagent-manager@builtin`，默认关闭，沿用现有插件开关与安装账本。
- 插件开启时设置侧栏显示“子代理”，插件详情可直接进入设置。关闭后隐藏入口并移除已访问页面，保留数据库记录。
- 内置 Claude Code、Codex、Gemini CLI、Grok Build、Qwen Code、Kimi Code、MiMo Code 七项能力描述，不新增角色预设。目录声明唯一来源是 `crates/deepagent-app-core/src/agent_cli/catalog.json`。
- CLI 开关默认关闭；发现、版本探测、刷新都不隐式启用。
- V32 在现有数据库增加安装实例、偏好和探测时间表，通过既有 timestamp helper 安装审计时间戳和触发器。快照事务与用户偏好独立，失败回滚保留旧结果。
- 页面读取只查询数据库，不触发环境探测。前端共用一个有请求去重与过期结果保护的快照，切换设置页面复用数据。
- 启动时后台读取插件状态；仅插件开启时探测。启用插件及手动刷新也触发探测；不设置定时轮询。
- 搜索有界的 PATH 和常见用户安装目录，按真实路径去重，每项最多四个候选。仅运行 `--version`；不读取 CLI 凭据、不调用模型、不进行登录或协议握手。
- 复用 RuntimeService 的用户环境优先／内置 SDK 兜底规则，以及 SystemExecutor 的隐藏进程、取消、超时和进程树清理。单候选三秒，四路并发，总预算三十秒。
- 插件关闭取消当前探测；代际校验拒绝晚到提交。晚到的启动配置不能覆盖用户刚完成的开关操作。

## 验证记录

按 TDD 先运行缺少实现时的失败测试，再实现持久化、服务和前端快照。

- 新增持久化用例三项：重开数据库保留结果、刷新保留显式开关、失败事务回滚。
- 服务验收六项（含显式运行的本机只读探测）：禁止关闭状态下刷新和启用、发现不启用、取消后的过期结果、启动配置竞态、插件默认关闭、本机扫描。
- 新增版本解析和路径引用单测两项；前端快照与路由回归六项。
- 持久化完整测试 279 项通过。最初的完整回归发现新表未加入审计时间戳契约，已通过同一 timestamp helper 修正后重跑通过。
- 最终完整前端构建通过：构建门禁 947 项、TypeScript 和 Vite，包含新增的路由与快照回归。
- Tauri `cargo check --offline` 和仓库 `cargo fmt --all -- --check` 通过。
- 本机只读探测发现 Claude Code 一个安装、Codex 两个安装，三次版本探测通过；所有 CLI 开关仍关闭。其余五项在本次有界搜索中未发现。

桌面原生程序构建通过。现有主 WebView／用户数据库的自动化验收通过：

- 初始插件关闭、七个 CLI 全部关闭；开启后侧栏出现入口，关闭后入口移除，后端拒绝刷新。
- 搜索 Codex、已启用筛选、CLI 开关和手动刷新均通过；刷新完成即更新探测时间。
- 连续三轮“常规 → 子代理”切换，`agent_cli_status` 和 `agent_cli_refresh` 调用均为零。
- 重启后立即可读到此前发现的三个安装实例和 Codex 开关；测试结束恢复 CLI 和插件关闭，并恢复原来的侧栏收起状态。
- 页面没有新增 JavaScript 异常。截图及结构化结果在 `apps/desktop/target/agent-cli/`，测试脚本为 `scripts/check-agent-cli.browser.cjs`（环境变量指向本机 Playwright）。
- 正式数据库已由正常桌面启动迁移到 V32；三个新表各具有两个审计时间戳字段。只读核查确认保留三个发现实例，Codex 开关已恢复关闭。
- 临时调试端口已关闭，Tauri 以普通方式重启。运行日志、数据库和截图放在 D 盘 target 目录，不提交。

## 整体门禁限制

`cargo test --workspace --lib --offline -j 1` 已执行，但整体未通过：AppCore 库为 **1731 通过、40 失败、47 忽略**，随后 Cargo 停止。失败涉及用量统计、钩子、MCP、验证命令等现有测试；本轮新增的两项 CLI 底层单测在同轮通过。完整 workspace 集成门禁未跑完，不能宣称全仓库全绿。

已做定向区分：

- 默认 `node --version` 仍指向未安装的 v24.18.1。测试进程使用已有的有效 Node 后，`mcp_service::tests::test_server_deadlines_stdio_initialize` 通过，说明至少此项失败与测试环境有关。本轮 CLI 发现走 RuntimeService 的有效环境解析，实机发现正常。
- `missing_cost_service_keeps_auditable_usage_without_fabricating_a_ledger_row` 单独复测仍在 `side_call_usage_tests.rs:239` 的事件为空断言失败。该用量模块未在本轮修改；未把全部失败归因于环境，也未扩展修改计费链路。
- 参考依赖 `async-openai-macros` 的零用例测试可执行文件最初缺少可解析的 Rust std DLL。仅在 D 盘测试输出旁补齐本机工具链对应 DLL 后恢复运行，没有修改系统配置或产品依赖。

日志：`target/agent-cli-workspace-libs.log`、`target/agent-cli-recheck-usage.log`、`target/agent-cli-recheck-mcp.log`，均不提交。

## 后续边界

“已发现”只代表路径和版本探测通过，不代表账户已登录、协议兼容或允许执行任务。P1 再加入能力筛选与使用条件预检；后续接入现有 task、审批、事件、取消和资源回收链路，不建立第二套任务中心。
