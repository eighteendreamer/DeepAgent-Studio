# 发送偏好、持久化队列与引导续接

## 范围与依据

Tauri 常规设置中的长文本保护与跟进行为原先只保存在组件 `useState`，输入框和后端没有读取。此次将两项设置落到现有 `settings/app` 文档，并接入主会话的发送行为；保留已有运行账本、权限、取消、输入租约、事件顺序与历史回放。

参考了 `借鉴/codex/codex-rs/tui/src/chatwidget/input_queue.rs` 和 `input_flow.rs` 对待发送、已提交引导、未确认交付及恢复暂停的区分。持久化待发送记录和长文本阈值是本地设计：本项目已有 SQLite 文档 CAS 与后台运行协调器，需要支持页面关闭后派发及软件重启恢复，不能仅复制参考项目的前端内存队列。

## 设置与键盘

- `SettingsService::update_settings` 原子更新 `composer`，两个偏好使用字段 patch，revision 随实际改动递增。旧数据库缺少该字段时使用关闭保护、默认排队，不需要迁移表。
- 全窗口共享订阅 `composer://settings`。每个前端进程合并首次加载，只有提交成功才发布确认值；加载时不展示假默认开关，旧 revision 不能覆盖新状态。设置变化不重新扫描工具、启动 MCP 或发送模型请求。
- 阈值为 1,000 个 Unicode 字符，emoji 不按两个 UTF-16 单元误计。普通 Enter 发送、Shift+Enter 换行；触发保护后 Enter 换行、Ctrl/Command+Enter 发送。运行中普通文本的 Ctrl/Command+Enter 临时反选排队/引导，受保护长文本用 Ctrl/Command+Shift+Enter 反选。输入法组合期间不发送，鼠标发送不受保护快捷键限制。

## 交付与恢复

- 主会话运行中保留发送入口，停止按钮独立。提交先写数据库，成功后清空草稿；写入失败保留文本、附件和选择。相同提交复用请求 ID，连续点击串行，确认丢失后重试不重复创建运行。
- 待发送记录位于已有 `documents` 表的 `chat_follow_ups` 命名空间，按会话隔离、CAS 更新、有序且有容量限制（32 条、队列文档 1 MiB）。附件存持久化引用，不把图片 base64 或重复预览正文写入队列。固定用户提交时的模型身份和远程连接，执行时重新检查当前权限与环境。
- 队列只保存未交付输入，运行与事件仍归 `RunCoordinator`、`RunStore`、`run_events`、`InputLeaseRegistry`。领取先持久化 `dispatching`，使用确定的 run ID；执行仍进入 `RunAssembler`。成功推进后续消息，失败或手动停止暂停队列。
- 引导复用 Harness 的准备快照和单次替换事务：先成功准备新任务，再请求取消旧任务；其含义是取消并续接，不是无缝注入正在生成的模型响应。配置或准备失败不会取消原任务。新目标/计划模式及内置控制命令不能直接引导，会明确保留失败原因，可确认重试为排队任务。
- UI 展示待发送状态，支持编辑、移除、暂停/继续、立即引导。失败或不确定记录有显式重试确认，新尝试使用新 ID，提醒先检查上次已执行的操作。
- 页面刷新继续观察已有运行，软件进程重启则保留待发送输入并暂停；已领取但结果未知的消息标为待确认，绝不自动重发。核对现有内核 `TerminalKind::Succeeded`，已经提交成功终态但来不及确认队列的消息在恢复时移除。
- 数据读取、准备和恢复放在阻塞池。调度由提交/控制/运行终态触发，不增加闲置轮询。全局设置只影响支持跟进提交的主会话；复用 Composer 的其他界面继续使用各自运行控制。

## 验证记录

- 长文本策略先补失败测试，再实现；后端待发送测试实际发现读取预算超出现有有界查询接口的 1 MiB 上限，修复后通过。
- 核心单元：设置数据库重开恢复 1 项；队列持久化、幂等、恢复暂停与引导准备失败保留前驱 3 项；现有协调器准备/替换原子性回归 3 项通过。
- 最终公共 API 恢复测试 `cargo test --lib composer_settings::persistence_tests --features custom-protocol --offline -j1` 通过（1 项）：成功终态已提交但队列未确认时，数据库重开后移除已完成项；设置保留，未派发项暂停且不能被自动领取。
- 前端生产函数回归覆盖长文本、emoji、IME、快捷键冲突、双击合并、失败草稿保留、相同 ID 重试（包括原任务已结束）、初始化合并、旧响应防覆盖和重新加载恢复。远程 model-only Composer 保留不扫描本地工具的原断言。
- `pnpm build` 的 38 批门禁及 TypeScript/Vite 通过；最后两处提交竞态修复后再次执行相关 5 项测试、TypeScript 和 Vite 构建通过。保留既有大包体、Browserslist 和文件预览依赖 externalization 提示。
- `cargo fmt --all -- --check` 通过。Tauri `cargo rustc --bin deepagent-desktop --features custom-protocol --offline -j1 -- -o D:/code/DeepAgent-Studio/apps/desktop/src-tauri/target/debug/composer-acceptance.exe` 构建通过。
- 真实 Tauri/WebView 验收通过：排队两条并编辑、暂停后刷新保留、继续后按顺序各执行一次；真实输入框长文本 Enter 换行与 Ctrl+Enter 发送；引导取消前驱并完成续接；真正结束并重启验收进程后，两项设置在常规页控件恢复，待发送保留暂停、交付结果未知项标为待确认，且没有自动重发。页面 JavaScript 错误为零。
- 验收记录位于 `target/composer-native/evidence.json`，队列截图 `target/composer-native/restarted-queue.png`。设置恢复由真实控件的 `aria-checked` / `aria-pressed` 断言验证；设置截图只覆盖页首，不作为这两项控件的视觉证据。
- 未执行全 workspace 测试及 macOS/Linux 实机验收；上述结论限定为相关测试和 Windows Tauri。当前用户运行的软件未替换，需重新启动开发进程以载入本轮后端变更。

原生脚本：`apps/desktop/scripts/check-composer-native.cjs`。它仅启动临时验收程序、使用独立 D 盘数据和本机模拟 Responses 服务，不调用用户模型、不修改用户会话，不替换当前运行的软件。

## 紧凑队列与输入框编辑

- 采用已审阅的 `demos/follow-up-strip` 设计，正式队列与 Goal 共用输入框上沿：28px 消息行、24px 图标按钮、四行可视上限和内部滚动。去掉独立卡片、逐行“排队中”、文字操作按钮和常驻错误说明；错误原因通过 HoverInfo 查看。
- 点击编辑通过原有 `follow_up_control` 将该条原位标为 `editing`，列表暂时隐藏。主 Composer 使用临时编辑视图，原草稿、附件、技能和模式不被替换，发送或取消后自然恢复。编辑框自动聚焦，支持原有 Enter/长文本保护及 Escape 取消；只显示“编辑第 x 条”和取消图标。
- `editing` 与现有领取操作使用同一文档 CAS，编辑期间阻止队列派发。发送原位更新同一条记录；取消保持原内容；暂停状态保持。编辑状态持久化，重启后队列仍暂停，可以继续编辑或取消，不自动发送旧内容。
- 提交时分别保存准确的正文与前后上下文，编辑只修改正文，保留原附件内容、摘要、技能上下文、模型和远程环境。新 Goal 的 objective 随正文更新。老队列仅在能确定唯一正文位置时恢复编辑上下文；无法还原时保留记录并返回错误。
- 重试已派发失败或结果未知的任务仍需要确认，避免重复执行副作用。正式行为复用既有 RunStore、协调器、权限和事件链路。

此轮验证：`pnpm build` 全部门禁、TypeScript、最终 Vite 和格式检查通过。新增前端回归覆盖保存失败留稿、重复点击合并、会话切换与各自编辑草稿。`cargo test -p deepagent-app-core --test follow_up_edit --offline -j1` 两项通过，覆盖原位顺序、派发互斥、附件和上下文保留、Goal 正文同步、数据库重开以及旧记录兼容。大型 AppCore `--lib` 目标编译遇到 LLVM out of memory，因此改用单独的公共 API 集成测试；未宣称全量 lib 或 workspace 测试通过。

Tauri 验收程序使用临时命令行配置 `--config profile.dev.package.deepagent-desktop.debug=0` 构建，未改用户构建配置。真实 Windows Tauri 验收全部通过：无编辑弹窗、撤回时列表隐藏、取消和发送后恢复原草稿、发送回到原位、编辑期间前驱结束也不派发、28px 行高、八条消息的列表可视区 112px/滚动高度 224px、收起展开、页面刷新、实际进程重启后保留 `editing` 并暂停、没有自动执行待发内容。既有长文本保护和引导续接回归亦通过，页面脚本错误为零。

此轮记录：`target/follow-up-edit-native.log`、`target/follow-up-edit-native/evidence.json`。实机截图：`compact-queue.png` 和 `restarted-queue.png`（位于同一验收目录）。临时验收进程已退出；用户当前软件未替换，正式使用需重新启动 Tauri 开发进程。
