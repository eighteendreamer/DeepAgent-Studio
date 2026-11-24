# Octopus / NextCoWork：第 7 节源码深入阅读记录

日期：2026-11-24。配套总览：[架构与功能对照](2026-11-24-octopus-nextcowork-architecture-review.md)。本文按总览第 7 节的 10 + 6 组入口继续阅读，重点回答“顺序、状态、不变量、失败分支以及如何借鉴”。仅修改分析文档，不修改产品实现。

证据口径：下文“源码事实”来自本地生产代码；“测试证据”指已阅读测试的安排和断言，**不表示本轮执行通过**；“本地建议”是面向 DeepAgent Studio 的设计建议，尚未实施。源码链接指向当前本地快照，后续代码变更可能使结论失效。

参考快照：NextCoWork `ceb1d4fd6e7dd57b22cf46343059ca60e7bb1a02`，Octopus `a1ca41044e88fc20f749b8ceea8d55426686adf1`。本轮主仓库起点为总览文档提交 `1a94a350`。

## 1. NextCoWork：从循环到生产装配

### 1.1 AgentLoop：先预检整批，再执行，最后一次性提交结果

入口：[AgentLoop](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/AgentLoop.cs)、[RunExecution](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/RunExecution.cs)、[工具执行](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/RunExecution.Tools.cs)、[流处理](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Loop/RunExecution.Streaming.cs)。

源码事实：每次 Run 创建独立 RunExecution，Loop 依赖模型客户端、时钟、ID、延迟器及注入的 Hooks。循环不直接处理持久化和权限。执行顺序是：补旧孤儿调用 → 提交新输入 → PrepareTurn → 流式模型请求 → 提交助手消息 → 工具批处理 → turn_end → 插入 steering → 下一轮。steering 不会插进调用与结果之间。

工具批处理分为三个阶段：顺序预检所有调用；若任一可执行工具 `ConcurrencySafe=false`，整批可执行工具串行，否则并行；最后按**原调用顺序**把所有结果提交为一条消息。即使用户在预检或执行中取消，已完成结果保留真实值，未完成项补中断结果，提交之后才重新传播取消。`ToolStart/ToolEnd` 使用调用 ID 去重，迟到 progress 在 slot 已结束后被丢弃。

这形成两个值得区分的边界：所有预检结束后才开始这一批的副作用；“执行已返回”仍要经过输出截断和 AfterTool 才记入 slot 的完成结果。AfterTool 的允许修改受 GuardAfterTool 约束，不能任意替换既有输出。

流失败时，只有 Network 错误进入这里的断流重试：丢弃该次增量并发 message_discard，重新请求。工具要等整条响应结束才执行，所以此处重试不会重放已执行的工具。用户取消则尝试保存可显示的半截回复，并剔除未闭合的工具调用块。首字节前的供应商重试属于模型层，不能把两种重试混在一起。

测试证据：[AbortTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Kernel.Tests/AbortTests.cs) 中 `Results_of_tools_that_finished_before_the_abort_are_committed_with_their_real_values` 明确断言同批 c1 中断、c2 保留真实成功输出，且结果仍按 c1/c2 排列；另有串行批取消后第二工具不启动、审批挂起仍补齐结果的用例。[ToolTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Kernel.Tests/ToolTests.cs) 覆盖预检串行。[StreamFailureTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Kernel.Tests/StreamFailureTests.cs) 用于断流分支的后续对照。

本系统映射：[loop_engine](../../crates/deepagent-runtime/src/loop_engine.rs)、[tool_pipeline](../../crates/deepagent-runtime/src/tool_pipeline.rs) 已有统一工具链、并发与独占屏障。NextCoWork 的“整批降为串行”不应直接取代本系统既有调度策略；值得借鉴的是把取消配对、真实结果保留、steering 插入位置变成跨入口测试。Loop 的 unbounded channel 也不能视为已有严格内存背压保证。

### 1.2 AgentSession：每轮能力快照与运行级稳定前缀

入口：[AgentSession](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Session/AgentSession.cs)、[Turn](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Session/AgentSession.Turn.cs)。

源码事实：Session 用 SemaphoreSlim 限制同一实例只运行一个 Run，Wait(0) 获取失败立即返回 busy，而不是在 Session 内排队；RunState 持有完整转录和本轮装配状态，长期数据归 Storage。每轮先生成 ToolSnapshot，再用同一快照下发 schema 和解析后续工具名，避免模型看到的工具与执行时的工具目录不一致。上下文装配之后检查自动压缩，成功则重新装配，最后进行输入量加保留输出量的协议窗口硬校验，并在发请求前发 context_usage。

时间、环境事实、项目指令和 Git 状态在 Run 开始时取得，作为稳定前缀；每轮变动内容另外装配。这里是有意以运行中事实更新频率换取前缀稳定，不能把旧 Git 状态当作每次工具执行后的实时真相。环境准备失败会记录诊断后继续，由后续工具产生明确环境错误。

消息提交先于 message_end；Session 释放自身锁之后才发 run_settled。RunRegistry 还另有跨会话操作的占用控制，因此不能只看到 Session 锁就断言已覆盖所有编辑、删除和队列操作。被 watchdog 放弃的驱动在 PrepareTurn、Commit 及扩展通知前检查 IsAbandoned，防止醒来后继续写历史或再发模型请求。

测试证据：[SessionTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Session.Tests/SessionTests.cs) 在 run_end 与 run_settled 回调内读取数据库数量和 IsBusy，断言消息已写入、settled 时锁已释放；并发 Run 被拒绝时不发 run_start/settled。abandonment 的定向测试见下文运行注册表部分。

本系统映射：[run_assembler](../../crates/deepagent-app-core/src/run_assembler.rs) 是生产装配入口，[input](../../crates/deepagent-runtime/src/input.rs) 管理输入租约。建议先核对工具注册变更是否会影响正在运行的一轮、项目事实何时刷新，以及取消后各写入点是否受同一运行身份约束；无需新建 Session 服务和第二套写入路径。

### 1.3 ExtensionHost：组合语义和失败策略都必须明确

入口：[ExtensionPoints](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Extensions/ExtensionPoints.cs)、[ExtensionHost](../../借鉴/NextCoWork/src/Ncw.Agent.Kernel/Extensions/ExtensionHost.cs)、[PermissionExtension](../../借鉴/NextCoWork/src/Ncw.Agent.Extensions/Permissions/PermissionExtension.cs)。

| 扩展类型 | 组合含义 | 异常边界 |
| --- | --- | --- |
| Notify | 依次通知，无返回替换值 | 诊断后继续其他处理器 |
| Mutate | 多个处理器修改同一对象 | 已做修改保留，没有事务回滚 |
| Transform | 前一个输出成为后一个输入 | 失败保留上一个值 |
| Gate | 由该点的合并规则决定短路和结果 | 默认弃权；可注册 onFailure |
| LastWins | 每个处理器看原输入，最后非空替换获胜 | 不能理解为链式 Transform |
| Contribution | 注册工具、命令和系统提示节 | 集中收集，不是运行时散落注册 |

源码事实：处理器按 Order、注册顺序稳定排序；令牌触发的取消异常不吞。安全点不会因为叫 Gate 就自动 fail-closed：通用 Gate 失败可弃权，PermissionExtension 显式配置失败拒绝。其内部 Hook/Interceptor 的失败又是诊断后弃权，自动审核器失败则回退人工。必须逐层说明，不能统称“扩展异常一律拒绝”。

参数修改有两道不同检查：PermissionExtension 对 Hook 修改或用户 allow_edited 的目标重新计算路径、网络闸门与 deny/拦截规则；Loop 对最终 Edit 输入重新做工具参数校验。仅重新校验 JSON/schema 不能替代重新判断权限。用户明确批准的改写不会再重复弹同一个人工询问。

测试证据：[ExtensionTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Kernel.Tests/ExtensionTests.cs) 对顺序、Mutate 保留早期修改、Transform 跳过失败、LastWins 看原输入、普通 Gate 异常弃权、权限扩展异常拒绝和取消传播均有独立断言。这比只有“Hook 被调用”更能保护架构语义。

本地建议：先为本系统 [HookRegistry](../../crates/deepagent-hooks/src/registry.rs) 的 `Deny > Ask > Modify > Continue`、已有 Decorator/Continuation 制作组合表与同类测试。不要照搬 LastWins 或另一套权限扩展，改变已有拒绝优先级；提示、观察与权限处理器也不应共用模糊的失败策略。

### 1.4 RunRegistry：终态、收尾、订阅是三个边界

入口：[RunRegistry](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunRegistry.cs)、[RunHandle](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunHandle.cs)、[RunSubscription](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunSubscription.cs)、[RunEventLog](../../借鉴/NextCoWork/src/Ncw.Agent.Runs/RunEventLog.cs)。

源码事实：Registry 在启动前登记会话 reservation 和订阅；子 Run 继承订阅后再启动。Drive 的 finally 总会进入 Settle，且 TryBeginSettle 只允许一次；顺序是停止 watchdog → 尝试记录 Run 终态 → 仅移除属于该 Run 的 reservation → 发 run_settled → 扩展 → 续跑队列 → 回收。run_end 到 settled 之间仍占着会话，不能提前开始下一条或修改历史。

正常取消先触发令牌，超过宽限期才由 watchdog 放弃驱动并强制收口。RunHandle 拒绝终态后的普通事件，Session 拒绝被放弃驱动的落库；这两层保护分别解决“UI 复活”与“数据库被迟到任务改写”。只丢事件不够。此机制也不等于杀掉不认取消的外部操作，更不保证撤销已经发生的文件副作用。

Attach 在注册表锁内协调后代关系，在每个 Run 的锁内完成快照和订阅注册；因此它提供的是每个 Run 的原子衔接，不是整棵树所有字段的数据库事务快照。待决交互数在锁外读取，只是附带信息。

事件日志分两种裁剪：完整 message_end 到来后删除同消息的冗余 delta；超过条数/字节预算后有损删除头部，游标过旧返回 Lost。seq 可以有洞，按 `seq > since` 筛选。工具进度中的子代理排队位置会特别保留，因为父 Task 的 tool_end 不意味着排队中的后台子任务已启动。

订阅只合批 MessageDelta；结构事件会连带之前的 delta 立即 flush。发送方返回 false 时，纯 delta 整批可丢，包含结构事件则关闭订阅并通知 resync；监听器抛异常则诊断并隔离，不影响运行。这要求传输适配器以约定方式报告“缓冲已满”，不能以异常替代 false 后仍声称结构事件必达。取消订阅与取消 Loop 消费是两件事。

测试证据：[SubscriptionTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Runs.Tests/SubscriptionTests.cs) 有结构事件立即 flush、纯增量溢出、结构事件 resync、Attach 与事件并发的断言。[AbandonedWriteTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Runs.Tests/AbandonedWriteTests.cs) 使用真实 AgentSession、SQLite 和手动时钟，卡住忽略令牌的工具、强制 settle 后再放行，断言历史不变、settled 仅一次、后续新 Run 能正常提交。

本系统映射：[RunStore](../../crates/deepagent-persistence/src/run_store.rs)、[kernel](../../crates/deepagent-runtime/src/kernel.rs)、[run_coordinator](../../crates/deepagent-app-core/src/run_coordinator.rs)。保留本系统 durable run_events；可借鉴的是“执行终态 / 控制面收尾完成”的明确定义、旧驱动写入隔离和订阅溢出契约。NextCoWork 的 RecordRun 捕获写库失败后继续 settle，所以 settled 并不是“所有数据库写入必定成功”的强事务证明。

### 1.5 子代理：抢到名额、执行完成、报告送达分别确认

入口：[SubagentService](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/SubagentService.cs)、[SubagentQueue](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Queue/SubagentQueue.cs)、[ReceiptStore](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/ReceiptStore.cs)、[SubagentReports](../../借鉴/NextCoWork/src/Ncw.Agent.Subagents/Runtime/SubagentReports.cs)。

源码事实：队列锁内同步调用快速 Start 回调完成 Run 登记，下一候选者才能读到更新后的占用；不是先唤醒等待者再让各线程竞争启动。前台等待者计入阻塞依赖，后台等待者不计入父 Run 阻塞；死锁判断使用占用 Run ID 和阻塞关系，而非只有计数。队列有长度上限和兜底重扫，父 Run 取消与正常结束都能移除等待者，全局并发数 0 表示禁用。

子代理深度有限，权限取父实时权限与定义权限中较保守者；父运行期间调低档位会影响子代理。工作区隔离可使用 worktree，但它不应被描述为权限沙箱。前台转后台只允许仍 Running 的子 Run，避免 run_end 与收尾读取 Background 的竞态。

ReceiptStore 解决的是另一条竞态：子已完成，父 Task 工具结果消息尚未落库。Apply 找不到目标先缓存 patch，父会话 settled 时按会话 Flush；单条消息用比较并替换避免并发覆盖，状态单调合并。这个待补集合在内存中，不能据此承诺“patch 在写库前崩溃也不丢”。

后台报告状态为 pending → injecting → reported / blocked：injecting 只是运行时状态，持久层先保留 pending，消费确认后才 reported。报告携带子会话最后助手消息全文，摘要只供卡片预览；缺全文才退回摘要。中止子任务不自动开新一轮父会话，避免用户停止后被报告唤醒；手动处理可以重试。进程内 reporting 集合防并发，手动入口会读取已落库状态并阻止 reported 重投；自动 ChildFinished 入口没有同样的前置读取，不能把手动入口的幂等检查扩大为任意重复完成通知下的保证。消费确认与回执写入也不是已证明的跨表原子事务，不能扩大成崩溃边界下 exactly-once。

测试证据：[SubagentQueueTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Subagents.Tests/SubagentQueueTests.cs) 有 inline Start 不超额、跨线程竞争、父正常结束和取消、后台等待不误判死锁；[ReceiptStoreTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Subagents.Tests/ReceiptStoreTests.cs) 先 Apply=false，再提交父结果，其他会话 Flush 不生效，正确会话 Flush 后最终 done/pending，并检查全文读取不误用摘要。

本系统映射：[subagent_runner](../../crates/deepagent-app-core/src/subagent_runner.rs)、[TaskTool](../../crates/deepagent-builtins/src/task_tool.rs)、[scheduler](../../crates/deepagent-subagents/src/scheduler.rs)、[worktree](../../crates/deepagent-subagents/src/worktree.rs)。已有调度、后台状态、取消和 worktree；借鉴重点是快速完成竞态、容量分配原子性和报告消费确认。仅对产品明确需要回传的子任务讨论投递状态，保留 fork 输出不注入父上下文的既有语义。

### 1.6 ExecutionEnvironment：把“在哪里执行”落实到可检查的依赖边界

入口：[IExecutionEnvironment](../../借鉴/NextCoWork/src/Ncw.Agent.Environments/IExecutionEnvironment.cs)、[工具架构测试](../../借鉴/NextCoWork/tests/Ncw.Agent.Tools.Tests/ArchitectureTests.cs)。

源码事实：接口统一 Fs、进程、PTY、环境内部 TCP、到设备回环的转发、路径规则和环境状态；Generation 表示连接代次，旧代资源不能静默接到新连接。设备与环境标识同时用于审批和工具卡片。EnsureReady 与工具探测属于环境生命周期，业务工具不用自己区分本机和 SSH 的启动方式。

架构测试从三处卡边界：读取程序集引用，禁止工具层引用协议/存储/UI/Host；检查 csproj 只引用 Kernel 和 Environments；扫描源码禁止常见本机 File/Directory/Process、环境变量和本机路径 API。其优势是把“不要偷用本机 IO”从约定变成回归约束；正则仍可能漏掉别名、间接调用等路径，不是完整程序安全证明。[环境测试](../../借鉴/NextCoWork/tests/Ncw.Agent.Environments.Tests/SshLogicTests.cs) 另覆盖命令参数、工作目录与环境变量传递等细节，接口存在不能替代这些测试。

本系统映射：[run_environment](../../crates/deepagent-app-core/src/run_environment.rs)、[SSH 连接租约](../../crates/deepagent-ssh/src/connection/connection_lease.rs)、[sandbox_backend](../../crates/deepagent-app-core/src/sandbox_backend.rs)。连接代次与资源所有权已有对应。建议先为工具、Hook、插件的依赖方向和远程执行路径做自动边界检查，保持环境位置与权限/OS 隔离分层，不能用统一环境接口取代 SandboxBackend。

### 1.7 ConversationReducer：运行镜像重建与会话副作用分开归并

入口：[ConversationReducer](../../借鉴/NextCoWork/src/Ncw.Client/Stores/ConversationReducer.cs)、[DeviceLink](../../借鉴/NextCoWork/src/Ncw.Client/Devices/DeviceLink.cs)、[ActiveRuns](../../借鉴/NextCoWork/src/Ncw.Core/Domain/ActiveRuns.cs)。

源码事实：Run 事件用 `(deviceId, runId, seq)` 判断重放，设备活动索引用 rev 判断新旧。这两个版本属于不同域，不能拿一个序号代替另一个。快照会重新 fold Run 视图，但只有 `event.seq > 已见seq` 的事件才对会话历史产生插入消息、改回执等副作用。否则用户编辑重发、截断旧消息后，迟到快照就会把旧回复重新插回去。

快照合并还分别处理 phase、settled、工具、streaming、thinking、retry 等字段，不能只用“终态优先”一句话概括：旧快照也可能复活已经完成的工具或重复半截文本。断线将仍活跃的 Run 标 unknown，既不伪造结束，也不继续按在线运行派生显示；恢复以新事件和权威索引对账。侧栏等位置的活动状态通过共享纯函数推导。

测试证据：[ConversationReducerTests](../../借鉴/NextCoWork/tests/Ncw.Client.Tests/ConversationReducerTests.cs) 明确安排“接收旧回复 → 历史重置仅保留新问题 → 旧终态快照抵达”，最后仍只有新问题；另有旧 running 工具快照不复活、断线只影响目标设备及活动索引旧 rev 不生效。

本系统映射：[App.tsx](../../apps/desktop/src/App.tsx) 已有 replayRunEvents 与运行对账。可借鉴的首要改进是从现有逻辑提取纯归并函数，并覆盖上述交错顺序。先测出现有行为，再决定是否改结构；不再增加一份会话 Store 或把网络回调直接散到各卡片。

### 1.8 MethodRouter：契约集中值得学，幂等实现仍需审查

入口：[MethodDef](../../借鉴/NextCoWork/src/Ncw.Protocol/Methods/MethodDef.cs)、[ServerSession / MethodRouter](../../借鉴/NextCoWork/src/Ncw.Protocol/Session/ServerSession.cs)、[GoldenV1](../../借鉴/NextCoWork/tests/Ncw.Protocol.Tests/GoldenV1.cs)、[IdempotencyTests](../../借鉴/NextCoWork/tests/Ncw.Protocol.Tests/IdempotencyTests.cs)。

源码事实：方法表集中声明 Query/Command、最小角色、允许承载、能力归属和参数/结果类型形状；Router 先检查角色和承载，Command 必须带 Idem。幂等缓存键是 `Principal + 方法名 + Idem`，Principal 为远端证书指纹或固定的 local，不是 ClientId。相同 key 不包含参数摘要，因此调用方必须为不同意图使用不同 Idem；不能宣传为按 hello ClientId 完整隔离。

缓存保存 Task 结果，可重试错误会移除；保留期为 24 小时，按分钟或新增量触发扫描，仅淘汰已完成条目。100000 是清理目标而非每刻严格硬上限：测试允许扫描前有额外条目，未完成调用也不会按该上限直接移除。它是进程内缓存，不是重启后仍有效的命令账本。

**深入阅读新增风险：同键并发可能重复启动副作用。** InvokeAsync 在 ConcurrentDictionary.GetOrAdd 的 valueFactory 内直接调用 Execute；ServerSession 对请求用 Task.Run 并发派发。GetOrAdd 只保证最终存入一项，工厂函数可以并发执行多次；因此两个同键请求仍可能各自启动 handler，最后只是取到同一个缓存结果。当前 IdempotencyTests 的顺序重试断言不能证明这一并发性质。微软 GetOrAdd 官方说明的 Remarks 明确覆盖这一行为，查证地址：`https://learn.microsoft.com/en-us/dotnet/api/system.collections.concurrent.concurrentdictionary-2.getoradd?view=net-11.0`。

本轮通过 PowerShell Add-Type，在宿主 .NET `10.0.14` 上做双线程 Barrier 语义探针，实测 `factories=2; sideEffects=2; entries=1; sameResult=True; timedOut=0`。这是该字典用法的最小复现，**不是运行 NextCoWork .NET 11 真实 Router 测试**；应在其目标 SDK 下补同键并发 handler 计数回归。还需核对旧请求移除可重试失败时，是否误删后来同 key 的新条目；本文只标注审查点，不宣称已经复现后一竞态。

本系统映射：[harness-protocol](../../crates/deepagent-harness-protocol/src/lib.rs)、[app_server](../../apps/cli/src/app_server.rs)、[SDK tests](../../packages/sdk/tests)。本系统已有协议与生命周期测试；可借鉴集中方法元数据、冻结 wire fixture 和入口矩阵，而不是复制当前缓存实现。若增加命令去重，应与现有 RunStore 的持久身份衔接，分别证明顺序重试、并发重复、失败重试、重启恢复和作用域隔离。

### 1.9 上下文与压缩：历史事实、出站转换、摘要边界分层

入口：[HistoryTransform](../../借鉴/NextCoWork/src/Ncw.Agent.Llm/History/HistoryTransform.cs)、[ContextAssembler](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Context/ContextAssembler.cs)、[Compactor](../../借鉴/NextCoWork/src/Ncw.Agent.Session/Compaction/Compactor.cs)。

源码事实：HistoryTransform 在编码前生成副本，以 API/provider/model 来源决定是否携带 thinking/opaque 内容，按目标格式稳定改写工具调用 ID 并同步改写结果；丢弃孤立结果、给缺失结果补合成错误，按目标图片能力换占位。错误或中止的助手消息可留给用户看，但不原样重放给模型。这是出站兼容规则，不是改写原始记录。

ContextAssembler 从装饰后的 system、messages、tools 估算，而不是只算裸历史；输入判据取估算与已知输入量的较大值，避免低报 usage 让压缩过迟。Session 用有效窗口决定提前压缩，用协议窗口做最终硬校验。Loop 只在完整响应后记录 usage 和请求时的尾锚点；压缩后锚点不再对应，不能继续拿压缩前 usage 当新上下文的准确占用。

Compactor 以前次摘要为基底加入新历史，程序累计文件操作清单；摘要请求超长则裁剪再试，连续自动压缩失败有熔断。恢复文件受数量和预算限制，并非把所有读过的文件完整塞回去。摘要形成 internal 用户消息与 CompactBoundary，模型视图从边界开始，完整原始历史仍留在数据库。

测试证据：[HistoryTransformTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Llm.Tests/HistoryTransformTests.cs) 断言原历史不变、跨来源处理、ID 双向一致与缺失结果修补；[SessionCompactionTests](../../借鉴/NextCoWork/tests/Ncw.Agent.Session.Tests/SessionCompactionTests.cs) 覆盖完整历史保留、模型视图裁剪、真实量偏大触发压缩、真实量偏小不放松判据、三次失败熔断与无内容 context-length 错误仅压缩一次。

本地建议：借鉴“来源信息不丢、出站适配不污染账本、usage 有锚点、压缩有边界与失败预算”。本系统 DeepSeek 参数及 reasoning 处理仍必须在既有 provider adapter 内单独验证；NextCoWork 对 Anthropic/OpenAI 的来源筛选、ID 长度和消息过滤不是可直接移植的 DeepSeek 规范。

### 1.10 生产装配与 sidecar：可测试守护逻辑，不能混同业务恢复

入口：[ConversationService](../../借鉴/NextCoWork/src/Ncw.Agent.Host/Conversation/ConversationService.cs)、[LocalAgentSidecar](../../借鉴/NextCoWork/src/Ncw.Desktop/LocalAgentSidecar.cs)。

源码事实：ConversationService 统一创建环境服务、权限 Run 状态、工具注册、扩展域、会话目录、子代理与 RunRegistry，再 Bind 子代理/计划服务。InteractionGate 的事件经 Registry.Post 进入 Run 流，活动索引和队列变化再投影到协议主题。前面各层在生产装配中有真实接线，不只是设计接口。

sidecar 把找到可执行文件、拉起进程、协议握手成功分成里程碑；接管兼容的旧 Agent，不能仅靠 stdout 的 ready 判健康。崩溃有退避和连续失败阈值，数据/配置错误不无限重启。旧 Agent、新 Agent 与旧客户端的版本冲突分开处理；退出是否保留 Agent、是否拥有 stdin 和是否由自己启动都参与资源处置。进程、握手、时钟抽象使这些策略可以离线测试。

测试证据：[SidecarSupervisorTests](../../借鉴/NextCoWork/tests/Ncw.Desktop.Tests/SidecarSupervisorTests.cs) 覆盖残留进程接管、令牌拒绝不误杀、新旧版本、stdin 关闭后的逐级停止、崩溃退避，以及等待重启期间 Dispose 不再启动。用假时钟测试守护，不等于真实 Windows 分发包验收。

本系统映射仍以 RunAssembler/ChatService/RunCoordinator 和已有持久恢复为核心。仅当需要独立 app-server/daemon 进程时借鉴守护策略；“sidecar 重启成功”与“旧 Run 恢复成功”必须分别验收，不能由守护状态直接推断任务恢复。

## 2. Octopus：从能力编译到终端与插件宿主

### 2.1 AgentDefinition / Compiler：能力目录有价值，默认值与恢复优先级同样重要

入口：[AgentDefinition](../../借鉴/Octopus/src/Octopus.Core/Agents/AgentDefinition.cs)、[AgentCommandCompiler](../../借鉴/Octopus/src/Octopus.Agents/AgentCommandCompiler.cs)。

源码事实：定义包含探测、能力、信号、账号、ACP 和固定 probes；能力块为 null 表示不支持，UI 不显示对应配置。Compiler 把定义、Profile 和单次 Launch 编成 executable、参数数组、环境覆盖和 unset 列表，Preview 再通过 shell builder 格式化。编译与 shell quoting 分开，便于用纯输入输出验证跨 Agent 差异。

具体优先级有业务意义：启动参数覆盖 Profile 的模型/effort；effort 受当前模型支持项约束；按指定 SessionId 恢复优先于 continue latest，两者成功选中后不会再附初始 prompt；外部 CLI 不支持的权限档位回退到该 Agent 定义的默认值。环境变量有显式覆盖顺序，signal overlay 最后合入，避免监听注入被前面的同名配置冲掉。额外目录若使用可变长参数，还要防后面的 prompt 被当作目录吞掉。

测试证据：[CompilerTests](../../借鉴/Octopus/tests/Octopus.Agents.Tests/CompilerTests.cs) 覆盖 launch/profile/default、模型限定 effort、指定 session 加账号环境、resume 与 prompt 排斥，以及各类 feature 参数。这里能证明编译器按定义输出，不能证明外部 CLI 新版本仍接受这些参数。Verified 是项目自己的检查标记，不是本轮实际启动认证。

本地建议：如果本系统确需外部 CLI，先把“声明支持 / 本机已安装 / 当前可用 / 可由宿主约束”分开，能力驱动 UI，集中参数编译与启动适配。不要为此改本系统 provider/tool 体系，也不要把外部 Agent 的 Full 参数映射成内部沙箱保证。

### 2.2 TerminalSession：视图可换，进程身份与有序状态继续保留

入口：[终端抽象](../../借鉴/Octopus/src/Octopus.Terminal/Abstractions.cs)、[TerminalSessionRegistry](../../借鉴/Octopus/src/Octopus.Terminal.Avalonia/TerminalSessionRegistry.cs)、[TerminalSession](../../借鉴/Octopus/src/Octopus.Terminal.Avalonia/TerminalSession.cs)。

源码事实：Registry 按 item key 复用 Session，Session 可以无视图先启动，隐藏时仍解析输出；关闭 item 才关闭 Session。CloseAsync 的可选 only 参数比较实际 Session 对象，旧视图清理不能误关同 key 下的新 Session。创建时启动失败会处置该实例，成功才登记。

Tap 在同一锁内取快照并挂监听，输出字节及 resize/reset 共用位置序列。position 不只是原始字节偏移：resize/reset 各消耗一个位置。mirror 以确定位置应用事件，收到 resize 通知才更新尺寸；附着资源处置只取消观察和尺寸所有权，不天然结束进程。镜像终端不重复回答设备查询，避免多个视图都向进程回送查询响应。

**新增的精度边界：Native 与 VT 快照能力不同。** [SessionTapTests](../../借鉴/Octopus/tests/Octopus.Terminal.Tests/SessionTapTests.cs) 在持续 400 行输出期间附着，比较镜像与源屏幕；另断言输出 abc 后 resize 的位置为 3，下一段输出位置为 4。全屏程序测试明确指出：Native 快照可以带离开备用屏幕后要恢复的原屏；VT 文本仅携带当前屏，退出备用屏后不能据此宣称完整终端状态无损恢复。方法名提到 restart，不等于该位置断言片段已覆盖所有 restart 分支。

本系统映射：[terminal](../../crates/deepagent-terminal/src/lib.rs)、[terminal_lease](../../crates/deepagent-app-core/src/terminal_lease.rs) 已有连接代次、epoch 输入所有权与持久租约。借鉴重点是附着快照与实时输出的原子衔接、结构事件位置和镜像响应规则。保留现有输入租约，不用 Octopus 的视图对象身份取代跨进程代次校验。

### 2.3 ACP：进程管理、协议运行态、GUI 分层，但恢复取决于能力

入口：[AcpSessionHost](../../借鉴/Octopus/src/Octopus.Acp/Process/AcpSessionHost.cs)、[AcpSessionRuntime](../../借鉴/Octopus/src/Octopus.Acp/Protocol/AcpSessionRuntime.cs)、[AgentGuiTabViewModel](../../借鉴/Octopus/src/Octopus.App/AgentGui/AgentGuiTabViewModel.cs)、[权限协调](../../借鉴/Octopus/src/Octopus.Acp/Client/AcpPermissionCoordinator.cs)。

源码事实：ProcessSession 持有外部 OS 进程、stdio 和 stderr 有界缓存；Runtime 管 initialize、会话、prompt、模式、模型、权限和提问；GUI 订阅结构化事件并保存 AcpSessionId。协议层与进程工厂可替换，所以测试能用内存管道和模拟 Agent。

恢复顺序是 initialize 获知能力后：有 resumeSessionId 且支持 load 就 session/load；否则支持 resume 就 session/resume；两者都不支持则 session/new。load 使用 finally 复位加载标志，并非 load 请求失败后自动尝试所有其他恢复方式。需要在 UI 和持久信息中诚实区别原会话恢复与新建会话。

取消会停止本地 turn 等待、取消待决 incoming requests，并通知外部 session/cancel；它是协议请求，不自动证明外部进程所有副作用已经停止。权限协调优先检查 manual 标志，即使 Full 也不自动批准问题和警告；AcceptEdits 只自动选择 read/search/edit/move/think，DontAsk 尝试选择拒绝选项。上述策略依赖外部 Agent 报告的 tool kind，不能当作内部风险分类的等价物。

测试证据：[AcpRuntimeAndPermissionTests](../../借鉴/Octopus/tests/Octopus.Acp.Tests/AcpRuntimeAndPermissionTests.cs) 断言 manual 覆盖 Full、AcceptEdits 不放行 execute，并用匿名管道模拟 initialize/new/stream/permission/elicitation。这是协议与协调器测试，不是真实外部 Agent 登录、版本兼容和停止行为验收。

本地建议：外部 ACP 若进入本系统，应在既有 Harness/运行事实之上有显式外部执行适配，并记录外部 session 身份和能力；统一路由审批，但保留“宿主实际控制到哪一层”的区别。禁止借外部协议另建独立取消中心和运行账本。

### 2.4 SignalHub / Tracker / Handoff：观测、推断和恢复必须分清

入口：[SignalHub](../../借鉴/Octopus/src/Octopus.Agents/Signals/SignalHub.cs)、[SubagentTracker](../../借鉴/Octopus/src/Octopus.Agents/Subagents/SubagentTracker.cs)、[HandoffSessionConverter](../../借鉴/Octopus/src/Octopus.Agents/Sessions/HandoffSessionConverter.cs)。

源码事实：SignalHub 使用本机 socket 或 Windows named pipe，加随机 token 校验，只接受定义声明的 channel，最近信号按 agent/channel/item 缓存。它是本机运行观测入口，不是所有外部 Agent 都提供同样精度的通用事件账本；此 token 机制也不应与项目的远程密码协议混为一谈。

SubagentTracker 根据 Claude 的 launch/start/stop/failure hooks 及 transcript 维护 UI 视图，容忍 start 超过 launch 等乱序；父 turn 结束可把未报完成的前台子任务推断为 Interrupted，迟到 stop 还可以更正为 Done，后台任务则允许跨 turn。这一 Interrupted 属于观测推断，不能拿来替代本系统权威终态。compact 的 session-start 不会被误判为全部工作重启。

Handoff 生成目标、文件清单、近期对话、最后状态和可选工具输出；长记录可写 Markdown 文件，CLI prompt 放精简内容与文件指针，文件采用临时文件再 move。MaxPromptLength=12000 是该实现的字符预算，不是全部 Windows/shell/CLI 组合的安全长度证明；tool output 本身也有截断。Handoff 不携带精确运行栈、审批租约或可继续执行的工具状态。

测试证据：[SubagentTrackerTests](../../借鉴/Octopus/tests/Octopus.Agents.Tests/SubagentTrackerTests.cs) 覆盖 start 先到、重复 stop、前台推断中断后真实完成；[SignalHubTests](../../借鉴/Octopus/tests/Octopus.Agents.Tests/SignalHubTests.cs) 检查私有 socket、坏 token/未声明 channel 等丢弃，部分测试明确跳过 Windows；[HandoffSessionConverterTests](../../借鉴/Octopus/tests/Octopus.Agents.Tests/HandoffSessionConverterTests.cs) 覆盖大记录 prompt 限长和 note、未答用户输入、flag/slash 前缀。

本地建议：展示外部 Agent 状态时标明“外部信号 / 推断 / 已断开”，不要伪装成 AgentKernel 的执行真相。通用文本交接可作为跨 Agent 可读上下文，保持与本系统 run_events 重放和会话恢复不同的名称、字段与验收标准。

### 2.5 WorkspaceManager：对账值得复用，清理决定必须临执行复查

入口：[WorkspaceManager](../../借鉴/Octopus/src/Octopus.App/Services/Workspaces/WorkspaceManager.cs)、[WorkspaceCleanupService](../../借鉴/Octopus/src/Octopus.App/Services/Workspaces/WorkspaceCleanupService.cs)、[IHostWorkspace](../../借鉴/Octopus/src/Octopus.Remote.Host/IHostWorkspace.cs)。

源码事实：Manager 用真实 git worktree 列表与已记录工作区对账，更新外部改名的分支、吸收受管目录下未登记 worktree、清理已消失的目录记录。创建、移除与分支删除经工作区/Git 服务，UI 流程和无需提示的内部操作分开。

自动清理先评估合并/未改动/不活跃条件与保护项，临移除再查最新 workspace 和重新 Evaluate，而不是直接执行扫描时的候选结果。保护包括 pinned、活动终端/Agent、未保存编辑、未提交与未推送内容；Git 状态不可获取也影响保护判断。手动强制操作和自动清理的授权路径不同，不能统称“有保护就永远不可删除”。

IHostWorkspace 提供远程项目/item/workspace/终端/文件/Git 领域入口，由宿主适配自己的状态线程；这让远端无需复制本机界面流程。文件路径限制、浏览目录和创建项目属于不同能力，不能只凭接口上的注释确认所有远端操作都被相同根目录约束。

测试证据：[WorkspaceCleanupTests](../../借鉴/Octopus/tests/Octopus.App.Tests/WorkspaceCleanupTests.cs) 在 Inspect 后创建未提交文件，再执行非强制 CleanSelected，断言 removed=0、skipped=1 且目录和记录保留。该用例名称提到 unsaved work，实际这里安排的是磁盘上的未提交文件，不能写成“本轮证明了编辑器内存未保存竞态”。

本系统已有子代理 worktree 与工作区能力。可借鉴手动工作区列表对账、删除前动态复核和跨入口共用操作；不能再做一套与子代理 worktree、终端资源租约互不知晓的清理器。本轮没有执行任何实际清理、创建或删除操作。

### 2.6 插件：实际路径授权和引擎预算分开治理

入口：[PluginAccessPolicy](../../借鉴/Octopus/src/Octopus.Plugins/Security/PluginAccessPolicy.cs)、[JauntPluginRuntime](../../借鉴/Octopus/src/Octopus.Plugins.Jaunt/JauntPluginRuntime.cs)。

源码事实：文件策略先拒绝非法路径，规范化并解析真实路径；新路径通过最深已存在祖先解析链接；再检查凭据、其他插件、系统目录等不可覆盖保护，之后按真实根、读写 grant 和 include/exclude 决定是否允许。project scope 排除 .git，写入任何 .git 被拒绝。操作应使用检查返回的 RealPath，不能查过 A 后重新按原字符串去访问 B。

Jaunt 宿主显式绑定 API，配置执行时间、栈深、pending jobs、输出、模块、字符串等限制；mailbox 超阈值会把插件视为无响应，日志也有限额。默认 Hardened，但 UnsafeEval 选项可改 Standard；MaxTrackedBytes 在该配置里明确未设置，所以不能表述成“已经有严格总内存限额”。这些是进程内宿主和引擎约束，不是 OS 隔离。

路径策略源码主动说明了残余风险：检查后其他进程仍可能替换路径组件为链接，当前方案接受该时间窗口；RealPath 检查不能宣传为完全消除 TOCTOU。递归操作还必须逐对象应用权限，不能只给父目录一次批准。

测试证据：[AccessPolicyTests](../../借鉴/Octopus/tests/Octopus.Plugins.Tests/Security/AccessPolicyTests.cs) 覆盖 scope、保护和特殊路径；[FsModuleTests](../../借鉴/Octopus/tests/Octopus.Plugins.Jaunt.Tests/FsModuleTests.cs) 使用真实引擎、策略和临时文件，断言 scope 外拒绝并安排符号链接逃逸；[RuntimeTests](../../借鉴/Octopus/tests/Octopus.Plugins.Jaunt.Tests/RuntimeTests.cs) 覆盖无限 handler 故障/重启阈值、eval 配置、未声明或未授权宿主调用拒绝。存在这些测试不表示当前 Windows 环境已执行通过。

本地建议：借鉴 grant → 调用时授权 → 真实资源 → 审计的链路，明确脚本资源预算；依旧复用本系统工具/插件权限和 SandboxBackend。禁止把 JsProfile、文件 scope 或 MCP server 自述权限包装成实际 OS 沙箱。

## 3. 阅读后如何转化为本系统工作

### 3.1 本轮新增或收紧的判断

| 主题 | 深入后的结论 | 对采纳的影响 |
| --- | --- | --- |
| 幂等 | 固定 local/远端指纹作用域；GetOrAdd 工厂内启动执行有并发风险；缓存上限是扫描目标 | 学方法表和用例设计，先证明并发与持久回执，再谈 exactly-once |
| settled | 消息提交、Run 记录、锁释放和对外通知不同；RecordRun 失败仍放行收尾 | 不能直接把 settled 解释为事务成功 |
| 子代理 | 快完成 patch 可在内存待补；injecting 不能作为持久送达成功 | 拆分状态有价值，崩溃一致性需要本系统原账本补强 |
| 客户端快照 | Run 镜像可以重建，但会话插入副作用只执行未见事件 | 既测状态不回退，也测历史不复活 |
| 终端快照 | Native 与 VT 的屏幕恢复能力有差别；位置包含结构事件 | 明确格式能力，不笼统承诺无损恢复 |
| worktree 清理 | 检查候选后临执行复查；实际测试安排要区别未保存编辑与未提交文件 | 不把 UI 预览时的保护结果当永久授权 |
| 扩展与插件 | 失败默认值逐点不同；Hardened 可配置降级；引擎总内存限制未在该配置中开启 | 描述实际保障边界，避免安全承诺超过实现 |

### 3.2 建议按这 5 个小任务推进

以下均为**本地设计建议**，尚未实施；不是确认本系统已有缺陷。每项先查已有测试和实现，复用能覆盖的夹具，只补真实缺口。

| 优先级 | 最小可评审产物 | 复用的现有边界 | 验收重点 |
| --- | --- | --- | --- |
| P1 | 运行契约矩阵及有缺口的取消/迟到写入夹具 | AgentKernel、RunStore、RunCoordinator、已有中断测试 | 真实完成结果不被覆盖、调用结果配对、终态唯一、旧驱动不能再提交 |
| P1 | 从现有前端归并中抽出的纯函数与交错事件测试 | App.tsx、已有 replay 与前端测试 | 旧快照不复活工具/回复，编辑截断保持，断线 unknown，恢复能收敛 |
| P2 | Hook/Decorator/Continuation 的组合与失败策略表 | 既有 HookRegistry 和 ToolPipeline | 修改后参数与权限重校验、拒绝优先级不变、观察者不能改变执行 |
| P2 | 针对需要回传子任务的投递状态方案及崩溃夹具 | TaskTool、SubagentRunStore、RunStore、原内部输入路径 | 子先完成、父后提交，重复通知，报告入队后重启，用户取消不唤醒，fork 语义保留 |
| P2 | 事件/终端消费者的附着、溢出与代次契约 | durable run_events、Tauri/SDK stream、terminal lease、SSH lease | 先持久化再投影，快照实时无缝衔接，结构事件可恢复，旧代输入拒绝 |

已有测试基线也需要计入：本系统 [loop_engine](../../crates/deepagent-runtime/src/loop_engine.rs) 已有 `cancellation_before_tool_dispatch_persists_a_paired_result` 等取消配对用例；[chat_interrupt_usage_tests](../../crates/deepagent-app-core/src/call_usage/chat_interrupt_usage_tests.rs) 使用真实 Kernel、工具副作用与原账本；[check-run-replay](../../apps/desktop/scripts/check-run-replay.test.cjs) 已从生产函数验证文本、reasoning、工具重放。不能把上表理解为从零补这些能力，也不能仅因存在这些用例就断言已覆盖 NextCoWork 所有交错场景。

外部 CLI/ACP 目录、独立进程守护、手动 worktree 面板属于按产品需求选择的后续方向。本轮没有证据要求为学习参考项目就引入新的运行进程、协议入口或 UI。

### 3.3 幂等并发探针的复现方式与边界

本轮在 PowerShell `7.6.9` 中通过 `Add-Type -TypeDefinition` 编译以下独立 C# 片段，再调用 `[NcwFactoryProbe]::Run()`。Barrier 让两个 valueFactory 在任一项写入字典之前同时进入；它不依赖模型、网络或项目数据。

```csharp
using System;
using System.Collections.Concurrent;
using System.Threading;
public static class NcwFactoryProbe {
  public static string Run() {
    var map = new ConcurrentDictionary<string, int>();
    using (var barrier = new Barrier(2)) {
      int factories = 0, effects = 0, a = 0, b = 0, timedOut = 0;
      Func<string, int> factory = key => {
        Interlocked.Increment(ref factories);
        if (!barrier.SignalAndWait(TimeSpan.FromSeconds(5)))
          Interlocked.Exchange(ref timedOut, 1);
        return Interlocked.Increment(ref effects);
      };
      var t1 = new Thread(() => { a = map.GetOrAdd("same", factory); });
      var t2 = new Thread(() => { b = map.GetOrAdd("same", factory); });
      t1.Start(); t2.Start(); t1.Join(); t2.Join();
      return string.Format(
        "factories={0}; sideEffects={1}; entries={2}; sameResult={3}; timedOut={4}; runtime={5}",
        factories, effects, map.Count, a == b, timedOut, Environment.Version);
    }
  }
}
```

实际输出：

```text
factories=2; sideEffects=2; entries=1; sameResult=True; timedOut=0; runtime=10.0.14
```

探针证明“只存入一个 value”不能推出“工厂里的副作用只运行一次”。结合 ServerSession 的并发派发和 Router 的工厂实现，可以确定它是值得补真实回归的设计风险；本文未修改参考项目，也未在 .NET 11 上运行 Router、重现具体业务重复删除或发起重复 Run。修复方案应确保只有胜出项才能启动执行，而不只是共享结果 Task；是否需要持久幂等则由业务恢复契约另行决定。

## 4. 本轮验证与局限

- 已按总览第 7 节顺序阅读 10 组 NextCoWork 和 6 组 Octopus 入口及关键调用方，阅读取消、收尾、队列、回执、Reducer、协议、压缩、sidecar、终端、权限及清理的测试源码。
- 已回查 DeepAgent Studio 的生产 AgentKernel 装配、RunStore、工具取消路径、Hook 优先级、前端 replay、子代理 fork、SSH 和终端租约；没有把已有能力重新列成缺失。
- 已核对根规则、Cargo.toml、rustfmt.toml、desktop package.json、CI，以及两参考项目的 global.json。本轮只改本文和总览文档。
- 已查证 GetOrAdd 的微软官方说明，并实际运行第 3.3 节的独立宿主 .NET 并发探针，输出如上。
- 本地文档检查通过：两份报告共 140 个 Markdown 链接可定位，1 个跨文档标题锚点可解析；16 个代码围栏标记配对、14 张表格列数一致。链接与结构检查只证明可定位和格式一致，关键判断另外回读生产函数及测试断言。
- 已检查工作区与两个参考仓库状态，以及 Git diff 的内容和空白错误；提交仅使用两份文档的显式路径，保留用户原有无关未跟踪项。两个参考仓库源码未修改。

未执行两参考项目的 .NET 11 build/test、真实 ACP/模型调用、桌面启动、SSH/远程/Windows 分发验收、安全审计和性能测试。本轮 `Get-Command dotnet` 未在 PATH 找到 SDK 命令，两项目 global.json 均指定 `11.0.100`；宿主 PowerShell 能编译小片段不代表具备项目目标 SDK。因此本文没有将测试源码断言写成“本轮测试通过”，也未安装 SDK/依赖。本系统产品代码未变，不运行与文档无关的 Rust workspace 或前端全量构建。
