# P5：SDK 测试注入点迁移与采集边界核验

## 范围

按用户三个批注分别推进：迁移旧 SDK 测试夹具；查官方文档并验证沙箱 / SSH 输出采集；确认 hook 取消失败根因。独立无限画布、原用户 WIP、生产超时、权限和 SDK 编解码策略不改。没有恢复手写 Transport fallback。

## hook 取消测试的根因

首次 SDK 夹具迁移时，HTTP body 的 tail 被预读不代表业务 observer 已消费 usage；夹具已使用 SDK 已有的 16 事件有界队列施加背压。该实现只属于受固定 SDK 版本约束的测试生产方，不参与生产解析。

之后仍有“单独通过、整组超时”。实际临时插桩沿 `execute_agent` 记录数据库、会话、ModelAgent 准备和 SDK 请求边界，观察到：

- Prompt hook 到 usage 同步点约 7–19ms。
- 并发回归中，Agent hook 的 `Database::open_in_memory` 准备约 2,495–4,861ms；一次数据库准备 2,889ms 后，原取消测试在约 2,982ms 报外层 2 秒 timeout，此时 SDK 请求计数仍为 0。
- 该测试要求“先收到 1,000 tokens usage，再取消”，但其 2 秒外层时钟同时包含隔离数据库建库 / migration，不能保证前置条件成立。另一个 1 秒 hook timeout 也可能先于 provider usage，故得到 0 tokens 不足以证明取消丢账。

修复限定在测试：使用 Tokio 暂停时钟；准备期间保持 runtime runnable，避免外部准备尚未结束时自动推进虚拟时钟；usage 被消费后再取消或显式推进 1 秒。保留原 2 秒 / 3 秒断言预算、1 秒 hook 超时、1,000 tokens 和物理请求数断言。准备阶段另有 10 秒墙钟 watchdog，避免损坏夹具永久占用暂停时钟。生产 hook 的建库与超时语义没有更改，临时插桩已移除。

初次修正后的计费整组：**38 通过、0 失败**，42.22 秒；Agent 的 usage 同步点墙钟耗时 2,154ms，虚拟时钟测试仍验证取消后的计费与终态。日志 `target/p5-hook-clock-regression.log`。最终全库结果另行记录，不以专项代替全库。

## SDK 夹具迁移

新增或改用的测试注入点统一复用 `deepagent-models/tests/support/sdk_capture.rs`，由真实 SDK 构造 HTTP 请求、解析类型和 SSE；旧 `stream` 入口明确拒绝。

- cron delivery / shutdown：请求数在 SDK HTTP 层记录，取消验证请求 future 的释放；刷新 / 冷启动进程测试的模型发现也经 SDK GET。
- 子代理：恢复、文件工作区、搜索能力、模态、tokenizer 与截止时间夹具保留原业务断言；共享状态以 Arc 交给 SDK HTTP future。
- MCP 集成：取消、目录变更、发现恢复、hook 取消、决策长度、初始化、图片、工具名称与不确定副作用结果均迁移到 SDK HTTP。
- 附带发现的同类旧夹具：项目权限 / trust、hook 策略、只读生命周期、异步知识捕获也使用相同 seam。

对旧“发出 completed 后继续挂起”的夹具，不机械复制：SDK 已接受 completed 就应结束。取消场景在 terminal 前保持流挂起；失败携带合法 failed terminal 或 HTTP 错误。

cron 的非合作关闭测试与模型取消分开：SDK 请求本身会配合取消；非合作 worker 通过真实 admission / OwnedRuns 边界延迟终态写入，仍验证 10 秒关闭预算、未完成状态、不能伪造终态及释放后的单一持久终态。其他 cron 端到端测试继续验证真实调度 / kernel / SDK 取消链。

私有 hook 的“解析后、执行前取消”改在已有 `HookPoint::BeforeToolUse` 同步，使用 SDK 已解析的工具参数，不再把 HTTP body 预读当成解析完成。工具等待取消与正常完成保留各自控制组。暂停时钟仅覆盖真实准备阶段；到达解析 / 工具等待边界后释放，取消与后续完成仍受原 3 秒虚拟时间上限约束。共享测试时钟 helper 在释放时等待 JoinHandle，watchdog panic 必须让测试失败，不能成为后台未观察错误。

### 失败来源分类

- **旧错误正文断言**：`chat_service::tests::audit_provider_error_dispatches_stop_failure_hook` 单独复现。实际返回 `invalid_request_error` 与 `Responses stream failed`。`deepagent-models/src/stream.rs::stream_error` 明确不保留不可信供应商正文；模型层 `audit_failed_responses_terminal_emits_included_usage` 已断言这一契约。`KernelTerminal::into_completion_result` 将终态原因转为 display error，上层不能直接匹配 Provider variant。上层测试同步断言完整脱敏错误文本、原文不泄漏、结构化 StopFailure payload 及唯一终态；没有恢复原文传输，也没有改成只检查 is_err。
- **并发下的等待上限**：子代理截止时间两项单独通过，分别约 5.22 秒 / 7.41 秒；会话记忆取消约 0.60 秒、本地 PTY 通知约 0.22 秒。仅能确认“全库并发失败、隔离通过”，不能由此推断都与 hook 建库具有相同根因。对应生产代码和断言不改。
- **MCP 发布竞争**：两项 H-219 测试在禁用后立即 admission，仍取到原 ready schema。`set_enabled` 先写配置；`start_preparation` 将配置读取和撤回旧快照放到后台，`ready_runtime_snapshot` 读取已发布版本。该失败与模型 SDK 编解码无关。保留原“下一次 admission 不应带已禁用服务”的失败断言，未加 sleep / 放宽预期掩盖窗口。
- **真实构建控制组**：`discovered_real_build_completes_after_release` 单独也未创建 build-started，约 5.33 秒失败。终态诊断确认 Kernel 成功返回但未触发构建。沿 `verify_after_completion` 查到 `plan.select_steps`，本项目的 `select_changed_steps` 只为 `.rs` / Cargo 清单选择 Cargo；原 fixture 只修改 `answer.txt`，故按现有规则正确选择空步骤。测试改为修改真实 `src/lib.rs` 并断言 Modified，仍使用原 discovered plan / SystemCommandRunner、4 秒就绪上限及释放后副作用和唯一终态断言。不改生产选择策略。

迁移范围不是“整仓所有 Transport 均已清零”。其他独立集成目标（例如 `kernel_v2_e2e`、`harness_registry_run`、workflow audit）的剩余自定义夹具仍需逐一迁移；其中仅用于断言“不应请求模型”的 trap 不应机械改成成功响应。本轮未改已有用户 WIP 的 `kernel_v2_e2e.rs`。

## 官方依据与采集实验

已直接获取并阅读下列一手文档。浏览工具两次返回上游 503，随后用只读 HTTP 获取原站页面，均 HTTP 200；页面副本只保留在 `target/p5-official-*.html`，不入 Git。

| 来源 | 可核实能力及本轮使用方式 |
| --- | --- |
| [微软 Windows Sandbox 配置](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/windows-sandbox-configure-using-wsb-file) | `MappedFolders`、`ReadOnly`、`LogonCommand`、`MemoryInMB`；虚拟机内存配置不能替代本应用宿主读取输出的边界 |
| [Sandboxie Start.exe](https://sandboxie-plus.com/sandboxie/start/) | `/wait` 等待程序结束并返回退出状态；`/hide_window` 隐藏程序窗口；未将启动参数解释为 stdout 宿主采集上限 |
| [russh 0.65.2 Channel](https://docs.rs/russh/0.65.2/russh/struct.Channel.html) | `exec` / `wait` 及 ChannelMsg 数据流；在真实回环连接中验证宿主累积结果 |
| [Tokio test](https://docs.rs/tokio/latest/tokio/attr.test.html) | `start_paused` 与 `test-util`；用于独立控制本轮取消 / 超时测试时钟 |

三条新增实验是**当前实现的特征基线**，不是宣称内存已修复：

| 收集路径 | 实验 | 实际观察 |
| --- | --- | --- |
| Sandboxie `read_capture_text` | 临时文件分别写 UTF-8、带 BOM 的 UTF-16LE，通过正式 collector 回读 | 两种编码都完整返回 2,097,160 bytes，`bounded_64k=false` |
| Windows Sandbox 宿主 collector | 将既有读取块原样提取为私有函数；对临时 stdout / stderr / exit 文件回读，未启动 VM | 完整返回 2,097,160 bytes，stderr / exit code 保持，`bounded_64k=false` |
| SSH `ProtocolClient::execute` | 真实 russh 回环 server 发送 2 MiB stdout，走正式 SshService、认证和 channel 收集；无用户远端写入 | 完整返回 2,097,160 bytes，stderr / exit code 保持，`bounded_64k=false`；native transport 6/6 通过，0.16 秒 |

这些结果与 owning source 一致：沙箱读取整文件；SSH 将每个 Data / ExtendedData 追加到 Vec。证明现有返回面随输出增长，并不等于测量了进程峰值 RSS。没有用耗尽机器内存的方式测试，也没有丢弃原文伪造“有界”结果。

后续实现应复用既有暂存输出所有权与 artifact 发布 seam，并保留 UTF-16 解码、退出状态、取消 / 超时和完整原文；本轮按用户要求先查证和写验证测试，不扩大为沙箱 / SSH 架构重写。

## 验收记录

- `check -p deepagent-app-core --tests --offline -j 1 --config profile.dev.package.deepagent-app-core.debug=0`：扩大夹具批次检查通过（此前已补正一个测试缺失 Value import）；没有跳过集成目标编译。
- 首次 AppCore 全库回归：**1,802 通过、24 失败、44 原忽略**，348.07 秒；包含当时尚未修正的 hook 时钟失败和部分后续迁移。不可直接当作最终结果。
- 扩大批次后的 AppCore 全库：**1,817 通过、9 失败、44 原忽略**，349.42 秒；MCP：**37 通过、2 失败**，25.82 秒。此时尚未完成私有 hook 取消同步和上层脱敏断言更新，不能当作最终结果。
- 最新默认并发回归：AppCore **1,822 通过、4 失败、44 原忽略**，379.66 秒；MCP **29 通过、10 失败**，33.72 秒。hook 私有生命周期 3 项、计费取消和 timeout 均通过，没有 preparation watchdog panic。AppCore 剩余两项是上层错误 variant 断言 / `.txt` 构建 fixture（随后修正并专项复测），另两项为 session-memory / 子代理 deadline 等待超时。MCP 新增 8 项相对前轮的超时，另 2 项仍为 H-219 旧能力快照断言，原断言未放宽。
- MCP 使用相同二进制、`--test-threads=4` 复跑：**37 通过、2 失败**，51.81 秒；额外 8 项超时未复现，H-219 两项旧能力快照仍稳定失败。这个结果单独报告，不替换默认并发结果。
- 最后源码的专项验证：真实 Cargo 构建控制组 **1/1**，2.57 秒；call_usage **38/38**，43.04 秒；私有 hook 生命周期 **3/3**，1.87 秒。构建控制组确认释放前无终态，释放后 succeeded 且 terminal_count=1；hook 没有 watchdog panic。
- 上层 SDK 错误生命周期最终专项 **1/1**，9.17 秒，包含正常完成 / 重试恢复 / 最终失败三个场景。严格匹配最终 display error 及 StopFailure 中的 `origin/code/message/status`（流请求的 HTTP 状态为 200，失败来自 response.failed）；供应商原文不出现在 error / hook payload 中，唯一终态断言保留。日志 `target/p5-provider-hook-status-final.log`。
- SSH native transport：**6 通过、0 失败**，包括新采集实验。
- `cargo fmt --all -- --check`、`git diff --check` 通过；模型层脱敏错误契约单项通过，SSH native 最后复测 6/6（0.19 秒）。

采集基线已提交 `5a0635ae`（仅三条 collector 验证及 Windows Sandbox 私有读取 helper 提取）；SDK 测试迁移、hook 时钟和构建 fixture 修正提交 `fec24539`。未推送。

完整验收仍未通过：默认并发的 session-memory / 子代理 deadline 超时没有根因结论；MCP 两项禁用快照发布窗口仍保留失败断言；其他集成目标的旧注入点尚未迁移完。两个最后的夹具修正以专项结果交付，没有将其相加为“1,824 项全库通过”，也没有重跑完整 workspace、真实三协议全部矩阵或桌面实机，不据此宣称 P5 全部完成。测试日志、数据库副本、模型或工具原文、用户凭据均不提交；独立无限画布和原无关 WIP 保留。
