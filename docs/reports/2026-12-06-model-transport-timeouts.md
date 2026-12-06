# 模型传输对比与超时边界修正

## 范围

落实用户选择的两项：同一中转站两种协议的请求对比，以及响应头等待/流空闲超时治理。
不更改供应商、协议选择、模型、权限、界面或用户正在运行的会话，不重新发送测试题与历史内容。

## 已确认的失败与对比

会话 `ses_01a24afc28c673d39a0fcdd9ff49d48b` 的既有记录显示：第 16 轮模型请求
在前三次各约 60 秒的等待后失败，之前已经完成 15 轮响应。运行实际为 FullAccess/Direct。
这与沙箱执行无关；已完成的文件操作不会因模型请求失败自动回滚。

本机 Codex 配置选择 `api.layso.ai/v1` 的 Responses；DeepAgent 该次运行的快照选择
同站点 Chat Completions。相同站点不代表上游连接、排队和请求参数完全一致。

本次对照使用 Codex 当前凭据，在内存/子进程环境中传递，不打印或保存凭据。
未读取或对比 DeepAgent 凭据明文，不据此断言两个生产客户端使用同一账户或上游路由。
请求仅含合成短指令，模型均为 `gpt-6.1-sol`、high，输出上限 1024。

| 对照方式 | Responses | Chat Completions |
| --- | --- | --- |
| 合成短文本，HTTP 响应头等待 | 1953 ms | 1953 ms |
| 合成短计算，HTTP 响应头等待 | 3203 ms | 4328 ms |
| DeepAgent 原生适配器 thinking_high 验收，总时间 | 2033 ms，通过 | 3766 ms，通过 |

前两组合计 4 个请求返回 200 并正常结束，未返回所检查的 request-id/x-request-id 响应头。
后两项通过既有 `live_protocol_acceptance`、真实 ReqwestTransport 和两套生产 codec，
验证输出、usage 与 reasoning 参数映射。补充可选 `DEEPAGENT_ACCEPTANCE_MODEL`，避免
验收工具只能测固定旧模型。原有未设置该变量时的行为保持不变。

这是有限的即时样本，不能重现原先约 4 万 token 的上下文及当时的中转负载，
不能证明 Responses 永远更快，也不能认定 Chat Completions 导致原故障。未自动切换协议。

## 修正

复用 `ReqwestTransport`、`TransportTimeouts`、CoreError::Provider 与现有运行重试链。
不增加第二套客户端、重试器、设置页或协议 DTO。

- 响应头默认等待从 60 秒调整为 300 秒，使用既有的有限准备预算；实际预算取
  `min(first_byte, total)`。移除两个计时器争抢、导致超时阶段不明确的包裹方式。
- 流空闲默认从 45 秒调整为 300 秒，每次收到 HTTP body chunk 重置。
  这不是整条流或整个 agent 任务的最长时长；活跃流继续按既有取消机制结束。
- 保留 15 秒连接超时、GET 的 30 秒总上限，以及 Files API 既有的 60 秒响应头上限。
- 非成功响应的错误正文，仍受本次准备阶段剩余预算、单次读取空闲预算和大小上限约束。
  已知的 HTTP 状态、Retry-After 与请求编号不会因读取正文超时被压平成无结构字符串。
- 超时使用既有 Provider 错误携带阶段代码：`response_headers_timeout`、
  `stream_idle_timeout`、`response_body_timeout`、`response_body_idle_timeout`。
  消息注明预算毫秒值；响应头尚未收到时不编造状态码和请求编号。
- 响应头成功日志只记录协议类别、请求字节数、耗时、HTTP 状态及请求编号，
  不记录完整 URL、请求头、凭据、提示词或响应正文。
- 不增加原有模型重试次数，取消仍可打断等待。连续三次响应头超时的最坏等待会增长至
  约 15 分钟加既有退避，不能将它解释为保证任务必定完成。
- AppCore 集成回归暴露了终态旧问题：内核看到诊断文本中的 `budget` 就把请求超时
  记为本地 `budget_exceeded`。现以结构化 Provider 来源优先分类，保留明确的
  ContextOverflow → ContextExhausted，其余 Provider 失败为 Failed；本地任务/费用预算
  仍走既有明确终态路径和兼容规则。没有靠删除错误文字掩盖误分类。

依据：当前传输实现、SSE 生命周期测试、本地 Codex 参考源码
`借鉴/codex/codex-rs/model-provider-info/src/lib.rs` 的 300 秒流空闲默认值，
以及 `core/src/responses_retry.rs` 的有界分类重试。
响应头复用本项目既有 300 秒准备预算属于本地设计，并非声称 Codex 响应头默认也是 300 秒。

## 验证

输出位于 `D:/DeepAgent-TestTemp/model-transport/`，不提交日志或凭据。

- TDD：新增本地 HTTP 回归在改造前失败，实际错误为被压平的
  `Other("request failed: model first-byte timeout")`。
- `sse_lifecycle` 最终 9 项通过：两个协议、普通/可取消入口、头/流/错误正文超时、
  有请求编号时保留、无响应头时不编造、仅发一次请求、长活跃流、取消和 GET 上限。
- `reqwest_transport::` 最终 21 项通过，含 UTF-8、流输出和已有传输检查。
- models 库全量 284 项通过；之后新增诊断日志及错误正文元数据，以上最终专项重新通过。
- 两个原生适配器真实中转验收通过；另有 4 个合成原始 HTTP 对照请求完成。
- 定向 rustfmt 和 diff 检查通过。

- AppCore `audit_provider_retry` 与 `sse_framing`：最终源代码复测 2+3 项通过；验证限流、
  过载、三次尝试后失败、终态一次、usage 与数据库重开。
- `kernel::tests`：16 项通过，含本地任务 deadline、token budget、结构化上下文溢出、
  超时诊断中的 budget 不误记本地预算超限，以及事件持久化。
- `cargo clippy -p deepagent-models --features http --target x86_64-pc-windows-msvc --offline --lib -- -D warnings` 通过。
- 未运行未筛选的 workspace 全量测试或全仓 Clippy；不把专项通过声称为全仓通过。
未重新构建或重启用户桌面；正式运行需下一次编译启动后使用本轮改动。
