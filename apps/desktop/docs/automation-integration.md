# 自动化前后端对接清单

## 当前交付边界

正式 React 页面在 [AutomationView](../src/components/AutomationView.tsx)。侧栏、筛选、任务菜单、任务对话、输出及来源面板已接入桌面外壳。新建默认仅预览，在桌面弹窗左下角切换为实际调度可使用既有创建能力。预览与真实调度分开，刷新窗口会清除预览数据。

| 页面操作 | 当前行为 |
| --- | --- |
| 创建、列出、删除实际调度 | 真实 IPC。删除须确认，实际任务只能编辑为预览副本 |
| 暂停、恢复、归档、编辑 | 当前窗口的预览任务可操作。真实调度缺少相应命令 |
| 标题、置顶、分叉、移至项目 | 当前窗口展示状态。分叉生成预览副本，移动只改变项目显示，保留原任务工作目录 |
| 最近、链接、新窗口 | 访问自动化后向最近列表提供最多五条未归档任务，按创建时间排序。已保存任务可复制带任务 ID 的窗口地址并在新窗口打开，未注册对外 URI 协议 |
| 任务会话 | 复用 [ChatView](../src/components/ChatView.tsx) 和主聊天的发送、审批、流式回复与停止。首次发送前显示计划摘要。「填入聊天框」只追加任务说明，由用户确认后发送。即使调度仅预览，手动发送仍会调用当前聊天模型，产生普通会话 |
| 会话关联 | 当前窗口按任务 ID 保留文本草稿和手动会话 ID。重新加载后可从普通历史访问已保存的会话。定时触发的运行尚无任务关联接口 |
| 复制 | 有会话时复用主窗口的深度链接、Markdown 导出和工作目录。创建会话前可复制任务 Markdown，已保存任务还可以复制任务链接 |
| 高级设置与上下文 | 任务编辑器的通知、会话复用、模型覆盖、输出及来源只在当前窗口预览。来源面板的文件与目录仅展示名称。聊天输入框的模型、权限和附件使用主聊天规则 |
| 已有模板和聊天创建 | 在新建按钮旁的更多菜单中。通过聊天创建沿用已有事件，会进入真实聊天路径 |

## 已有能力

[前端桥接](../src/api.ts) 与 [Tauri 注册](../src-tauri/src/lib.rs) 的调度命令如下。

| 命令 | 参数 | 返回及用途 |
| --- | --- | --- |
| `list_scheduled_tasks` | 无 | 当前调度存储的任务数组，包含完整 prompt，现阶段仅前端分批渲染 |
| `create_scheduled_task` | cron、prompt、recurring | 校验并写入调度存储，返回 ScheduledTask |
| `delete_scheduled_task` | id | 匹配删除数，0 表示记录已经不存在 |
| `harness_active_models`、`harness_model_selection` | 无 | [模型设置](../src/harnessModelsApi.ts)提供可选模型和当前选择。以 providerId 和 modelName 联合定位 |
| `OPEN_AUTOMATION_EVENT`、`CREATE_AUTOMATION_CHAT_EVENT` | 前端事件 | 打开自动化、通过主聊天发起创建。不能当作持久化完成回执 |

任务 DTO 现有 id、cron、prompt、recurring、createdAt、nextRunAt。时间为毫秒，nextRunAt 可空。没有任务名称、暂停状态、会话 ID 或运行结果。前端以首行作为初始标题。

[ChatService](../../../crates/deepagent-app-core/src/chat_service.rs) 与模型的 Cron 工具使用同一调度存储。[CronService](../../../crates/deepagent-app-core/src/cron_service.rs) 每 60 秒检查一次，使用主机本地时间，取不到偏移时回退 UTC。每次触发走现有后台聊天准入并新建会话，无人值守时需要审批的调用会被拒绝。[调度器](../../../crates/deepagent-runtime/src/schedule/scheduler.rs) 管理单次任务、重复和到期策略。桌面进程退出后没有常驻服务保证准点执行。

## 建议补齐的接口（本地设计，尚未实现）

| 优先级 | 命令或事件 | 业务规则 |
| --- | --- | --- |
| P0 | 扩展 list、增加 get_scheduled_task | 首屏只查摘要、状态、下次运行、最后运行及 revision，支持游标、筛选和搜索。点选再取 prompt 和详情 |
| P0 | update_scheduled_task、set_scheduled_task_enabled | 按 id 和预期 revision 原子更新。保留 ID 和历史，不通过删除再创建实现编辑。暂停后调度器不再接收新的自动触发，已运行任务另行取消。恢复时从当前时间计算下一次触发 |
| P0 | run_scheduled_task_now | 提交客户端请求 ID 去重，返回 taskId、runId、sessionId、准入状态。手动运行不移动下次计划，不恢复已暂停任务。重复点击不重复执行 |
| P0 | list_scheduled_task_runs、scheduled-task-changed | 按任务关联 occurrence、runId 和 sessionId。后台变更、聊天创建、窗口切换按版本刷新；启动时加载最近任务摘要。列表和最近共享同一 ID，不能靠标题关联 |
| P0 | 扩展创建及更新 DTO | 增加 title、projectId、providerId、modelName、reasoningEffort、会话模式、通知、权限和时区。旧任务默认新会话、沿用既有策略。停用模型应提示重新选，禁止隐式切换 |
| P1 | bind_task_source、unbind_task_source、set_task_outputs | 存受控附件或插件引用及输出类型。执行前重新检查项目、文件授权、插件可用性和输出路径，结果引用随运行记录返回 |
| P1 | 任务归档、置顶、分叉、移动与通知 | 归档暂停调度并保留历史，取消归档默认仍暂停。分叉新建 ID 且默认暂停。移动项目先验证权限，再更新绑定。按 runId 对完成、失败、重要更新去重 |

## 对接顺序与验收

1. 先让后端持久化状态并发布变更事件。暂停后重启应用、跨窗口刷新均保持暂停。对并发保存返回冲突，前端保留草稿；删除后保留已产生的会话和审计记录。
2. 关联运行和会话，复用现有 RunStore、run_events、RuntimeEvent 和聊天时间线。按 runId 和序号断线续读，终态只落一次。左侧回复仅使用实际模型事件。用户追问复用现有聊天、审批、停止与排队路径，不能自动改写计划。
3. 同一任务复用会话时通过现有输入租约串行准入。开启新会话时每次获得独立 sessionId。分别验证断线、取消、失败、离线补跑、单次与重复任务、时区变化和跨项目授权失效。
4. 最后接入文件、插件、产物和通知。权限与模型按本次运行快照传递，不改变全局设置。用隔离目录和模拟模型核对任务 ID、IPC 返回、事件序号、会话历史、产物文件和通知次数。

前端回归脚本见 [check-automation.browser.cjs](../scripts/check-automation.browser.cjs)，覆盖不落盘的交互预览。实际调度执行及以上新增接口需要单独的后端验收。
