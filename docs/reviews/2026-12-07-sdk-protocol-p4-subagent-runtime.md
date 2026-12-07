# P4 SDK 迁移继续验收：子代理、运行时和会话宿主

日期：2026-12-07。接续 `2026-12-07-sdk-protocol-p4-lifecycle.md`。

## 范围

本轮迁移仍直接调用旧 `HttpTransport::stream` 的测试夹具，验证 SDK 路径上的
子代理隔离、重试、费用、取消、工具提交、事件顺序和宿主互斥。
正式模型实现、画布、用户凭据、权限、沙箱和数据库配置没有修改。
新增 SDK/HTTP 依赖只在 runtime 的 dev-dependencies 中使用。

本轮结果不能与前轮部分结果相加后当作完整 Workspace 验收。

## 查证与修改

1. 子代理 `AuditChildWriteTransport` 在 SDK HTTP 边界捕获真实序列化请求，
   使用完整 Responses 事件返回工具调用。保留只读拒绝、工具隐藏、工作树重绑定和
   非受限写入的原断言。旧 stream 直接 panic，不能通过旧入口兜底。
2. `golden_trace` 使用 SDK 事件流与真实等待响应头夹具。保留无缝 sequence、
   单终态、唯一 capability snapshot、取消延迟和 SQLite 投影确认。
   Responses codec 的 sampling 钩子已返回 None，因此删除唯一的旧模型采样事件预期。
3. `host_session_audit` 的跨进程文件屏障移到 SDK HTTP executor，仍通过 SDK 编解码。
   保留同会话唯一执行、不同会话并行、队列追随、失败/abort 释放及进程被杀后恢复断言。
4. runtime `AttemptTransport` 使用共享 SDK HTTP 夹具：错误响应头返回非 200 JSON，
   流中错误使用协议错误事件，EOF 实际结束 body，不直接注入 CoreError。
   先前 usage 后报错的尝试仍计费，503/429/529/上下文溢出保持各自类别及预算规则。
5. Messages 测试通过既有有限本机 HTTP 服务进入 Anthropic SDK，不把 OpenAI executor
   用于 Messages，也不增加生产兜底。共用 HTTP 夹具允许每次请求返回不同的合成事件。
6. 取消测试等到 Chat usage 已被应用消费后的流诊断事件再取消或 drop。
   HTTP body 已读不等于应用已消费；等待最终 Usage 事件又会与取消相互等待。
   保留原 2 秒/3 秒预算、单次请求、唯一费用与工具 abort 断言。
7. 更新旧规则预期：Responses 不再按模型名强制改变 top_p；显式 session 缓存键
   不再按域名省略；Chat 使用 SDK reasoning_effort，Messages adaptive 需要显式元数据。
   依据为现有 `protocol.rs`、`protocol/responses/request.rs`、`messages/request.rs`
   和 SDK 请求类型，不恢复已删除的供应商特判。
8. 两项 reasoning+tool 正例的 output_index、item_id 和终态 output 原本不一致。
   现在显式生成同一身份和顺序。保留生产身份校验；冲突反例仍要求不执行工具、
   不持久化工具结果，并断言当前规范错误码 `response_item_identity_conflict`。

## 实际验证

| 范围 | 本轮结果 |
| --- | --- |
| runtime lib：528 项逐例执行 | 525 通过、0 失败、3 原有忽略、0 超时 |
| runtime lib：最终同进程、2 测试线程 | 525 通过、0 失败、3 原有忽略，41.05 秒结束 |
| runtime 稳定性重复 | 取消/drop 20 次、退避中取消 20 次、工具提交门禁 10 次，50 次全部通过 |
| models lib 与全部 42 个集成目标 | 498 通过、0 失败、8 原有忽略；43 个目标均正常结束 |
| AppCore 子代理分组 | 最终新测试程序 22 个非忽略用例全部通过 |
| AppCore side_calls | 最终新测试程序 7 项通过，含真实超时结算、取消和 drop |
| golden_trace | 最终新测试程序 3 项通过 |
| host_session_audit | 最终新测试程序 5 项通过 |
| runtime 三协议 SDK 集成 | Chat 5、Messages 4、Responses 5，共 14 项通过 |

最终 AppCore 选定的 37 项全部通过，没有超时；其中两项原有子代理忽略用例未执行。

runtime 首轮为 516 通过、9 失败、3 忽略；修正夹具和旧合约预期后逐例完整复测。
中间有两项测试代码编译错误，修复后重新生成测试程序；编译失败没有计入用例通过。
重复稳定性执行不增加唯一用例数，原有忽略用例不算通过。

核心命令：

```text
cargo test -p deepagent-runtime --lib --offline --target x86_64-pc-windows-msvc --no-run --message-format=json -j 1
cargo test -p deepagent-models --lib --tests --features http --offline --target x86_64-pc-windows-msvc --no-run --message-format=json -j 1
cargo test -p deepagent-app-core --lib --test golden_trace --test host_session_audit --features runtimes,keychain,web --offline --target x86_64-pc-windows-msvc --config profile.test.package.deepagent-app-core.debug=0 --no-run --message-format=json -j 1
cargo test -p deepagent-runtime --test chat_sdk --test messages_sdk --test responses_sdk --offline --target x86_64-pc-windows-msvc -j 1 -- --test-threads=2
cargo test -p deepagent-runtime --lib --offline --target x86_64-pc-windows-msvc -j 1 -- --test-threads=2
```

从 Cargo JSON 找出本次真实 executable，runtime 逐例限时 30 秒、两个执行进程；
models 每目标限时 120 秒；AppCore 选定用例逐例限时 40 秒。超时会记录并结束测试进程树。
全部重型编译串行 `-j 1`；AppCore debug=0 仅是临时命令行验收参数。
临时文件、编译输出及日志在 D 盘，不提交本机日志或合成请求内容。

## 未通过的门禁及边界

- `cargo fmt --all -- --check` 仍失败：vendor/eventsource-stream 与 async-openai 格式差异、
  persistence 既有格式差异，以及 Anthropic SDK snapshot 缺少被模块引用的
  `tests/support/child_env.rs`。没有为使检查通过改写 SDK snapshot。
- `cargo clippy -p deepagent-runtime --all-targets --offline --target x86_64-pc-windows-msvc -j 1 -- -D warnings`
  被既有 `loop_engine.rs:55` 的 `VerificationPlan.select_steps` type_complexity 阻塞。
- 工作副本中本轮修改文件的 rustfmt 检查、暂存 diff 空白检查通过；未纳入其他已有改动。
- 未重跑完整 Workspace、真实付费 API、前端和桌面实机。其他 AppCore/CLI 等旧测试夹具
  尚未在本轮完整验收；本轮专项通过不代表全系统验收通过。

证据目录：`D:/DeepAgent-TestTemp/sdk-p4-subagent-golden/`。
首轮、修正轮、最终轮保留独立日志；逐例 runtime 记录在 `runtime-green/`，
最终同进程完整回归在 `runtime-combined.log`，AppCore 最终结果在 `appcore-green/`。
