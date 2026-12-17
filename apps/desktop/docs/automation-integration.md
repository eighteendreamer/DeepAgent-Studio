# 自动化前后端对接清单

## 当前交付边界

正式 React 页面在 [AutomationView](../src/components/AutomationView.tsx)。侧栏、筛选、任务菜单、任务对话、输出及来源面板已接入桌面外壳。新建默认仅预览，在桌面弹窗左下角切换为实际调度可使用既有创建能力。预览与真实调度分开，刷新窗口会清除预览数据。

| 页面操作 | 当前行为 |
| --- | --- |
| 创建、列出、删除、重命名和编辑实际调度 | 真实 IPC。删除须确认，修改保留原任务 ID，旧版本编辑冲突需刷新 |
| 暂停和恢复 | 持久化调度状态，恢复从当前时间重新计算。归档会暂停后续调度并禁止立即运行，保留历史和正在执行的运行。取消归档后仍暂停 |
| 立即运行、停止本次运行 | 真实调度可用。手动运行不改变计划时间，可在暂停时使用。停止通过运行 ID 取消，最终状态来自运行记录 |
| 置顶、分叉、移至项目 | 实际任务在状态组内置顶。分叉复制计划、说明和执行配置，新 ID 默认暂停，不继承历史、归档、置顶和已结束状态。预览任务分叉仍为预览。项目变更下次执行生效 |
| 最近、链接、新窗口 | 访问自动化后向最近列表提供最多五条未归档任务，按创建时间排序。已保存任务可复制带任务 ID 的窗口地址并在新窗口打开，未注册对外 URI 协议 |
| 任务会话 | 复用 [ChatView](../src/components/ChatView.tsx) 和主聊天的发送、审批、流式回复与停止。首次发送前显示计划摘要。「填入聊天框」只追加任务说明，由用户确认后发送。即使调度仅预览，手动发送仍会调用当前聊天模型，产生普通会话 |
| 执行记录 | 默认跟随最近一次运行。点击顶部的执行记录按钮，菜单按时间倒序显示手动和定时运行。选中记录后菜单收起，通过 sessionId 打开对应会话。重启后可回看已保存的记录。任务对话和各次执行的文本草稿在当前窗口分别保留 |
| 流式输出 | 复用主聊天的增量回放。自动化运行首段立即写入，后续按批次写入，界面从已确认的事件序号续读，结束后读取最终会话 |
| 复制 | 有会话时复用主窗口的深度链接、Markdown 导出和工作目录。创建会话前可复制任务 Markdown，已保存任务还可以复制任务链接 |
| 高级设置与上下文 | 定时与立即运行使用任务配置。在任务信息菜单增删来源和输出时直接保存。手动追问使用主聊天规则 |
| 已有模板和聊天创建 | 在新建按钮旁的更多菜单中。通过聊天创建沿用已有事件，会进入真实聊天路径 |

## 已有能力

本地设计采用每个调度服务最多同时执行 3 个任务的限制。已准入的手动请求保留运行 ID，等待名额期间可取消，内核负责写入终态。定时任务按到期时间处理，满额时保留未准入任务的时间锚点，下轮轮询再检查。多个进程不共享并发额度。编辑遇到文件锁时最多额外等待约 1.1 秒，版本冲突仍会返回错误。详见[第七阶段验收](automation-phase7.md)。

[前端桥接](../src/api.ts) 与 [Tauri 注册](../src-tauri/src/lib.rs) 的调度命令如下。

| 命令 | 参数 | 返回及用途 |
| --- | --- | --- |
| `scheduled_task_page` | query、filter、offset | 每页最多 30 条摘要，含最近运行状态，不传正文或执行配置。首批另含最近 5 条未归档任务标题。按标题或说明搜索，筛选 0 至 4 分别表示未归档、已开启、已暂停、已归档、计划已结束 |
| `get_scheduled_task` | id | 按需读取完整配置和最近一次运行。任务不存在时返回 null |
| `list_scheduled_tasks` | 无 | 保留原有完整任务数组接口供兼容调用 |
| `create_scheduled_task` | cron、prompt、recurring、execution 可选 | 校验并写入调度存储，返回 ScheduledTask |
| `update_scheduled_task` | id、revision、cron、prompt、recurring、title、execution 可选 | 更新任务并递增配置版本。省略 execution 保留原配置 |
| `set_scheduled_task_enabled` | id、revision、enabled | 切换调度状态 |
| `run_scheduled_task_now` | id、requestId | 复用手动请求 ID，返回运行和会话 ID |
| `scheduled_output_files` | id、runId | 核对任务归属后，返回会话项目内按约定命名的非空普通文件路径。点击文件复制路径 |
| `deepagent:scheduled-notice` | 任务 ID、运行 ID、状态 | 本次运行结束后按策略发送。系统通知另受桌面通知偏好控制 |
| `cancel_run` | runId | 返回取消请求接收状态，等运行终态确认 |
| `delete_scheduled_task` | id、revision | 当前界面传版本，过期时拒绝。兼容旧客户端省略版本的删除 |
| `archive_scheduled_task` | id、revision、archived | 归档或取消归档并保持暂停 |
| `pin_scheduled_task` | id、revision、pinned | 置顶或取消置顶 |
| `fork_scheduled_task` | id、revision | 锁内校验原任务并创建独立副本 |
| `get_scheduled_run` | id、runId | 校验归属，返回对应运行和会话 |
| `deepagent:open-scheduled-run` | 任务 ID、运行 ID | Windows 通知激活时唤起运行中的主窗口并定位到对应记录 |
| `harness_active_models`、`harness_model_selection` | 无 | [模型设置](../src/harnessModelsApi.ts)提供可选模型和当前选择。以 providerId 和 modelName 联合定位 |
| `OPEN_AUTOMATION_EVENT`、`CREATE_AUTOMATION_CHAT_EVENT` | 前端事件 | 打开自动化、通过主聊天发起创建。不能当作持久化完成回执 |

任务 DTO 在原有 id、cron、prompt、recurring、createdAt、nextRunAt 上增加 title、revision、paused、exhausted、lastRun。时间为毫秒。暂停和单次计划已触发时 nextRunAt 为空。列表从 schedule.accepted 和 runs 投影最近运行。单次计划结束与执行成功分别显示。新的桌面重复计划长期有效，旧任务与工具创建的任务沿用原有期限。

[ChatService](../../../crates/deepagent-app-core/src/chat_service.rs) 与模型的 Cron 工具使用同一调度存储。[CronService](../../../crates/deepagent-app-core/src/cron_service.rs) 正常时每 5 秒检查一次，使用主机本地时间，取不到偏移时回退 UTC。每次触发走现有后台聊天准入，无人值守时需要审批的调用会被拒绝。[调度器](../../../crates/deepagent-runtime/src/schedule/scheduler.rs) 管理单次任务、重复和到期策略。桌面进程退出后没有常驻服务保证准点执行。

## 任务执行配置（本地设计）

列表和保存结果均返回 `execution`。提交时用完整对象替换，旧任务缺少此字段时使用默认值。保存与执行前都校验固定模型和项目。任务不存凭据，不修改全局选择。

| 字段 | 规则 |
| --- | --- |
| model | 默认跟随系统。固定时传 providerId、modelName 和可选 reasoningEffort，省略强度时按模型自动解析。模型失效时拒绝运行 |
| project | 默认跟随活动项目。固定时使用注册目录的绝对路径，移除或目录不可用时拒绝运行 |
| readOnly | 默认 false，使用系统权限。true 时要求最终运行快照为只读 |
| reuseSession | 默认 false，每次新建。true 时仅复用同一任务上次未结束、项目一致的普通会话。运行记录仍按 runId 区分，共享会话的记录展示同一聊天与草稿 |
| sources | 最多 32 项。file、folder 使用绑定项目内的绝对路径，plugin 使用已安装、已启用且可用的插件 ID。保存和执行前检查。模型收到相对路径或插件引用，实际访问走原有工具权限 |
| outputs | document、slides、spreadsheet、site 分别对应 docx、pptx、xlsx、html。必须绑定固定项目且任务未选只读。要求模型在项目根目录创建 `automation-{runId}.{扩展名}`，实际生成取决于工具、模型和权限。按文件名查询，不校验文档格式 |
| notification | important 默认提醒失败和中断，always 另提醒成功，failures 仅提醒失败，never 关闭。取消静默。准入前校验失败尚无运行终态，不触发完成通知 |

## 建议补齐的接口（本地设计，尚未实现）

| 优先级 | 命令或事件 | 业务规则 |
| --- | --- | --- |
| P0 | 扩展 list、增加 get_scheduled_task | 首屏只查摘要、状态、下次运行、最后运行及 revision，支持游标、筛选和搜索。点选再取 prompt 和详情 |
| P0 | 任务配置变更通知 | 聊天创建和跨窗口修改配置后按版本刷新，启动时加载最近任务摘要 |
| P0 | 扩展创建及更新 DTO | 增加时区。创建时支持独立标题 |

## 执行历史验收

任务变更与运行边界共用 `deepagent:scheduled-run-changed`。可见窗口立即刷新，隐藏窗口恢复时刷新。编辑器保留打开时的版本与草稿，保存冲突时不覆盖其他窗口。设置 `DEEPAGENT_MANAGEMENT_ONLY=1` 可仅运行双窗口验收。完整脚本还模拟通知激活事件并检查历史运行选中状态，系统通知的展示与点击需另行验证。

`list_scheduled_task_runs` 以任务 id 和可选的 before 运行 ID 查询，界面每页显示 20 条，第 21 条仅用于判断是否还有下一页。运行开始和结束时，`deepagent:scheduled-run-changed` 通知前端重新读取列表。通知不携带消息正文。

桌面脚本让模拟模型等待界面显示第一段后再完成回复。重启应用后回看已保存的消息，并在定时成功和手动取消两条记录之间切换，验证会话和草稿隔离。

## 对接顺序与验收

1. 先让后端持久化状态并发布变更事件。暂停后重启应用、跨窗口刷新均保持暂停。对并发保存返回冲突，前端保留草稿；删除后保留已产生的会话和审计记录。
2. 关联运行和会话，复用现有 RunStore、run_events、RuntimeEvent 和聊天时间线。按 runId 和序号断线续读，终态只落一次。左侧回复仅使用实际模型事件。用户追问复用现有聊天、审批、停止与排队路径，不能自动改写计划。
3. 同一任务复用会话时通过现有输入租约串行准入。开启新会话时每次获得独立 sessionId。分别验证断线、取消、失败、离线补跑、单次与重复任务、时区变化和跨项目授权失效。
4. 在隔离项目绑定文件来源，模拟模型发出 write_file 调用，核对实际 HTML 内容、产物查询、通知次数，以及越界来源、无效插件和只读写入的拒绝结果。

前端预览回归见 [check-automation.browser.cjs](../scripts/check-automation.browser.cjs)。桌面验收在 apps/desktop 运行 `node scripts/check-automation-native.cjs src-tauri/target/debug/deepagent-desktop.exe`，需要 Vite 和 Playwright。脚本隔离启动目录和数据目录，使用本地模拟模型。按最近一分钟实际触发，暂停并重启测试进程，跨过下个周期后检查请求数，再验证编辑、立即运行、取消、恢复和删除。
