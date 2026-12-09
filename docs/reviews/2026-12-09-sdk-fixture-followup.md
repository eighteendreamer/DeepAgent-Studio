# P5 后续：旧 SDK 测试注入点迁移

范围限定为 Harness 的测试夹具，不修改生产协议、超时、权限或独立无限画布。

## 已完成的迁移

- `chat_service/session_end_tests.rs`：CountTransport 在 SDK HTTP executor 统计请求，复用现有成功响应夹具；旧 stream 入口直接拒绝。会话结束、fork、重开、取消等原断言保持不变。专项 **8 通过、0 失败**，3.92 秒。
- `call_usage/call_budget_tests.rs`：SummaryTransport 在 SDK HTTP 层产生合法 Responses 事件，SDK 完成请求构造与流解码。原来“先 completed 再返回 overflow”的夹具改为携带 usage 的 `response.failed` 终态；成功后不再伪造请求失败。保留原计费、预算阻止后续请求、溢出重试和物理请求数断言。

压缩计费迁移后的整个 `call_usage::tests::` 结果是 **37 通过、1 失败**，42.06 秒。两个此前失败的压缩计费用例均通过；失败的是下述取消用例，不能宣称计费整组全绿。命令使用 `node scripts/cargo-native.cjs test -p deepagent-app-core --lib --offline -j 1 --config profile.test.package.deepagent-app-core.debug=0 call_usage::tests::`。日志 `target/p5-call-usage-sdk-regression.log` 不提交。

## 尚未完成的 hook 迁移

`call_usage/hook_usage_boundary_tests.rs` 已在工作区迁移到 SDK HTTP seam，但不包含在本次已完成迁移提交中。首次专项 9/10 通过；取消断言曾观察到 0 而非 1,000 tokens。SDK 后台预读与业务消费之间存在时序差异，不能把 body tail 的观察直接等同于 usage 已被业务 observer 消费。

增加基于 SDK 有界事件队列的同步后，取消专项独立执行通过，但整组两次仍出现外层 2 秒 timeout（另一次 1 秒 hook timeout 的 usage 断言也失败，最新整组该项通过）。连续失败后停止调整等待和预读数量。下一步应定位实际卡在请求准备、事件消费还是取消交接，建立明确的业务观察边界；不提高生产超时，不放宽 1,000 tokens 或取消终态断言，不把该项记为完成。

## 其余门禁

本次夹具迁移前 AppCore 全库结果为 **1,758 通过、66 失败、44 原忽略**；其中 32 处错误直接显示 SDK runtime 缺失，其余包含等待边界、计费断言和构建测试等，需逐项定位。没有在这批迁移后重跑完整 workspace，因此不直接从旧全量失败数扣除专项通过数。

仍有 cron、子代理及多个集成目标的旧 Transport fixture；Session 并发锁根因、completion build 未到 started、Windows 符号链接权限及本地 WSL Bash 缺失仍待处理。Sandboxie、Windows Sandbox 和 SSH 底层输出采集尚未完成同等有界内存验收。未进行这批修改后的桌面实机交互或三协议真实 API 全矩阵。

全仓格式检查通过。保留原用户 WIP；不提交本机日志、数据库、凭据或完整模型内容。
