# 模型 SDK 受控源码依赖

这些是第三方 SDK 的 **runtime 源码快照**，不是 DeepAgent 的第二套协议客户端。
正式依赖不再指向被忽略的 `借鉴/` 目录。原始 MIT 许可证及版权保留在各目录。
未携带上游示例、独立测试套件和非当前 SDK 的云厂商子包；Anthropic 源码内的单元测试
引用 `tests/support/child_env.rs`，该辅助文件按同一锁定提交原样保留，确保模块引用完整。
依赖按普通 library 构建，协议验收在 DeepAgent 的 SDK HTTP 边界执行。
不要把此目录加入应用 workspace；本地修改保持格式规范并纳入下述来源审计。

| SDK | 来源 | 锁定 commit | 版本 |
| --- | --- | --- | --- |
| async-openai / macros | https://github.com/64bit/async-openai | `e4daebb3ef3f4b89df9fbab5fb319bff077dcfce` | 0.43.0 / 0.3.0 |
| eventsource-stream | https://github.com/jpopesculian/eventsource-stream | 发布包对应 `3d46f1c758f9ee4681e9da0427556d24c53f9c01`；包 SHA256 见下 | 0.2.3 |
| anthropic-sdk-rs | https://github.com/Haleclipse/anthropic-sdk-rs | `16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7` | 0.74.0 |

两个 SDK 都由社区维护。eventsource-stream 是 async-openai 使用的社区 SSE 依赖，原作者 Julian Popescu，许可证 MIT OR Apache-2.0，保留发布包中的 Cargo/README 声明。snapshot 使用锁定的上游源码；变化按下表登记，并生成
`patches/*.patch`，避免从数万行第三方代码中猜本地修改。

| 本地变化 | P0 缺口 | 测试/删除条件 |
| --- | --- | --- |
| O Chat、Responses 与 A Messages 的 `usage` 独立解码 | 2026-12-20 的三协议 HTTP 回归复现异常统计导致有效回答被拒绝。仅对统计字段容错，缺席、null 或结构错误均视为没有快照。A 的 `Message.usage` 与 `MessageDelta.usage` 改为 `Option`，同步 SDK 的流式累积和测试构造 | 三协议 `optional_usage` 和 `messages_stream` 覆盖缺失、错误类型、计数冲突和正常统计。Harness 保留最近一次可信快照，无快照时不生成零用量。上游支持同等可选解码后删除，并复跑三协议 HTTP 与工具完成测试 |
| O Chat 流式分片可缺 id、model、created | 2026-12-20 离线回放 28 个只有 usage 的尾包，锁定 SDK 在 finish_reason 后报缺 id。用 Option 保留缺席，显式 null 和类型错误仍拒绝 | chat_sdk_http 的 sparse_usage_tail 只允许已确认身份和结束原因的空 choices 尾包省略元数据，允许尾包没有可用统计。同一请求 ID 的统计尾包若模型名冲突则丢弃该包，正文身份和 [DONE] 仍严格校验。上游提供等价可选字段后删除 |
| O Responses 的 created_at、输出消息 id/status 可缺，缺 annotations 按空列表处理 | 10 份非流式响应缺消息元数据，20 份流式响应没有时间戳和事件序号。仅在样本覆盖的创建、完成、输出项、内容片段、文本、摘要文本和函数参数事件上允许省略序号，文本和内容片段可缺 item_id。缺席与显式 null 分开处理 | responses_sdk_http 的 sparse 用例和 responses_sequence_contract。Harness 只允许以 response.created 开始且全程无序号的流省略时间戳，按已声明的消息索引绑定缺失的文本引用。编号流保留时间戳和单调性校验。流式消息身份、工具参数事件 item_id、调用身份、终态仍校验。上游支持同等类型后删除并回放三协议 |
| A Models::ModelInfo 增加可选容量、输入模态和 effort 元数据 | P5 真实 HTTP 红测证明锁定 SDK 丢弃系统已有目录字段，且 Models::list 无 BYOT 入口；只补 SDK 类型，不在宿主二次解析响应 | management_sdk_http 原生目录字段与数据映射回归；上游覆盖相同可选字段后删除本地扩展 |
| A ModelInfo 增加可选 supports_tools 和受限的 tool_protocol | P5 本地目录扩展。management_sdk_http 的 p5_catalog 用例复现 Messages SDK 丢失工具开关及预算。仅接收布尔开关、工具引用、更新方式和三项数值限制 | 上游列表支持同等元数据后移除，复跑三协议目录、工具投影和撤回测试 |
| A ModelInfo 增加可选 deepagent_metering.remote_input_count 声明 | P3.5 本地扩展。management_sdk_http 的 p35_discovery 用例复现锁定 SDK 丢失声明，列表没有自定义解码入口。仅映射布尔值，计数仍由原有 messages.count_tokens 发送 | 上游支持同等列表扩展后删除，复跑声明缺失、刷新撤回、计数和协议隔离测试 |
| O Chat E1 有限类型：delta/assistant 的 `reasoning_content`、可选 `ChatThinking`、usage 的 cache hit/miss、两个中断 finish reason | E1：P0探针证明历史及缓存被SDK丢弃；原有H144测试和官方Chat文档规定 aborted/insufficient_system_resource。P3已核对官方文档及固定SDK类型：原SDK无这些类型。保持在同一SDK类型中，避免BYOT复制整套消息/usage定义 | `chat_sdk_http`、历史续接、缓存计费、中断不提交工具；字段只来自显式请求/声明/已有历史，不根据域名或模型启用。user/max_tokens已有标准SDK字段，未补 user_id 或原始JSON overlay。上游提供同义类型并通过相同测试后逐字段删除本地扩展 |
| O stream unbounded queue 改为 16 项有界 queue，保留 drop 监听 | E2，消费者慢时缺少背压 | P1 取消/空闲关闭测试；原生上游支持后删除。事件与错误均 await send，不吞发送 future |
| O 解码错误不存储/记录响应原文 | E2，SDK 自己会输出正文 | malformed/secret 回归；上游提供安全诊断后删除 |
| O Chat `[DONE]` 完整性及SDK流错误类型 | P3 E8：新增红测确认SDK原先把普通EOF和DONE都变成None，无法保留既有工具提交/中断边界。原SDK还把UTF8及传输错误统一变成含不可信正文的String | SDK自己的SSE流增加有限require_done状态，仅Chat post_stream启用；UnexpectedEof、InvalidUtf8 保留明确错误类型，传输/拆帧错误只留静态原因。应用不读取字节、不拆帧、不抢救JSON。缺DONE、非法UTF8、半个码点、取消和共享Responses回归；上游可区分终止与错误分类后删除 |
| O Chat流内错误使用SDK WrappedError解码 | P3 E9：HTTP200后的标准error envelope在原SDK仅报JSONDeserialize，丢server_error code及内核分类；真实HTTP红测已复现 | 仅在Chat chunk类型解码失败的错误分支尝试SDK已有WrappedError，并返回SDK ApiErrorResponse(status200)，无第二份成功DTO、宽松parser或发送重试；应用沿原错误转换保留request ID及脱敏。付费usage已上报不丢失。上游create_stream支持流内API错误并通过相同测试后删除 |
| O ResponseUsage 两组明细改为可选 SDK 类型，缺席时序列化省略 | 2026-12-07 真实 SDK HTTP 红测复现缺 `input_tokens_details` 时解码失败；原有费用／历史契约要求缺少明细仍可读取并保留缺席状态，用户明确选择保留此兼容能力 | `responses_sdk_http` 覆盖两组明细缺席／单组存在／全部存在，费用工具延续及 SQLite 重启比对原样本；宿主仅在数值投影时缺省为零，统计快照的主计数仍必填，负数、溢出或缓存不一致时舍弃该快照，继续处理回答。没有手写解析或按模型特判；上游具备同义可选类型并通过同组回归后删除 |
| O 5xx 也优先按 SDK WrappedError 解码，无 JSON 时只保留安全通用原因 | E3，原 SDK 把 5xx JSON 全文塞进 message，丢 code/type | P0 5xx 回归已更新为保留 code；上游修复后删除 |
| A HttpMiddleware 新增默认恒等 `map_response(Response)`，SDK 发送后、错误/流解码前调用 | E2，原 hook 只有共享引用，无法给 chunked 错误体加字节限额 | P1 三协议 chunked 错误体限额测试；上游提供 owned response hook 后删除。hook 不解析/修改 SSE |
| A 流内错误增加有限 `ApiError::Stream`；事件 schema 错误只保留静态诊断 | P4 E10：真实 HTTP 红测证明 `event:error` 原先一律变为 Connection，丢失 overloaded/context 分类；schema 错误含原始事件正文 | `messages_sdk_http` 的过载、上下文、私密 canary、无 SDK 重试测试。只在 SDK 已有 error-event 分支解码 type/code/message，应用复用统一分类并丢弃不可信原文；不增加第二份成功响应类型。上游保留流错误结构且不记录正文后删除 |
| A typed `SseStream` 在 SDK 自己的拆帧边界拒绝非法 UTF-8，保留已解码事件前缀 | P4 E11：真实 HTTP 红测证明非法字节被 SDK LineDecoder 的 lossy 转换变成“�”，随后错误地返回成功 | `messages_sdk_http` 验证逐字节中文、非法字节、未 EOF 的连接关闭；缺半个码点在 EOF 报 InvalidUtf8，待续码点仍可取消。只增加 UTF-8 检查及有限错误状态，不另造 parser；上游 strict decoder 支持并通过相同测试后删除 |
| eventsource-stream 的 BOM 边界、末尾 CR、非法 UTF-8 提前终止并保留已解码前缀 | P2 E6：sse_http_framing 复现 BOM panic 及 CR-only EOF 丢帧；源码 UTF8 分支会将确定非法字节一直缓冲到 EOF | 保留原 SDK 依赖解析器，仅修上述边界；真实 HTTP framing/UTF8 回归。上游修复并通过相同测试后删除本地依赖。原 manifest 的 dev-only HTTP/examples 依赖未携带，runtime 依赖保持上游定义 |
| O CustomToolCall 的历史输入允许缺 `id`，序列化空 `id` 时省略；保留必填 call_id/name/input | P2 E5，历史 DTO 只存 call_id，SDK 同一类型同时承担输入/输出；不能伪造 provider item id | responses_sdk_http 的 custom/reasoning 历史请求；上游提供可选输入 id 或独立 input 类型后删除。宿主仍验证调用身份及增量 item_id |
| O CreateResponse 新增可选 legacy `user`；不转成 safety_identifier/cache key | P2 E5，已有 ResponseDefaults/ResponseRequest 提供显式 user，SDK 未提供同义字段 | responses_sdk_http 显式 user/cache/sampling 测试；上游提供后删除，或经授权移除旧配置后删除。仅显式配置时发送 |
| O ToolSearchOutputItemParam 使用独立 ToolSearchOutputStatus，补 `failed`，同步 From 转换 | P2 E5，现有 tool_search_output(call_id, ok=false) 持久化失败状态，而 SDK 仅提供三种输入状态 | responses_sdk_http 客户端发现失败历史回放；上游补齐该输入状态后删除。没有扩大普通 message/function 状态枚举 |
| O 新增有限 `ResponseMetadataEvent` variant 及 EventType 实现 | P2 E7，LaySoAi 实测在文本增量后发送 `response.metadata`，当前 SDK 未提供；本地 Codex `codex-api/src/sse/responses.rs` 与端到端测试也明确支持该事件。这是已查证的协议扩展，不宣称公共 Responses 文档已定义完整元数据 schema | HTTP 红测复现中途 sdk_decode_error，补类型后转绿；要求 sequence_number、response_id 和 object metadata，沿用身份/顺序校验，只投影脱敏事件摘要。SDK 中 metadata 为不推断结构的 opaque map，不解析其策略字段、不影响权限、不记录正文；未知其他事件仍拒绝。上游提供该 variant 并通过相同测试后删除本地扩展 |
| 两个根 workspace 仅列实际携带的 runtime packages；移除未携带的显式test/example target声明 | 打包边界 | 不涉及协议；升级时重新生成 |

应用推理只通过原生 `Responses::create_stream`、`Chat::create_stream`、
`Messages::create_stream` 调用。应用 middleware 只做 pool/预算、字节限额及安全元数据；
SDK 序列化、SSE 拆帧、类型解析保持唯一。SDK 本地变化不可扩大成供应商名/模型名特判。

P5 管理接口使用 SDK Models / Files；OpenAI 目录通过官方 BYOT 扩展保留系统的
容量/模态/effort 元数据，Anthropic Models 无 BYOT 时仅在 SDK 类型层补可选字段。
二者都不在宿主预解析原始响应；上传、删除、分页及错误解码由 SDK 负责。

可复核原始 commit 并重新生成变更清单：

```powershell
python vendor/model-sdks/audit-sources.py --openai-source <上游Git检出目录> --anthropic-source <上游Git检出目录> --eventsource-crate <eventsource-stream-0.2.3.crate>
```

脚本用 `git archive <固定SHA>` 比对本目录所有携带的源码、manifest、README 和许可证，
不会写入参考检出。P1 初次核对 O 269 个文件、A 87 个文件；SDK 内部 Rust 变化在 P1 分别为
3 个文件和 2 个文件；P2 另修改 Responses 类型及其 From 转换，详见再生成的补丁，另有 workspace manifest 的打包调整。

升级 SDK 时：先用相同 HTTP 夹具复现缺口 → 比较上游支持 → 删除已覆盖的本地变化 →
重新审查许可证、commit、差异和请求次数。不可自动跟随 main、未经测试覆盖本地改动。

P2 的 eventsource-stream 从已锁定的 crates.io 发布包复制 runtime 源码，SHA256 为
`74fef4569247a5f429d9156b9d0a2599914385dd189c539334c625d8099d90ab`；
审计脚本先验证压缩包 hash，再逐文件比对并生成独立补丁。应用不预处理 BOM、UTF8 或 CR，
也没有新建 SSE parser。需要与两个 SDK 一起运行完整审计；不提供第三个参数会明确提示未审计该依赖。
