# 三协议 SDK 替换 P0：能力、缺口和失败基线

日期：2026-12-06。范围为执行计划 P0；**没有切换生产 HTTP/SSE、删除业务实现或开始 P1**。
源码依据均为当前 checkout/锁定依赖，证据随测试目录提交。协议标准支持、SDK 支持、
项目已实现三者分别判断，不把接口存在当作迁移完成。

## 1. 依赖来源与 fork 审计

| 项目 | 当前生产依赖 | 来源与许可证 | P0 结论 |
| --- | --- | --- | --- |
| async-openai | 参考目录 path，0.43.0；仅 `response-types`、`chat-completion-types` | [64bit/async-openai](https://github.com/64bit/async-openai)，MIT，Copyright 2022 Himanshu Neema | 社区 Rust SDK；生产没有启用对应 API features |
| async-openai-macros | SDK 内部 0.3.0 | 同仓库、MIT | 过程宏，不是 HTTP SDK；不能将其单独替代 Responses/Chat API |
| anthropic-sdk | git rev `16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7`，0.74.0 | [Haleclipse/anthropic-sdk-rs](https://github.com/Haleclipse/anthropic-sdk-rs/tree/16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7)，MIT；许可证含 Anthropic PBC / Haleclipse 署名 | README/Cargo 明确写 Unofficial；不能称 Anthropic 官方 Rust SDK。生产有类型但未使用 Messages HTTP API |

async-openai checkout HEAD 为 `e4daebb3ef3f4b89df9fbab5fb319bff077dcfce`。
本轮在线 `git ls-remote` 核对上游 annotated tag `async-openai-v0.43.0` 的 peeled commit
正是该 SHA；raw.githubusercontent.com 同 SHA 的 `src/client.rs` 与本地 HEAD 内容相同。
没有把远端最新 HEAD 当作当前版本，也没有更新参考仓库。
GitHub commit REST 查询受 403 限流，网页检索工具失败；来源核对使用上述 Git refs 与 raw 源码。

`git diff HEAD`（不是相对最新上游）只有以下差异：

| 文件（相对参考仓库） | 差异 | 处理方向 |
| --- | --- | --- |
| `async-openai/Cargo.toml` | 删除 homepage 一行 | 与协议无关，P1 固定正式来源时消除 |
| `async-openai-macros/Cargo.toml` | 删除 homepage 一行 | 同上 |
| `async-openai/src/types/chat/chat_.rs` | 在 `ChatCompletionStreamResponseDelta` 加 6 行：注释、serde 属性、`reasoning_content: Option<String>` | 唯一协议 fork；只覆盖流 delta，不覆盖 assistant replay 或非标准 cache usage，不能据此宣称完整支持 |

参考仓库许可证已核对。Anthropic Cargo checkout 的 HEAD 与锁定 rev 一致，tracked 文件无修改；
`.cargo-ok` 是 Cargo 本地标记。P0 不更改许可证、SDK 或生产依赖。
P1 必须让正式依赖可重建，不能继续仅依赖忽略目录中的未提交修改。

## 2. 能力矩阵

来源缩写：O = `借鉴/async-openai/async-openai/src/`；
A = 锁定 anthropic-sdk `src/`。`HTTP` 指本轮真实本机 HTTP 调用已测；
`类型` 指本轮类型探针；`源码` 仅证明接口/类型存在，完整业务投影仍由 P2—P5 验收。
协议不提供的能力不可通过强拼字段冒充支持。

| 需求 | Responses → async-openai | Chat → async-openai | Messages → anthropic-sdk |
| --- | --- | --- | --- |
| 创建/非流式 | `Responses::create(CreateResponse)`，`Response`（源码） | `Chat::create(CreateChatCompletionRequest)`，`CreateChatCompletionResponse`（源码） | `Messages::create/create_with_options`，`MessageCreateParams/Message`（源码） |
| HTTP、SSE 与流类型 | `create_stream` → `ResponseStreamEvent`（HTTP） | `create_stream` → `CreateChatCompletionStreamResponse`（HTTP） | `create_stream[_with_options]` → `SseStream<MessageStreamEvent>`（HTTP） |
| UTF-8/SSE 分包 | SDK `eventsource_stream`，逐字节拆包实测（HTTP） | 同一 SDK 拆帧实现；文本 chunk 已测（HTTP） | SDK `core/streaming.rs`，3 字节拆包实测（HTTP） |
| 文本/索引/顺序 | `ResponseOutputTextDeltaEvent`，item/output/content/sequence 字段（HTTP） | `ChatChoiceStream.index`、`delta.content`（HTTP） | `ContentBlockDelta::TextDelta`、block index（HTTP） |
| function 定义/调用/增量 | `Tool::Function`、`FunctionToolCall`、`ResponseFunctionCallArgumentsDeltaEvent`（源码） | `ChatCompletionTools`、`ChatCompletionMessageToolCallChunk`、`FunctionCallStream`（HTTP 增量） | `ToolUnion`、`ToolUseBlock`、`InputJsonDelta`（HTTP 增量） |
| custom 定义/调用/结果 | `CustomToolParam`、`CustomToolCall`、`CustomToolCallOutput`；要求显式 format，不能再省略（类型/源码） | 完整消息有 custom 类型；流 chunk 的 `FunctionType` 仅 function，custom stream 失败（类型）。现有 Chat 将普通本地工具投影为 function，无已证明的 custom stream 新需求 | `Tool` 的自定义 input_schema；不是 Responses 任意文本 custom 协议，不强行等同 |
| 原生工具 | `Tool` 已含 WebSearch、ToolSearch、Namespace、Mcp、Computer、Shell、ApplyPatch 等，`OutputItem` 有对应产物（类型/源码） | 普通 function 不等于 provider 原生工具；不能借字段名自动放行 | `ToolUnion` 包括 Bash/TextEditor/WebSearch 等定义，`ContentBlock` 有 server tool use/results（源码）；新增能力不在 P0 范围 |
| tool search | `ToolSearchToolParam/Call/Output`、`ToolSearchExecutionType`、对应流事件（类型/源码）；现有手拼无保留理由 | 无 Responses tool_search 事件合约；通过本系统 deferred tools 显式映射为普通工具 | 须核对具体 beta 类型/版本，不把 Responses item 直接放进 Messages |
| 并行工具 | `CreateResponse.parallel_tool_calls`、call ID 与 output index（源码） | `parallel_tool_calls`、多个 tool chunk 的 index（源码）；本轮只测单调用增量 | `ToolChoice` 的 `disable_parallel_tool_use` 与多个 block（源码） |
| tool result/图片结果 | `FunctionCallOutputItemParam`、`CustomToolCallOutput`、`FunctionCallOutput` 内容类型（源码） | `ChatCompletionRequestToolMessage` 与 tool_call_id（源码）；图片结果受协议限制，不能随意改角色 | `ToolResultBlockParam`、`ToolResultContent`（源码） |
| 输入图片 | `InputImageContent`：URL/data URL/file_id（源码） | user content image URL 类型（源码） | `ImageBlockParam` 与 source；tool_result 使用其内容类型（源码） |
| reasoning/摘要 | `Reasoning`、reasoning text/summary delta、`ReasoningItem`（源码/类型） | 标准有 reasoning_effort；流 `reasoning_content` 仅本地 fork（HTTP），上游不原生提供 | `ThinkingConfig`、`ThinkingBlock`、`ThinkingDelta`（HTTP/源码） |
| signature/加密续接 | `ReasoningItem.encrypted_content/summary/content`（类型）；不要从未标记 JSON 猜 item variant | assistant 请求缺 `reasoning_content`，round-trip 会丢失（类型）；无通用 signature 协议 | `ThinkingBlock.signature`、`SignatureDelta`、`RedactedThinkingBlock`（HTTP/源码） |
| usage/cache | `ResponseUsage`，input cached/cache_write、output reasoning tokens（HTTP/源码） | `CompletionUsage`、`PromptTokensDetails.cached_tokens`（HTTP）；`prompt_cache_hit_tokens/miss_tokens` 被丢弃（HTTP） | `Usage/MessageDeltaUsage`，input/output、cache read/creation、server tool usage（HTTP/源码） |
| 成功/不完整/失败 | `ResponseCompleted/Incomplete/Failed` 分立事件，不能把全部 SDK Ok 都当成功（HTTP） | `FinishReason` stop/tool_calls/length/content_filter/function_call；SDK 消费 `[DONE]`（HTTP/源码） | `MessageDelta.stop_reason` 与 `MessageStop`（HTTP/源码）；单独 EOF 不代表完整 turn |
| 错误 | `OpenAIError/ApiErrorResponse/ResponseErrorEvent`（HTTP/源码） | 同左；无 fallback（HTTP） | `ApiError`、stream error（HTTP/源码） |
| Files | `Files::create/delete`、`CreateFileRequest/OpenAIFile`、multipart（HTTP） | 同一配套 API，不代表每条 Chat 路由都能上传 | `beta().files()`、FileUploadParams/FileMetadata（源码）；不是 DeepSeek Files 合约 |
| 模型发现 | `Models::list`、Model/ListModelResponse（HTTP） | 共用模型 API；不从名称推断参数（源码） | `models().list` 与 SDK pagination（源码） |
| 取消/空闲/重试 | 见下表；运行来源仍由内核唯一管理 | 共用相同 SDK 发送/stream 边界 | 见下表，不能只传 signal 后认为全程可取消 |

主要类型源码：O `types/responses/{response,stream}.rs`、`types/chat/chat_.rs`、
`types/shared/response_usage.rs`、`types/files/`；A `resources/messages/types.rs`、
`resources/models.rs`、`resources/beta/files.rs`。矩阵覆盖已有语义，不承诺所有列均已在生产接通。

## 3. 客户端运行边界

| 边界 | 已确认行为 | 后续接入规则 |
| --- | --- | --- |
| API features | O `responses`、`chat-completion` 启用 `_api`；`file/model` 分开。A 不要求额外 feature | P1 才改生产 manifest；P0 独立 workspace 避免生产 feature 联合变化 |
| base URL | O `OpenAIConfig::url` 直接 base + path；本机实测保留 `/gateway/v1`。A `build_url` 去 base 尾 `/` 再附加 `/v1/messages`，保留 gateway 前缀 | 配置契约需区分：O base 含 `/v1`，A base 不重复 `/v1`；校验尾斜杠、query、fragment/用户信息。不要剥版本、猜域名或自动插 `/anthropic` |
| 认证 | O Bearer，支持 Config/custom headers；A api_key → x-api-key，auth_token → Bearer。Nullable 未设置会读环境 | registry 是唯一来源；显式覆盖 key/base、清空不相关环境认证与 org/project。测试只用 synthetic key，A auth_token 显式 Null |
| redirect | 底层 reqwest 默认可跟随；A 自定义 x-api-key 不能依赖 Authorization 的跨站剥离行为 | 复用 SDK 可注入 HTTP client 设置 Policy::none；双端点测试确认两 SDK 都不向第二 origin 发请求。未测试默认跟随后凭据剥离，不作安全承诺 |
| 代理/TLS | 两 SDK 均接收 reqwest 0.13 Client；显式本机 Proxy 实测生效。A 桌面用 rustls-no-provider；环境代理/OS proxy 受 reqwest features 控制 | 接既有代理/TLS配置，不另造发送器。注入现有 crypto provider；测试显式安装 ring、默认 no_proxy，不读取用户代理作测试 |
| 默认重试 | 429 本机统计：O 初次 + 3 次 = 4 请求；A 初次 + 2 次 = 3 请求 | 内核保留唯一分类重试所有权。O 用原生 `with_http_service(ReqwestService)` 不叠 retry layer；A max_retries=0；两者均已测各 1 次。`with_http_client` 本身不会关闭 O 默认重试 |
| 错误元数据 | O ApiErrorResponse 有 status、ApiError；缺 request-id/Retry-After。A HTTP ApiError 有 headers/request_id/body | O 原生 service middleware 在响应被消费前捕获允许的头即可（HTTP 已测），不复制 SSE/请求编码。A 用原生字段/with_response；按既有 CoreError 投影，勿直接 Debug/Display 正文 |
| 5xx code | O read_error_response 把 5xx 原文放入 message，structured code=None（HTTP 已测）；429 正常有 code | 详见缺口 E3；不把整个响应正文记入日志，也不让普通 5xx 都变成未知永久失败 |
| 连接/准备预算 | 可注入 reqwest connect_timeout；O RequestOptions 不含 timeout/signal，A 有 timeout/signal | 用既有内核预算包围 SDK create_stream future，与流消费阶段分离。未把 RequestOptions 里不存在的字段作为方案 |
| 总超时/空闲 | O 实测活跃流可跨越创建预算；消费 next 的独立超时能发现空闲。A request timeout 实际覆盖成功 body，持续有输出仍被总 deadline 截断（HTTP） | 禁止把 reqwest 总 timeout 当 idle timeout；A 需显式管理其总 deadline，不能让默认 600000ms 再截断长流。P1 还需验证 byte heartbeat 与语义事件的 idle 定义 |
| 取消 | O native stream 后台任务监听 tx.closed；实测消费后 drop 会关空闲连接。A SseStream 持 body stream，消费后 drop 也关连接；signal 在 headers 后不自动取消 SSE（HTTP） | 原内核取消来源包装创建与消费，取消时 drop SDK stream；不新造取消中心。P1 补 headers 前、retry sleep、UI取消与资源释放组合测试 |
| 响应大小/背压 | O native stream 使用 unbounded channel；A pending_bytes 可能持续积累，均未提供项目现有统一大小预算 | 已确认 SDK 边界不足，P1 必须以 SDK middleware/上游修复或受控 fork验证约束，不能拿 typed 事件数限制冒充 byte 限制，不因此恢复旧 parser |
| SDK 日志 | O JSONDeserialize 的 Display 及 tracing 包含原文，5xx warn 也带正文；A 有 LogLevel/Logger，debug details 需审查 | A 配置日志等级/脱敏 logger；O 统一 subscriber 模块过滤或受控 SDK 修复阻止正文日志，应用仅记分类/安全标识。P0 未安装生产 logging 配置 |

上表“包装预算/取消/元数据投影”是应用层职责，不是保留自写推理传输的借口。
P1 对空闲字节、总超时关闭方式、大小上限和 SDK 内部日志的处理仍必须落代码并验收。

## 4. 最小例外登记

以下是 P0 已查证的缺口，不是对旧代码整块豁免。只在**明确选择相应能力**时允许最小
结构化适配，不允许依供应商名、模型名或域名隐式开启。P0 没有实现这些新适配。

| ID | 必要性与缺口证据 | 允许的最小边界 / 验证 / 删除条件 |
| --- | --- | --- |
| E1：Chat 非标准 thinking/replay/cache | 现有 `chat_completions.rs`、`usage.rs` 与历史 DTO 使用 reasoning/cache；[DeepSeek Chat API](https://api-docs.deepseek.com/api/create-chat-completion) 文档含 reasoning_content、thinking、prompt_cache_hit_tokens/miss_tokens。锁定 SDK 上游缺这些字段，fork 只加 stream reasoning；类型及 HTTP 探针证明 replay/cache 丢失 | P3 在 SDK 扩展接口下保留有限字段 DTO，正常 HTTP/SSE/其余类型仍由 SDK 处理；必须覆盖流、历史回传、计费，不能只留当前六行 fork。优先受控上游扩展或 SDK BYOT 的命名 DTO；SDK 原生支持后删除对应扩展。不能借此保留旧 permissive Value parser/user_id/参数硬覆盖 |
| E2：运行预算/大小/安全元数据 | 现有 TransportTimeouts 与取消/审计是已有需求；SDK 并不全程支持上述约束，HTTP 探针验证行为；O metadata 缺头、A signal 生命周期不同 | 只接既有 Runtime 控制与 SDK middleware，不定义新 wire。安全元数据已证明能用原生扩展口，不属于额外协议 parser。byte 上限/背压/日志若 SDK 扩展口无法满足，P1 必须独立补失败测试，再决定最小 SDK 修复；不可先豁免整个旧传输 |
| E3：OpenAI SDK 5xx code | 项目已有 provider code 分类需求；O `client.rs::read_error_response` 5xx 分支只保留文本，HTTP 测得 code=None | 优先给受控 SDK 增强 typed error/context。仅在必要时对有界错误体使用 SDK `WrappedError/ApiError` 类型提取 code/type，限定错误路径；禁建通用成功响应 JSON parser。P1 需先证明 metadata/body 观察方式不会多消费、泄漏或失去 byte 上限；SDK 修复后删除 |
| E4：非推理附加 API | `balance.rs` 是现有余额查询，SDK 无 `/user/balance` 专属资源；tokenizer 是已有本地 prompt 测量，两个 SDK 不提供其离线精确编码 | P5 保留独立、显式能力边界和既有数据用途；余额小端点不能继续养一套通用推理 transport。tokenizer 不得按模型名字改写推理请求；精度/来源单独验证。对应 SDK 原生提供或功能正式移除后删除 |

**不批准的旧例外**：file-api- 前缀/固定30天TTL/剥 `/v1`；所有模型强绑图片缓存；
工具名/域名/模型名触发 sampling/thinking 改写；无格式 custom tools；原始 type 分派、
permissive Chat fallback；未文档化 provider 形状。原生工具 search/custom/replay 已有 SDK 类型，
不能以“SDK 缺少”保留 JSON。Chat custom stream 的 SDK 类型缺口已测，但当前本地 function
路径没有证明必须使用它，因此不列为手写例外；若后续新增需求，先补真实协议证据。

## 5. 待删除实现与调用方

保留的是内部事件、领域累计与历史兼容；下表按职责删除，不能按物理行数整文件清空。

| 当前文件/入口 | 生产消费者 | 迁移后处理阶段 |
| --- | --- | --- |
| `models/src/reqwest_transport.rs`、`sse.rs`、`transport.rs` 的 SSE EventSink/MockTransport wire 机制 | `ModelClient::stream_attempt`、三个 WireCodec；GET 还供 discovery/balance，Files供图片缓存 | P1 接 SDK；P2—P5 消费者逐个迁移，P6 删除推理发送/拆帧。余额用途先收敛，不能直接删到断功能 |
| `models/src/protocol/responses/request.rs` | ResponseRequest Serialize / ResponsesCodec | P2 直接构造 SDK 命名 variant，删除 Value overlays、tools/input 手拼、特殊图片字段剥离 |
| `models/src/stream.rs` | ResponsesCodec::decoder → ResponseAccumulator | P2 删除 raw JSON/type 路由；保留必要的 typed item 身份和增量累计到现有输出事件 |
| `models/src/stream/stream_text.rs` | 上述 accumulator | P2 保留语义顺序/段落索引，消除 raw Value 字段和无身份旧 wire 宽松推测 |
| `models/src/stream/stream_terminal.rs` | 上述 accumulator | P2 用 SDK terminal types，删除二次 wire schema 校验；仍要求运行终态恰一次 |
| `models/src/stream/stream_sequence.rs` | 上述 accumulator | P2 将 sequence 校验接 typed event；不改变持久化 run_events sequence 所有权 |
| `models/src/stream/stream_metadata.rs` | 上述 accumulator / 诊断事件 | P2 从 SDK typed response 提取安全标识，保留现有标识过滤，删 raw Value 抽取 |
| `models/src/stream/stream_tool_search.rs` | 原生工具与延迟发现投影 | P2 用 SDK ToolSearch Call/Output 与 execution 类型，宿主注册/审批不交给 provider |
| `models/src/chat_completions.rs` | ChatCompletionsCodec、Response→Chat 转换、历史与 usage | P3 删除先手拼再 round-trip、双解码、provider 隐式参数分支；E1 单独有限类型处理 |
| `models/src/messages/{request,stream,usage}.rs`、`protocol/messages.rs` | MessagesCodec 与 Request→Messages 转换 | P4 删手拼正文、raw Value 预解析及自写 Messages SSE；保留 typed block 累计和 usage 投影 |
| `models/src/client/files.rs`、`file_references.rs` | Responses/Chat 图片准备、AppCore DeepSeekImageFileCache | P5 SDK Files与显式上传能力；移除通用 prefix/TTL/路径特判与未经声明的上传/fallback，保留历史引用兼容读取；不删用户远端文件 |
| `models/src/discovery.rs` | `app-core/src/harness_model_service.rs` 列模型/测试连接 | P5 SDK models API与分页；清理手写 ModelsResponse、协议 URL 猜测；已有显式模型配置不能丢 |
| `models/src/client.rs`、`client/request_body.rs`、`protocol.rs`、`protocol/{responses,chat_completions,messages}.rs` | 统一协议工厂、准备/采样/发送/错误 | P1 仍为唯一分派边界，逐阶段移除 wire 发送/decoder 职责，不能再生成第二套运行工厂 |
| `models/src/{sampling,thinking,capability,tokenizer}.rs` | 模型请求准备、token预算、显式模型能力 | P3/P5 清除名字推断和隐式改参；保留显式能力数据、既有预算/计量契约，E4 单独治理 |

以上覆盖原核查 13 文件，补上 Messages、工厂、DTO 和辅助消费者。`models` 简写
`crates/deepagent-models`，`app-core` 简写 `crates/deepagent-app-core`。

跨层消费链必须同步验收：

| 入口 | 核对到的生产边界 | 不得丢失 |
| --- | --- | --- |
| 主会话/CLI/桌面/Harness | `app-core/src/model_runtime.rs::RunModelPlan::bind` → ModelClient；`runtime/src/model_agent.rs` 调 observed/cancelled API；run_assembler 组装 | registry 选中的模型/凭据、取消、增量顺序、审批、结束事件 |
| 子代理 | `app-core/src/subagent_runner.rs` 的客户端组装 → 同一 ModelAgent，支持已有模型覆盖 | 同样的三协议与能力选择，不能主模型 SDK、子代理走旧 transport |
| 标题/记忆/摘要/审核 | `session_title.rs`、`session_memory.rs`、`context_summary_audit.rs`、`context_runtime.rs`、`command_guard_llm.rs`、`stall_classifier.rs`；通过现有客户端或 tracked call | 各自预算/取消、只记一次 usage，不能靠仅替换主循环漏掉辅助请求 |
| 画布/规划/工作流 | `canvas/canvas_model_gateway.rs`、`runtime/src/workflow/agent.rs`、ModelAgent规划链 | 沿现有 provider seam；画布其他图像/资源 HTTP 不可误删为旧推理传输 |
| 模型管理/余额 | `harness_model_service.rs`、Tauri/CLI调用其共享服务 | SDK 列表分页、状态、凭据作用域；余额专属API隔离 |
| 历史/恢复/计费 | `core/src/response_item.rs::ResponseItem/ResponsesReasoningReplay`、`models/src/responses.rs`、`models/src/usage.rs`、`app-core/src/call_usage.rs` 与运行事件 | signature/encrypted replay/call ID、旧历史能读；不重发历史请求或重算已记账 usage |

## 6. 验证与红测试证据

测试目录：`tests/sdk-protocol-p0`。这是独立测试工程，**本地设计**仅用于隔离 feature 并
复现 SDK HTTP 行为；不注册新运行/传输服务。没有使用用户 API Key、真实模型或生产数据库。

绿色测试 21 项：18 HTTP + 3 类型，全部通过。
HTTP 覆盖三 SDK API、URL/auth、分包、增量、终态/usage、默认与禁用重试、真实 multipart
上传/删除及模型列表、drop 关闭空闲连接、signal阶段、总timeout/外部idle预算、显式代理、
禁redirect、error头观察，以及已确认的 cache/5xx 丢失行为。

两个**生产行为红测试**在真实 ReqwestTransport + 本机HTTP上都失败，原始 Cargo exit=101：

```text
production_must_reject_chat_envelope_rejected_by_sdk ... FAILED
  P0 gap: malformed Chat accepted as a successful response
production_must_report_unknown_responses_instead_of_silent_success ... FAILED
  P0 gap: unknown event silently discarded before successful terminal
test result: FAILED. 0 passed; 2 failed
```

不是源码字符串断言或故意 panic；断言是迁移后的目标行为。默认 ignored 避免 P0 把正常
测试门禁永久置红，专用脚本显式运行并验证恰为这两个缺口；P2/P3 修好后取消 ignored。
SDK 绿色测试用同类 malformed/unknown 输入确认 SDK 会报错，旧入口实测成功，构成对照。

运行方式、前提和日志路径见测试 README；执行 `run.ps1` 可重复全部证据。
原始本地日志默认在 D 盘临时目录，不提交运行日志。

限制：没有运行生产三协议端到端、桌面 UI、真实中转/供应商认证、重启恢复或 workspace
全量构建；本轮生产代码未变。这些仍属于 P1—P6，不能用 P0 探针替代。
Windows 红测试链接出现 LNK4098（LIBCMT 默认库冲突）警告，二进制正常运行；不通过
强制 linker flag 掩盖。

最终命令记录：

- `./tests/sdk-protocol-p0/run.ps1`：exit 0；21 项绿色通过，2 项指定生产红测试失败，
  后者原始 Cargo exit 101，被脚本核对为预期缺口；日志 `green.txt`、`migration-red.txt`。
- `cargo fmt --manifest-path tests/sdk-protocol-p0/Cargo.toml -- --check`：通过。
- `cargo clippy --manifest-path tests/sdk-protocol-p0/Cargo.toml --target-dir D:/code/DeepAgent-Studio/target --target x86_64-pc-windows-msvc --offline --locked --tests --no-deps -- -D warnings`：通过。
- 验证环境：Windows MSVC，`rustc 1.100.0 (0ef1bc386 2026-11-09)`。


## P2 后续确认的最小类型/依赖缺口（E5/E6）

- E5：现有持久化 CustomToolCall 仅存 call_id/name/input；SDK 的共享输入/输出类型要求 id。
  不生成假的 provider item id，仅允许历史输入省略空 id，宿主调用身份/索引仍有校验。
  现有 ResponseDefaults.user 是显式用户配置，SDK CreateResponse 无同义字段；新增可选字段，
  不映射为 safety_identifier 或缓存 key。现有 tool_search_output(ok=false) 生成 failed，
  SDK 输入状态不含该值；增加仅该输入使用的状态枚举，保留失败，禁止伪装 completed。
  来源为当前锁定 SDK response.rs、core response_item.rs 及已存在的用户配置类型；
  responses_sdk_http 已覆盖实际请求和历史续接。删除条件见 vendor/model-sdks/README.md。
- E6：SDK 使用的 eventsource-stream 0.2.3 在 BOM 上 panic，末尾单独 CR 丢帧，非法 UTF8
  持续缓冲到 EOF；完整 HTTP byte-by-byte 回归复现。修复受控上游依赖中的边界，不在应用
  内手写新 SSE/UTF8 解析器。锁定发布包 SHA256、差异补丁与删除条件在 vendor 记录。

这些是 P2 新的测试证据，未扩大成通用 JSON overlay、供应商规则或第二条传输链。

## P2 真实验收补充缺口（E7）

用户授权的 LaySoAi Responses 流在文本增量后发送 `response.metadata`，锁定 SDK 缺少该
variant，实测 HTTP200 后 sdk_decode_error。本地 Codex 的 SSE 实现和端到端测试明确支持
此事件。HTTP 红测试复现，再补 SDK 有限命名类型及 EventType；必填身份/序号/object payload，
metadata 内容为 opaque map，不手写解码、不过滤其他未知事件、不引入 provider 特判。
应用只投影脱敏事件摘要，沿用身份/顺序/终态约束，不把元数据视为完成或权限信号。
补充后 HTTP 专项20项及 Responses 真实生产短文本验收通过；来源差异及删除条件见 vendor
README，三协议真实测试边界见 P2 报告。

## P3 已验证的SDK有限扩展

E1有限扩展已落在同一SDK类型：thinking、assistant reasoning回传及非流式响应reasoning、cache hit/miss和两个已有
中断finish。原来“缺字段”的类型/HTTP探针已改为验证字段保留，未知字段/未知finish继续拒绝。
没有新增user_id、任意effort字符串、域名参数改写或手拼成功DTO。

E8：独立HTTP红测证明SDK把无DONE的EOF隐藏为None，无法维持原工具提交边界。仅SDK Chat
流增加DONE完整性及UTF8错误分类，应用继续消费SDK类型；上游提供等价能力后删除。
E9：独立HTTP红测证明HTTP200流内error丢失code；仅SDK错误分支使用已有WrappedError/API错误
类型，不是另一条成功解析链，不新增网络请求。

证据、约束和删除条件在vendor README及[P3记录](2026-12-07-sdk-protocol-p3.md)。
P0两项生产迁移红测试现均进入普通绿色回归；run.ps1不再接受预期失败作为成功。
