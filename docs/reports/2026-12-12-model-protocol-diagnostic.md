# 大模型协议接入诊断报告

日期为 2026-12-12。本文记录使用系统本机模型配置进行的低负载连通性测试、Rust SDK 与 Rust 原始 HTTP 对照，以及思考强度显示链路核对。本轮只诊断，没有修改生产代码。

## 测试方式

- 测试通过 `deepagent-app-core` 中已有的 `model_sdk_p1` Rust SDK 检查器读取配置副本和系统密钥库。检查器把数据库复制到临时目录，不把密钥写入参数、输出或文件。
- 原始 HTTP 对照使用临时 Rust 示例，通过同一配置副本和密钥库向相同 provider/model 发送短文本、最多 256 token 的请求。只输出状态码、模型 ID、SSE 结构摘要和耗时，不输出密钥、请求正文或模型回复。
- 模型发现列表只代表 provider 返回了模型元数据，不代表该模型能完成生成请求。
- 测试期间各请求独立发送。SDK 与原始 HTTP 使用相同模型和等价的短文本任务，但不是同一条物理请求，也没有做到请求正文逐字节相同，因此响应差异能定位方向，不能证明上游对两条请求返回了完全相同的字节流。

## 实测结果

| 协议 | Provider 配置 | 模型 | Rust SDK | Rust 原始 HTTP | 判断 |
|---|---|---|---|---|---|
| Messages | Messages 配置，`api.layso.ai/v1` | `deepseek-v4.1-flash-1017` | HTTP 200，23 个 SDK 事件，收到 `message_stop`，测试标记通过，首事件约 4.0 秒 | HTTP 200，17 个 SSE JSON 帧，收到 `message_stop` | Messages SDK、认证和该网关路由可用 |
| Messages | 同一 Messages 配置 | `claude-fable-5` | HTTP 503，`model_not_found` | HTTP 503，`model_not_found` | Claude 别名由上游拒绝，现有证据指向模型路由或别名配置 |
| Messages | 同一 Messages 配置 | `claude-sonnet-4-5` | HTTP 503，`model_not_found` | 未单独发送 | SDK 返回的是 provider 状态，尚无原始 HTTP 对照 |
| Chat Completions | Chat 配置，`api.layso.ai/v1` | `gpt-6.1-sol` | HTTP 200 后报 `response_stream_incomplete`，SDK 认为流在 `[DONE]` 前结束，两次复现 | HTTP 200，7 个 JSON 帧、包含完成原因的帧、并检测到 `[DONE]` | Chat SDK/流读取路径和网关实际返回存在差异，是 SDK 接入问题的强信号，尚未逐字节捕获 SDK 响应体以排除上游响应差异 |
| Chat Completions | 同一 Chat 配置 | `claude-fable-5` | HTTP 503，`model_not_found` | HTTP 503，`model_not_found` | Claude 别名同样未被该 Chat 路由接受 |
| Responses | Responses 配置，`api.deepseek.com` | `gpt-6.1-sol` | HTTP 401，`authentication_error` | HTTP 401，`authentication_error` | 两种 Rust 请求都被拒绝认证，尚不能判定是密钥错误、账号不匹配或 provider/model URL 配错 |
| Responses | DeepSeek 官方 provider | `deepseek-flash` | 未发送，系统密钥库中没有该 provider 对应的已保存 API key | 未发送 | 当前无法用该官方配置验证 Responses 正常路径 |

测试时的模型选择指向 Messages 配置下的 `claude-fable-5`。测试开始时 Chat、Messages 和 Responses provider 均已启用且密钥记录存在。诊断结束时再次读取配置库，发现这三个 provider 已显示为禁用，DeepSeek 和 Layso 显示为启用。检查器只读打开实时库并使用临时副本，未修改 provider 状态。禁用状态变化的来源无法从本轮诊断确认，因此之后没有继续向这些已禁用路由发送请求。

## 后续补测：目录拉取与生成不是同一项检查

按用户补充重新读取配置后，三个 DeepSeek 协议路由均已配置。随后对当前启用的 Layso Responses 配置执行只读目录拉取，接口返回 155 个模型，Claude、GPT、MiniMax、Qwen、GLM、Gemini、Kimi、Grok 与 DeepSeek 均有条目。该目录请求成功说明 `GET /models` 认证、传输和目录结构解析成功，不能证明每个列出的模型路由都能生成。

用 `model_sdk_p1 --responses-production` 走运行时同一套 Responses 协议路径，向 Layso 下当前已启用的 14 个模型发送简短的合成文本请求，结果如下：

| 家族 / 模型 | 结果 | 响应耗时 | 分类 |
|---|---|---:|---|
| Claude Fable 5.2 | 完成，测试标记通过 | 5.5 秒 | 成功 |
| Claude Haiku 5.5 | 完成，测试标记通过 | 5.5 秒 | 成功 |
| Claude Opus 5 | 完成，测试标记通过 | 5.7 秒 | 成功 |
| Claude Opus 5.5 | 完成，测试标记通过 | 4.5 秒 | 成功 |
| DeepSeek V4.1 Flash | 完成，测试标记通过 | 4.9 秒 | 成功 |
| Gemini 3 Flash Preview | 完成，测试标记通过 | 3.6 秒 | 成功 |
| GPT 6 Luna | 完成，测试标记通过 | 5.0 秒 | 成功 |
| GPT 6.2 Sol | 完成，测试标记通过 | 2.4 秒 | 成功 |
| Kimi K3.1 Pro | 完成，测试标记通过 | 5.3 秒 | 成功 |
| Qwen 4 Max | 完成，测试标记通过 | 3.9 秒 | 成功 |
| Doubao Seedream 5 Pro | HTTP 404 `upstream_error`，正文分类为 overloaded | 2.1 秒 | 上游渠道错误，状态与文字不一致 |
| Grok 4.7 | HTTP 502 `upstream_error` | 4.0 秒 | 上游错误 |
| MiniMax M3.1 Flash | HTTP 503 `routing_model_recovering` | 2.3 秒 | 上游路由恢复中 |
| GLM 5.3 Flash | HTTP 200 后出现 `response_item_identity_conflict` | 5.4 秒 | 本地 Responses 事件身份检查拒绝流 |

本矩阵只覆盖启用模型，不代表相同家族的所有目录条目都可用。请求发送期间 provider 启用状态又发生变化，矩阵结束后 Layso 显示为禁用；状态变化并非这些只读检查器写入，具体来源无法确认。没有为绕开该状态继续发请求。

此外，早先 Chat GPT-6.1-sol 的结果针对 Layso Chat 配置。原始 HTTP 得到完整 Chat SSE，SDK 则报告缺少 `[DONE]`。本次补测用的是 Layso Responses 配置和实际 Responses 请求路径，不能将其结果混作 Chat 协议结论。

## 按协议并发测试已启用模型

2026-12-12 后续按用户要求，对三个协议分批执行并发测试。测试程序从实时数据库只读复制配置快照，在每个隔离副本中选择对应模型，通过 `SettingsService`、`build_chat_model_client` 和 `ModelClient::stream_response` 发出短的 user message。该路径包含 Harness 路由解析、协议 codec、Rust SDK、流解析和完成状态检查。每个协议批次并发度为 5，批次之间顺序执行。提示要求只输出固定短标记，请求最大输出 128 tokens。测试报告只记录模型 ID、结构化错误码、状态、时间和安全 receipt，不记录 API key 或回复正文。

测试目标为测试开始时已启用 provider 下已启用模型；同一模型在不同 provider 路由下分别计数。

| 协议 | 请求数 | 成功 | 失败 | 主要失败 |
|---|---:|---:|---:|---|
| Messages | 22 | 15 | 7 | 4 个 `503 model_not_found`，1 个 `404 model_not_found`，2 个 `404 not_found_error` |
| Chat Completions | 58 | 26 | 32 | 7 个 `malformed_chat_stream`，4 个 `sdk_decode_error`，1 个响应长度结束，14 个模型/路由未找到，4 个上游错误，2 个 `routing_model_recovering` |
| Responses | 47 | 1 | 46 | 45 个 `401 authentication_error`，1 个 `550` 无错误码 |

Messages 成功项覆盖 11 个 Claude 模型 ID 和 4 个 DeepSeek 模型 ID。失败集中在 Claude Fable 5、Fable 5.1、Opus 4.5、Opus 4.8、Sonnet 4.5，以及 DeepSeek Flash 0731 和 Pro 0813 这些别名。相同 Messages provider 下其他多个 Claude、DeepSeek 别名成功，说明是具体模型别名/路由可用性差异。

Chat 成功项包括 DeepSeek、Claude、GLM、GPT 和 Qwen 模型。失败由多类原因构成：7 个 HTTP 200 流触发 `malformed_chat_stream`，其中 6 个 Gemini 别名、1 个 Claude Haiku 4.5；4 个 HTTP 200 响应触发 SDK 解码错误，包含 GLM 5.3 Flash、Kimi K3 和 K3.1 Pro、Qwen3.8 Max；另 20 个是 provider `model_not_found`、`not_found_error`、`upstream_error` 或 `routing_model_recovering`；1 个 GLM 5.3 达到输出长度上限，没有包含测试标记。Chat 同时有成功模型和 HTTP 200 后的解析失败，证明接入层有模型族间的流形状兼容问题，不能归结为 Chat endpoint 全面不可用。

Responses 当前启用的配置将 46 个 GPT 模型 ID 挂在 `https://api.deepseek.com` 下，另有 1 个 DeepSeek 原生模型。DeepSeek Flash 通过，45 个 GPT 请求都返回 `401 authentication_error`，GPT-4.1 返回 HTTP 550。由于相同 provider/key 下 DeepSeek Flash 成功，这组结果不支持“Responses SDK 整体认证错误”；更符合该 DeepSeek endpoint 不接受这些 GPT 模型别名或对应路由没有可用凭据。HTTP 550 的网关原因仍未明确。

本批次通过应用模型接入服务构造请求，但没有运行完整会话 `RunAssembler`、工具清单和上下文组装。所有模型统一使用短文本 user message，未调用工具。

## 用户前端测试会话核对

进一步检查会话 `ses_01a26913f07f73af989d559051d31231` 的持久化 run 与 `model_attempt_receipt` 后，确认用户指出的前端表现正确。该会话里有 21 次 Messages 模型对话，14 个 Claude 型号全部失败；成功的 4 次都是 DeepSeek：`deepseek-v4-flash`、`deepseek-v4-pro`、`deepseek-v4.1-flash`、`deepseek-v4.1-flash-economy`。另外 3 个 DeepSeek 别名返回 404。会话开头还有两次 Claude 使用 Chat Completions 路由的尝试，分别收到 503 `model_not_found` 和 400 `upstream_error`。另有一次 GPT Responses 成功。

Claude Messages 请求的 run 记录显示，系统实际把 36 个工具 schema 一起发送，工具名包括 `bash`、`computer`、`edit_file`、`web_search` 等。Claude 400 失败的请求体约 59.3–59.8 KB，估算 prompt 约 15.8–16.0K tokens，其中工具 schema 约 9.4K tokens；`tool_result_tokens` 为 0，说明这些失败发生在工具执行之前。大部分 Claude 400 请求在首响应约 3.3–5.9 秒后被上游拒绝，响应体 279 bytes；本地错误映射只保留通用 `upstream_error`，原始错误正文未持久化。`claude-opus-4-5` 和 `claude-sonnet-4-5` 的 503 `model_not_found` 被重试 3 次后仍失败，`claude-opus-4-8` 返回 404 且错误码为 `model_not_found`，展示文本却是 overloaded。

因此，前文 15 个 Claude Messages 成功记录来自短提示、零工具的 SDK 接入探针。该探针走了 `ModelClient` 和 Messages codec，但没有 Composer/RunAssembler 的真实上下文和 36 个工具 schema，不能作为 Claude 在产品对话里可用的证据。用户会话中的失败可以分成两类。一类是具体 Claude alias 未被中转站路由，返回 `model_not_found`。另一类是在 Claude 模型有路由时，上游仍以相同的 HTTP 400 `upstream_error` 拒绝真实请求。第二类更像真实请求形状与 Claude 上游的兼容问题，候选差异包括工具 schema、thinking 参数或其组合；由于上游原始 279-byte 错误正文没有保存，现有记录不能断言具体是哪一个字段。

这个会话证据也揭示了前次测试方法的覆盖缺口。后续若验证 Claude Messages，需要走完整 Harness/Composer 上下文组装，保留真实工具 schema 和 reasoning 选择，然后逐步对照零工具、单工具和完整 36 工具请求，直到定位上游 400 的具体约束。诊断日志继续只保存错误类型和字节数，不落请求正文、工具结果或密钥。

## 与 DSH Claude Messages 会话及工厂分发实现对照

用户提供的 DSH 会话 `session-ac9bf851-56aa-4089-8948-e2fe4733348c` 已从本机只读会话记录中核对。模型选择包括 `claude-fable-5-1`、`claude-opus-4-8`、`claude-opus-5` 和 `claude-sonnet-4-6`。其中 Opus 5 和 Sonnet 4.6 成功；Fable 5.1 收到 503，错误正文称模型暂时不可用并在 DSH retry policy 下最多重试 5 次；Opus 4.8 收到 HTTP 404，但响应正文称 LAYSO 高负载，错误 type 为 `model_not_found`。所以 DSH 也有 Claude 路由/容量失败，但同一会话里另两个 Claude 型号成功，和用户观察一致。

更新后的 DSH 代码在 `借鉴/deepseek-harness/packages/llm/llm-pi-ai`。它的 `provider.ts` 用 `PROTOCOLS` 表将 `anthropic-messages` 映射到 pi-ai 的 `anthropicMessagesApi` 工厂。自定义 route 再通过 `createProvider` 构造 provider，`stream` 和 `streamSimple` 直接委托给工厂返回的 API implementation。协议选择和 provider 注册由同一条适配路径完成。DeepAgent Studio 也有协议分发层：`codec_for(WireMode::Messages)` 选择 `MessagesCodec`，再由 `SdkRuntime` 调用 Anthropic SDK。两边都采用工厂/分发边界，因此“有工厂策略”本身不足以解释成功率差别。

目前能从 DSH 用户配置确认的 route 是 `layso`、`https://api.layso.ai`、`anthropic-messages`，配置了模型 ID；没有配置 `reasoningEfforts` 或 Anthropic compat switches。DSH `resolveModelReasoning` 在模型没有 catalog entry 且没有声明 reasoning 能力时返回 `reasoning: false`。适配层据此不会把 thinking level 转成 Messages thinking 参数。相较之下，DeepAgent Studio 的 `thinking.rs` 对 `claude-sonnet-4-6`、`claude-fable-5-2`、`claude-opus-4-6/4-7/4-8` 等名字套用 `adaptive_claude` 能力，Messages projector 会在请求存在 reasoning effort 时添加 `thinking: {type: adaptive}`，并可添加 `output_config.effort`。其他 Claude 型号因为能力解析不同，也可能形成不同的 body。这个差异是目前最值得先验证的请求级差别，但上游 400 的正文被本系统脱敏层折叠成通用错误，不能据此直接断言它就是根因。

会话指标也显示两边实际 prompt 有差异：DSH Sonnet 4.6 成功记录总量为 11,619 tokens，Opus 5 为 15,779；DeepAgent Studio Claude Messages 400 请求的本地 prompt estimate 约 15,830–15,994 tokens，工具 schema estimate 约 9,413 tokens，实际带 36 个工具。两套框架的 usage 统计口径并不保证相同，而且 DSH 会话记录没有原始请求 body 或工具 schema 清单，因此该数字只能提示请求规模不同，不能单独用于证明工具数量或工具 schema 导致失败。

现有证据支持以下判断：DSH 的 Anthropic Messages 工厂本身没有绕过协议，而是直接选择成熟的 pi-ai `anthropicMessagesApi` 实现；它对这个没有能力声明的自定义 Claude route 不附加 thinking 参数；DSH 的 Claude 成功和失败同时受 LAYSO 模型路由/负载影响。要判断 DeepAgent Studio Claude 400 是否由 reasoning 参数或工具 schema 触发，必须用同一完整 Harness 请求分别关闭 thinking 字段、缩减工具列表并保留其他输入，记录状态码和脱敏错误结构，再与 DSH 中 pi-ai 的实际序列化结果比较。不能只凭 DSH 的成功推断请求一定没有工具，也不能把 DSH 的全部成功归因于 provider 工厂。

## Layso Messages 思考参数 Python 对照

按用户要求新增了 `scripts/diagnostics/messages_thinking_probe.py`，由 `messages_thinking_credential_bridge` 从只读数据库快照和 Windows 凭据库解析 Messages provider/key，再把 key 仅放在 Python 子进程环境变量中。Python 使用 Messages SSE 请求；输出不含回复正文、API key 或请求头，只含状态、事件类型、用量、请求字节数与耗时。先前一组测试走的是 `https://x1.ninijoker-api.com`，它不是目标前端会话中的 Layso route，不能用来解释该会话。

| 同模型参数差异 | 结果 | 请求字节数 | 解释 |
|---|---|---:|---|
| 不带 thinking/output_config，流式短文本基线 | HTTP 200，`message_stop`，标记通过 | 165 | 当前 Messages route 的基础调用可用 |
| `thinking: {type: adaptive}` | 3 次均在 18–35 秒 deadline 内未收齐响应 | 196 | adaptive 请求在这个 route 上没有响应，未得到 HTTP error body |
| adaptive + `output_config.effort: low/high` | 2 次均超时 | 229/230 | 与 adaptive-only 一致 |
| 仅 `output_config.effort: low` | 两次 200/一次超时 | 198 | 存在中转站/上游波动，不能据一次超时断言 low 不支持 |
| 仅 `output_config.effort: medium` | 两次超时 | 201 | 本次未证实可用，服务端没有在 deadline 内返回状态或 body |
| 仅 `output_config.effort: high` | 多次 HTTP 200，`message_stop`，标记通过 | 199 | 中转站明确返回成功，证明独立 effort 字段可用 |
| 仅 `output_config.effort: max` | HTTP 200，`message_stop`，标记通过 | 198 | 中转站明确返回成功 |
| `thinking: {type: enabled, budget_tokens: 1024}` | HTTP 200，`message_stop`，标记通过 | 216 | 旧式明确预算 thinking 参数在该 route 上可用 |
| `thinking: {type: disabled}` | 一次 200，一次超时 | 196 | 结果有波动，不能作确定兼容结论 |
| 1 个简单工具，无 thinking | 两次超时 | 396 | 单工具请求也可能无响应，需结合下行请求情况继续隔离 |
| 1 个简单工具 + `output_config.effort: high` | HTTP 200，`message_stop`，标记通过 | 430 | 证明工具 schema 与 high effort 至少能在此 route 上组合通过 |

另有一次 1 工具 adaptive+high 请求超时。因此对当前这个 Messages route，测试证实 `output_config.effort: high/max` 和 `thinking: enabled` budget 可以用；多次 adaptive 组合则没有在限时内收到响应。工具影响不是单调的：同一个简化工具定义有时超时、有时与 high effort 组合成功。中转站负载或转发行为可能同时影响这些对照，测试不能据超时响应码把字段判成“格式拒绝”。

前一版 Python 诊断曾用 `stream: false`，且发现该非流请求超时；该结果不纳入上述结论。正式对照已改为与本系统 Messages path 一致的 SSE streaming。上游错误正文和 HTTP response headers未持久化，Python 超时只能证明 deadline 内没收到完整响应，不能区分上游未返回、代理等候或长时间处理。

本地 Anthropic Rust SDK 定义明确含 `ThinkingConfig::Adaptive`、`ThinkingConfig::Enabled { budget_tokens }`、`OutputConfig.effort` 与 `Effort::{Low,Medium,High,Max}`，参见 `vendor/model-sdks/anthropic-sdk/src/resources/messages/types.rs`。本次尝试读取 Anthropic 官方文档，但当前外部文档入口返回通用 JS shell，网页搜索也返回了 provider `model_not_found`，无法核实文档正文。因此本结论以本地 SDK 类型和实际 endpoint 请求结果为依据，不把本地 schema 当成中转站兼容保证。

在目标 route 上用 `claude-opus-5` 做了第二组定向复测。Python 仍发送原生 Messages SSE 请求，URL 为 `https://api.layso.ai/v1/messages`，包含 `anthropic-version: 2023-06-01`，短合成提示，最长等待 30 秒，不经过本系统 SDK 或会话组装器。凭据来自本机配置的只读副本，测试没有切换 provider 状态。

| 参数对照 | 结果 | 请求字节数 | 耗时 |
|---|---|---:|---:|
| 不带 thinking/output_config | HTTP 200，收到 `message_stop`，标记匹配 | 165 | 约 4–7 秒 |
| `thinking: {type: adaptive}` | HTTP 200，收到 `message_stop`，标记匹配 | 196 | 约 6 秒 |
| adaptive + `output_config.effort: high` | HTTP 200，收到 `message_stop`，标记匹配 | 230 | 6.4 秒 |
| 仅 `output_config.effort: high` | HTTP 200，收到 `message_stop`，标记匹配 | 199 | 6.5 秒 |
| 1 个简单工具，无 thinking | HTTP 200，收到 `message_stop`，标记匹配 | 396 | 3.8 秒 |

这次目标 Layso route 的五组请求全部成功。因此，思考强度字段不是该 route 上一概不接受的格式；`adaptive`、`effort: high` 以及两者组合都能完成一次 Messages 请求。单工具 schema 也能通过。这个短提示测试没有复现原会话的约 59 KB 请求、约 9.4K 工具 schema tokens 和 36 个真实工具，故不能据此排除参数与大工具列表组合时的限制，也不能证明原会话失败只由工具大小造成。此前 Nini route 的 adaptive 超时是另一路由的波动，不应套用到 Layso。

## 失败 attempt 是否进入重试上下文

检查 `ModelAgent::think_inner` 的物理 attempt 循环和 `stream_model_attempt` 后确认：传给每个 attempt 的是当前 `request.clone()`。普通可恢复错误进入重试时，代码不把 provider 错误正文、错误文本或本次未完成的 assistant 输出追加到 `messages`/`response_history`，因此下一次请求不会把“失败错误上下文”带给模型。错误摘要会写入 `ModelAttemptReset` 事件以供界面显示重连状态和诊断；流式过程中已发到 UI 的半截文本会随 reset 事件作废。准备中的工具调用也会在失败时 abort，不会提交副作用。

不同错误的行为有区别。HTTP 400/404 通常归为 `InvalidRequest`，不自动重试。可恢复的网络、流空闲、总超时、普通服务端错误和速率限制会按有限策略重试，attempt 默认上限为 3；第一字节超时明确不自动重试。若识别为上下文溢出，系统会先按专门路径裁剪或压缩，随后以更新后的上下文重新请求，这属于有意改变上下文，不是把错误正文注入上下文。模型请求错误响应的原始正文不会作为下一次请求的消息。

## Responses 配置更新后的复测

用户要求再次检查 Responses 后，重新读取到当前启用的 Responses provider 已指向 `https://api.layso.ai/v1`，之前指向 `https://api.deepseek.com` 的配置当前处于禁用状态。因此本次复测使用当前启用配置，并通过同一 Harness 模型接入层、同样的并发度 5、相同短提示重跑当前已启用模型。该轮测试共 47 个目标，13 个成功，34 个失败。

| 结果 | 数量 | 细节 |
|---|---:|---|
| 正常完成 | 13 | 4 个 DeepSeek 型号、9 个 GPT-5.6/GPT-6.x 型号，全部 `Stop` 且测试标记通过 |
| `503 model_not_found` | 31 | GPT-3.5、GPT-4、GPT-5/5.1/5.2/5.4/5.5 及 GPT-4.1 等旧型号或快照别名 |
| `502 upstream_error` | 2 | DeepSeek V4 Flash 0731、DeepSeek V4 Pro 0813 |
| `response_item_identity_conflict` | 1 | DeepSeek V4.1 Flash Economy，HTTP 200 后本地 Responses 事件身份校验拒绝 |

成功模型为 `deepseek-flash`、`deepseek-v4-pro`、`deepseek-v4.1-flash`、`deepseek-v4.1-flash-1017`、`gpt-5.6-luna`、`gpt-5.6-sol`、`gpt-5.6-terra`、`gpt-6-astra`、`gpt-6-luna`、`gpt-6.1-sol`、`gpt-6.1-terra`、`gpt-6.2-astra`、`gpt-6.2-sol`。

该复测证明当前 Layso Responses 路由可以调用 DeepSeek 和部分 GPT 模型，Responses SDK 的基本请求、流式解码和完成检查对这些型号正常。失败主要由上游不承认旧 GPT 别名导致，另有两个上游 502 和一个本地流身份冲突。此前在 DeepSeek 官方 URL 上观测到的 45 个 GPT `401` 是旧配置结果，不代表当前已启用的 Responses 路由。

## 错误分类

### Claude Messages 与 Chat 请求返回 `503 model_not_found`

同一 Messages endpoint 上 DeepSeek 别名通过 SDK 和原始 Rust HTTP 均成功，Claude 别名却由两条路径得到 `503 model_not_found`。这排除了“Messages 协议整体不可用”，也没有证据显示 Messages SDK 把请求统一编码错了。provider 模型清单包含某个 ID 并不保证该 ID 已开通生成路由，现象更符合模型别名未部署、上游渠道未映射或清单陈旧。

### Responses 返回 `401 authentication_error`

SDK 和原始 Rust HTTP 返回相同的 401。当前 Responses 供应商地址是 `api.deepseek.com`，但选择的模型 ID 是 `gpt-6.1-sol`。这组配置没有通过认证，不能据此判断 Responses SDK 的请求体或流解码有问题。另一个 DeepSeek provider 没有存储密钥，所以没有可用的官方 DeepSeek Responses 对照。

### Chat SDK 认为响应流缺少 `[DONE]`

`async-openai` 的 Chat SSE 解码器在正常结束时要求读取 `[DONE]`。SDK 测试收到 HTTP 200 后报 `response_stream_incomplete`，而同配置、同模型及等价短文本任务的 Rust 原始 HTTP 请求收到完整 `[DONE]`。这把故障收窄到 SDK 请求/流读取路径或上游对两次请求的不同响应。现有 SDK 遥测只记录状态、字节数等摘要，没有记录正文，因而无法对比两次调用的原始响应字节。

用户截图中的 `malformed_chat_stream` 是另一个本地校验错误。它由 [accumulator.rs](/D:/code/DeepAgent-Studio/crates/deepagent-models/src/chat_completions/accumulator.rs:102) 在检查 chunk 的 `id`、`model`、`object`、choice index、finish reason 等结构时生成。截图中的实际失败响应没有被本次测试捕获，所以目前不能指出究竟哪一个字段不符合契约，也不能把它直接归因于缺少 `[DONE]`。`response_stream_incomplete` 的 SDK 错误映射在 [errors.rs](/D:/code/DeepAgent-Studio/crates/deepagent-models/src/sdk/errors.rs:130)。

截图中的 HTTP 550、HTTP 400 `upstream_error` 和 HTTP 404 `not_found_error` 没有在本次测试中复现。这些是网关或 provider 返回的状态，不能仅凭状态码认定为 Rust SDK 错误。尤其截图里的 404 错误文本说 provider overloaded，状态和文字不一致，需要取得对应请求 ID 或网关原始错误分类后才能继续追查。

## 思考强度显示

当前显示问题有两个来源。

第一，部分 Claude Messages 别名没有可调档位。Messages 的能力解析只对 `adaptive_claude` 名单中的型号启用内置能力。[thinking.rs](/D:/code/DeepAgent-Studio/crates/deepagent-models/src/thinking.rs:194) 的名单见同文件第 497 行，其中没有配置里的 `claude-sonnet-4-5` 和 `claude-fable-5`。它们的数据库 `capabilities` 是空对象，模型发现也没有提供思考强度声明，因此后端返回空 `thinkingLevels` 和空 `thinkingDistinct`。本轮读取的 `claude-sonnet-4-5` DTO 为 `thinkingLevels=[]`、`effectiveDefault=null`。这类模型的“不可调节”符合当前后端能力判断，但名单与实际模型能力可能过时。

第二，有些模型有档位但没有默认选中档位。配置副本中 `claude-sonnet-4-6` 的 Chat DTO 提供 `low/medium/high/max` 档位，`effectiveDefault=null`。Composer 读取的 `reasoningEffort` 和 `defaultReasoningEffort` 都为空时，选择器会以“不可调节”作为当前档位的兜底标签，见 [ModelThinkingSelector.tsx](/D:/code/DeepAgent-Studio/apps/desktop/src/components/ModelThinkingSelector.tsx:161)。因此“没有当前默认值”会被显示成“没有能力调节”。这也解释了为什么能力可用的 Claude 型号仍可能显示“不可调节”。

配置拉取只会将 provider 返回的 `effort` 元数据写入模型能力。对于没有该字段的模型，代码没有恢复到一个明确的模型默认档位；现有内置能力多数也只有可选档位映射，没有 `default_effort`。所以用户记得的默认思考强度，当前不一定进入了配置库或 Composer 的选择状态。

## 结论与下一步定位方向

1. DeepSeek 的三个协议均有成功证据。目标前端会话中的四个 DeepSeek Messages 型号成功，14 个 Claude 型号均失败；此前的 Claude 最小探针不代表完整 Composer 请求。
2. 模型目录拉取只验证目录接口。Layso Responses 目录有 155 项，但已启用的 14 个代表模型只有 10 个在本次短请求中完成。Doubao、Grok、MiniMax 返回上游错误，GLM 被本地 Responses 项身份校验拒绝。
3. Responses 需要按实际启用 endpoint 解释。旧 DeepSeek URL 下 GPT 模型返回 401；更新为 Layso 后 DeepSeek 和 9 个 GPT-5.6/GPT-6.x 型号成功，31 个旧 GPT 别名返回上游 `model_not_found`。
4. Chat 批量结果直接确认多种 HTTP 200 SSE 响应会被本地 decoder 拒绝。下一步应在 SDK HTTP guard 的测试/诊断接口中仅捕获脱敏的 SSE 结构摘要，补出 `malformed_chat_stream` 和 `sdk_decode_error` 各自违反的字段，并比较 SDK 收到的帧数和终止帧。不要记录正文、工具结果或密钥。
5. 目标 Layso Messages route 的直接 SSE 对照已证明 `adaptive`、`output_config.effort: high` 及两者组合都能成功，单工具也成功一次。它们没有复现完整前端请求的 400，因此 thinking 单字段尚不能定为根因。DSH 对未声明 reasoning 能力的自定义模型不附加 thinking 字段，参数策略确有差异，但还需用完整的真实请求形状做同 route 对照。
6. 思考强度要区分“模型支持的档位”和“当前默认档位”。修复应核对 Messages Claude 能力映射，并让 UI 对空默认值显示明确的默认状态。默认值应由模型能力元数据或明确的应用策略提供，不能凭 Claude 名称臆造。

## 本轮未完成的验证

- 没有对所有已拉取但未启用的模型发送请求。按协议并发矩阵只包含已启用 provider 下已启用的模型。
- 已用 Python 对目标 Layso Messages endpoint 执行五组原生 SSE 请求对照。它不是本系统 SDK 或 Harness 组装测试，也没有复刻完整 36 工具请求。
- 没有对同一完整请求逐项移除/恢复 `thinking` 与真实工具 schema，因此两者是否单独或组合触发原会话 400 尚未确认。
- 没有复现 Chat `malformed_chat_stream`、HTTP 550、HTTP 400 或 HTTP 404 的原始请求。本轮没有保留或抓取用户会话的请求正文。
- Chat SDK 与原始 HTTP 是两次请求，未做同一 response body 的 SDK 解码重放，因此 Chat 根因仍需在 SDK 接收边界补充安全的结构摘要后最终确认。
