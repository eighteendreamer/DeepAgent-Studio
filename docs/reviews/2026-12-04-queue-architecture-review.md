# 对话队列设计复核与整改

## 已核实的根因

用户截图中的 `Command get_composer_settings not found` 来自前后端版本不一致：核查时实际用户宿主 PID 24772，2026-12-04 14:41 启动，EXE 最后构建时间为 14:40；当前源码已注册这些命令。本轮此前构建的是独立验收 EXE，没有替换正在运行的旧宿主。我的交付没有闭合开发宿主的兼容入口，组件各自报错又放大了问题。

当前实现还存在三个设计缺口：把读取设置成功当作普通发送的前置条件；把队列的 `dispatching` 快照直接投影成运行开始；首次队列读取 Promise 永久缓存，页面重新挂载没有重建 baseline。不能靠改提示、反复重试未知命令或延长超时解决。

## 参考证据

- Codex：`借鉴/codex/codex-rs/ext/queue/src/service.rs` 的 QueuedItemService 统一持久化和会话派发锁；通过 `start_turn_if_idle` 的实际确认决定移除队列。`state/src/runtime/queued_items.rs` 将身份、顺序、payload 持久化。`tui/src/chatwidget/input_queue.rs` 区分排队、启动未确认、引导未确认和恢复暂停，不把这些都当成运行中。
- DeepSeek Harness：`借鉴/deepseek-harness/packages/core/agent-loop/src/inbox.ts` 的 ReactLoopInbox 用持久化事件重建 next-turn/next-step，按 message id 原位替换；`packages/api/session-controller/src/control.ts` 是 baseline + 后续状态帧；`state/controller.ts` 被动读取不启动任务；`commands.ts` 在宿主上按当前状态更新输入，不由客户端缓存决定执行结果。
- 本项目继续复用 DocumentStore CAS、RunStore、RunCoordinator 和现有权限、取消、RunAssembler。不会复制第三方代码，也不引入第二个事件库或模型执行链。

## 整改边界

1. 输入功能先做一次版本化宿主握手，并集中管理 ready/error/unsupported 状态。旧宿主缺少整套接口时，只禁用新增队列，不影响已有普通聊天和停止；组件不各自重复弹错误。
2. 队列快照只描述持久输入。领取与运行确认分开；只有 RunCoordinator 真实接收后才发布启动通知，快照刷新不制造启动事件。完成状态仍以已有运行账本为准。
3. 队列状态使用显式枚举；持久化格式保持旧字符串兼容。读取不增加 revision、不写空队列；no-op 不产生新版本。提交身份去重核对完整 payload，确认丢失可安全重试。
4. 同会话的控制、领取和运行终态更新复用宿主统一的会话锁；一次失败不导致所有会话不能读取。前端重连/重新挂载先建立基线，再消费 revision 更新。
5. 保留用户已确认的紧凑布局、撤回主输入框原位编辑、附件上下文、重启暂停与未知交付显式恢复策略。引导仍按本项目现有准备快照取消续接，不伪称 DeepSeek 的 next-step 原生注入。

本地设计为 Tauri 窄适配层的握手和队列状态机，依据当前已有架构。验证覆盖旧宿主缺命令、多个组件并发初始化、瞬时错误恢复、重复快照不伪造运行、无效记录隔离、读取无写入、编辑与派发互斥、恢复及真实桌面 UI。

## 实施与验证

- 增加版本化 `composer_initialize`，共享 ready/error/unsupported 状态。旧命令保留兼容；不自动循环调用未知命令、不用前端缓存伪造数据库成功。不支持队列的旧宿主仍可发送普通消息和停止任务。
- FollowUpState 明确区分 Queued、Editing、Dispatching、Running、Failed、Uncertain。字段沿用原有 serde 字符串，老数据无需迁移。真实 RunCoordinator 接收后才发布 `composer://run-started`；队列读取与通知不再生成运行开始。
- 会话锁统一覆盖读取时恢复、控制、领取与接收确认、运行终态更新。恢复只读取当前会话；no-op 不写数据库、不增加 revision，空领取不创建文档。幂等提交比较完整输入，不只比较正文。
- 前端只合并仍在进行中的读取；重新挂载会重新取得 baseline，并以 revision 防止旧响应覆盖新状态。监听注册失败时清理已成功的订阅，重试不会叠加部分监听。
- 保留现有紧凑样式、原位编辑、附件校验和权限/取消链路。没有更换数据库，不迁移或删除用户会话。

实际检查：10 项相关前端回归、3 项公共 API 后端集成测试通过；完整 `pnpm build`、格式检查和 Tauri 构建通过。新宿主完整脚本验收通过（`target/queue-architecture-native.log`），覆盖排队、编辑、原位回送、1/4/8/32 条、滚轮、容量拒绝和重试、引导、实际进程重启恢复，页面错误为零。

另用原来的 14:40 旧 EXE 实际启动独立测试数据，配合当前前端验证：普通消息发送、运行中停止均可用，无缺命令弹窗，新增队列显示单一重启提示。证据为 `target/queue-architecture-old-host-verified/evidence.json`。第一轮旧宿主脚本错误地在 StartView 等待仅 ChatView 存在的提示，调整脚本后重跑通过。

已完成当前日常宿主更新：先只读确认用户库无未结束运行，备份旧 EXE 至 `target/queue-architecture-host-backup/deepagent-desktop-previous.exe`。关闭窗口后旧后台进程未退出，再次确认无运行任务后结束旧宿主，并将已经过验收的新程序更新到原路径。当前真实数据只读验收确认：协议版本 1、设置和队列可读、43 个会话仍在、无缺命令提示（`target/queue-architecture-live-host.json`）。最后关闭临时调试入口，正常重启；不再要求用户自行替换旧宿主。

未执行全 workspace 或 macOS/Linux 实机回归；结论限定于本轮相关测试和 Windows Tauri。
