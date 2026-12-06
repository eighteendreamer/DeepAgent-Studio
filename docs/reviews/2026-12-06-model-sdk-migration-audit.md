# 模型 SDK 迁移现状核查

日期：2026-12-06。范围：`deepagent-models` 的 Responses/Chat 请求、流解码、
HTTP/SSE、Files、模型发现，以及 AppCore 的真实调用入口。只核查，不改业务代码。

## 结论

用户要求的 SDK 接口替换没有完整完成。目前是“SDK 类型层 + 项目自己的 HTTP/SSE +
手写协议投影和解码”，不能表述为已把 Responses/Chat 接口全部换成 SDK。

`async-openai-macros` 是 `async-openai` 的过程宏子 crate，负责生成 BYOT 等方法，
不是独立的 Responses/Chat HTTP 客户端。应迁入的实际入口在 `async-openai`：
`Responses::create_stream` 和 `Chat::create_stream`。这里的名称澄清不改变用户要求。

当前 `crates/deepagent-models/Cargo.toml:22` 只启用 `response-types`、
`chat-completion-types`，没有启用对应 `responses`、`chat-completion` API 功能。
生产模型模块只有两处 `async_openai` 直接引用：Responses 请求投影与 Chat 请求/响应投影；
未发现 SDK Client/Responses/Chat 请求方法调用。实际 HTTP 仍走 `ReqwestTransport`。

## 六组尚需治理的实现

下表数量为指定文件在首个 `#[cfg(test)] mod tests` 之前的物理行数，含注释、空行及
少量 cfg(test) 辅助声明；排除独立测试文件。不等于可删除代码量，也不是“旧代码占比”。

| 链路 | 核查文件 | 区段物理行数 | 当前状态 |
| --- | --- | ---: | --- |
| Responses 流解码 | `stream.rs`、`stream/stream_text.rs`、`stream/stream_terminal.rs`、`stream/stream_sequence.rs`、`stream/stream_metadata.rs`、`stream/stream_tool_search.rs` | 1670 | 6 文件，按 serde_json::Value/type 手工分派、取字段、累计；未使用 SDK ResponseStreamEvent 作为主解析入口 |
| Responses 请求 | `protocol/responses/request.rs` | 287 | SDK CreateResponse/Item 部分接入，再覆写 input/tools/reasoning/user；仍有手工 provider 形状 |
| Chat 请求与流 | `chat_completions.rs` | 1111 | 先拼 JSON 再 round-trip SDK 请求类型；标准 chunk 走 SDK，反序列化失败则退回手写 delta/tool-call 投影 |
| HTTP/SSE | `reqwest_transport.rs`、`sse.rs` | 904 | 2 文件，HTTP、multipart、错误读取、SSE 拆帧由本项目实现，没有调用 SDK 的 HTTP 请求入口 |
| 图片 Files 与缓存 | `client/files.rs`、`file_references.rs` | 730 | 2 文件，上传、file-api- 校验、TTL、失效回退手写；还依赖 transport 内的手写上传响应结构 |
| 模型发现 | `discovery.rs` | 166 | 手写 GET/models 与 ModelsResponse；有显式 DeepSeek 便利构造和 Messages 路径适配 |

合计核查到 **13 个文件、4868 行上述区段**。它们混合了需要迁走的协议职责和需要保留的
运行时职责；不能整片删除后重新实现内核。`chat.rs` 的应用级请求、
`responses.rs` 的历史工具配对、AppCore 的凭据和图片缓存入口还在表外，需配套更新。

## 截图具体是哪条链

`reqwest_transport.rs` 的 `upload_file_inner` 当前手工构造 multipart、反序列化
`FileUploadResponse { id, expires_at }`，错误消息固定写 DeepSeek Files。
这不是 Responses 文本请求的解析器，也不能仅凭错误文字认定模型请求被发往 api.deepseek.com。
它使用 `FileUploadRequest.url` 和相应凭据，URL 来自当前 ModelConfig 的 base_url 派生。

但这里存在实际适配边界问题：

1. `model_runtime.rs::RunModelPlan::bind` 为每个运行模型客户端都绑定 `DeepSeekImageFileCache`。
2. `client/files.rs::prepare_file_references` 只检查 transport 支持上传、cache 存在以及图片是
   data URL，没有检查当前供应商是否支持 DeepSeek 的 Files 合约。
3. `files_base_url` 会剥掉末尾 `/v1` 后拼 `/files`；这不能直接当作所有供应商的 Files 路径。
4. `file_references.rs::valid_file_id` 只接受 `file-api-` 前缀，且 resolve 对过期时间有
   DeepSeek 特定约束。标准 file-* 引用不能直接共用这条规则。
5. 失败后会发 `deepseek_files_upload_fallback` 警告并回到 inline 图片；兼容回退不能证明
   之前不必要的上传尝试符合当前供应商能力。

以上是代码链路确认；本轮未向任何 Files 服务上传真实用户图片，未做生产行为复现。

## 不应混为“早期遗留”的部分

- 已配置的主模型路由在 `model_runtime.rs::resolve_run_model` 中直接构造 ModelConfig，
  base_url/wire_mode 来自 registry，未调用 ModelConfig::deepseek 兜底主路由。
- `ModelConfig::deepseek/deepseek_chat`、`ModelDiscovery::deepseek` 是显式供应商便利入口，
  保留它们本身不等于所有模型都走官方 DeepSeek 地址；命名/构造方式可在后续清理。
- `sampling.rs`、`thinking.rs`、`tokenizer.rs` 的部分逻辑是按模型或供应商选择的参数、
  reasoning 与精确 token 计量，不是 HTTP 客户端。不能因为换 SDK 就删除模型差异。
- 官方余额、官方搜索与凭据作用域也属于供应商适配，不能用通用协议替代语义。
- `lib.rs`、Cargo 描述及多处注释仍将整个 crate 称为 DeepSeek-native，确实已经失真。

辅助搜索统计：模型源文件前述区段中有 23 个文件、172 行含 DeepSeek 标记，包含命名、
注释和合法供应商差异；这个数字仅用于排查，不作为应删除数量。

## 历史证据

- `77b40183`，2026-05-30：stream/transport 文件历史起点是项目早期框架。
- `35ed2938`，2026-08-13：早期 DeepSeek Chat → Responses 迁移。
- `48403607`，2026-08-21：Chat provider 适配文件出现。
- `15d39a37`，2026-11-11：新增截图中的 DeepSeek 持久图片引用与上传逻辑，非最初框架代码。
- `b7789a49`，2026-11-19：Responses 请求接入 SDK 类型；没有切换 HTTP 和流解析。
- `d61268b8`，2026-11-23：Chat stream 接入本地 async-openai fork 类型；保留手写回退。

这些是文件/提交历史，不意味着当前文件的每一行都来自最早提交。

## 后续迁移应如何收口

1. 以现有协议工厂为唯一分派边界，将 Responses/Chat 的标准请求与事件解码移入 SDK API。
   复用现有 AgentKernel、DeltaObserver、事件持久化和审批，不新建第二套模型运行链。
2. 将 SDK stream 投影到现有增量事件。内核的工具配对、语义累计与归档可以保留，
   不再由两套解析器同时解释同一标准 wire；对 SDK 尚未支持的字段/事件显式扩展或报错。
3. 供应商扩展在 adapter 中有明确选择依据，不能让 DeepSeek 的字段和校验成为通用默认。
4. Files 走供应商能力明确的接口，标准 Files 可使用 SDK 类型/API，DeepSeek 特定路径、
   file ID、TTL 留在其 adapter；未声明支持时不自动尝试该合约。
5. 将当前统一取消、超时、响应大小、错误元数据与有界重试迁入 SDK 可扩展的传输边界，
   核实 SDK 自带重试，避免内核三次乘 SDK 多次的隐藏重试放大。
6. 最后删除被替代的协议分支、类型与错误命名。历史数据做兼容读取，不因清理旧 wire
   格式而丢失 reasoning、tool call 或已发生的 usage。

这是迁移建议，不是本轮已经实施的代码变更。开始实现前还需验证 SDK 对现有事件、
中转扩展、取消与超时的支持；不能仅启用 Cargo feature 就宣布替换完成。

## 验证

- 搜索了生产调用入口、Cargo features、SDK 子 crate/API、协议生产方和消费方，以及 Git 历史。
- `cargo test -p deepagent-models --features http --target x86_64-pc-windows-msvc --offline --test responses_sdk --test protocol_factory -- --test-threads=1`：7 项通过。
  测试证明当前是类型投影和扩展保留，并非 SDK HTTP 接口已接管。
- 只新增本报告，未更改业务实现、依赖、用户数据或模型配置，也未重启应用。
