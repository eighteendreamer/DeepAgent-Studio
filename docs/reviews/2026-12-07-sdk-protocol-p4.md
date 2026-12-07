# P4：Harness Messages SDK 替换

范围：Harness 的 Messages 推理链。画布的独立模型管理、设置数据库、默认供应商与权限配置未修改。
SDK 仍固定为 anthropic-sdk-rs 0.74.0 / `16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7`。

## 实现边界

调用链为 `MessagesCodec → MessageCreateParams → Messages::create_stream →
MessageStreamEvent → MessagesAccumulator → 现有 Response/DeltaObserver`。
HTTP、认证、请求编码、SSE 拆帧及事件解码属于 SDK；`deepagent-models` 保留领域投影、
块身份检查、工具参数累计、用量和终态约束。没有复制第二套客户端到 vendor。

- 请求直接构造 SDK 的消息、文本、图片、thinking、tool_use/tool_result、工具和选择类型。
  删除 `Vec<Value> → SDK` round-trip、flatten Wire wrapper、原始请求覆写和补造 patch 对象。
  SDK 的 `ToolResultContent::Blocks` 本身是 `Vec<Value>`；这里只序列化 SDK 自己的
  `ContentBlockParam`，没有重新定义内容块 schema。工具参数和 JSON Schema 仍是领域 JSON。
- 流累计只消费 SDK 事件。删除原始 JSON 预解析、按 type 二次分派及 raw usage 提取。
  删除三协议工厂的 `StreamDecoder` 和客户端最后的 `stream_attempt`。
  已迁移协议没有“SDK 失败回退旧发送器”的入口。
- 删除 Messages 按域名自动插入 `/anthropic`、自动 cache_control/TTL/锚点和工具排序规则。
  已有配置允许根路径带或不带 `/v1`，适配后由 SDK 追加 `/v1/messages`；网关前缀保留。
  SDK 使用 `x-api-key`，不再叠加旧推理路径的 Bearer 兼容头。
- Messages 的 thinking 形状、可用 effort 和默认 effort 读取显式声明，移除模型名/域名猜测。
  `enabled` 没有 budget 的旧扩展及 SDK 不支持的 effort 会在发送前报错。
  显式 `budget` 模式继续使用既有领域预算映射，最终发送 SDK `ThinkingConfig::Enabled`。
  显式 user、采样和 JSON Schema 输出使用 SDK metadata/output_config 字段。
- 工具块关闭只校验参数；收到有效 `message_stop` 且 stop_reason=tool_use 后才发布完成调用。
  多块按 SDK index 独立累计，移除旧宿主“上一块必须先关闭”的限制；交错增量和逆序关闭
  仍按块开始顺序交付。依据 SDK `lib/message_stream.rs::accumulate_event` 的索引语义。
  EOF、长度截断和错误不会提交工具。普通 EOF 使用统一 `response_stream_incomplete` 分类，
  由现有内核重试，SDK 重试仍为 0；取消继续使用原来的运行取消源。
- SDK Usage/MessageDeltaUsage 的省略字段保留上一快照，缓存读/写参与原有计费，负数及溢出报错。
  原 SDK 未定义的 `output_tokens_details.thinking_tokens` 不再经手写解析读取，领域独立思考
  token 数保持 0；thinking 文本和 signature 正常保留。未新增 provider 特定 usage 扩展。

## 必要 SDK 缺口

先用真实本机 HTTP 红测复现，再修改固定 SDK：

| 缺口 | 失败证据 | 有限修复 |
| --- | --- | --- |
| E10 流内错误变成 Connection | `event:error` 的 overloaded_error 被分类为 Transport；SDK schema 错误还含原始事件 | SDK 自己的错误事件分支返回有限 Stream 错误；应用仅复用已有安全错误分类。事件 schema 失败不含原文 |
| E11 非法 UTF-8 被接受 | 0xff 被转成“�”，返回成功 Response | SDK 原有拆帧器做 strict UTF-8 检查，保留已解码前缀，并区分待续码点与 EOF 截断 |

必要性、回归及删除条件见 `vendor/model-sdks/README.md`；
`patches/anthropic-sdk.patch` 已按固定上游重新生成。
审计核对 async-openai 269、Anthropic 87、eventsource-stream 8 个文件；未更新 SDK 版本。

## 验证记录

红测记录位于 D 盘临时测试目录 `D:\DeepAgent-TestTemp\sdk-p4`：
`red.log`、`green3.log`、`utf8-red.log`、`focused4.log`。
它们分别验证了生产未用 SDK、SDK 丢错误分类、非法 UTF-8 被错误接受、EOF 被误分类的问题。
测试仅使用合成内容和凭据，未读取用户会话作为请求内容。

Windows `x86_64-pc-windows-msvc` 实测，Cargo 使用 `--offline -j 1`，构建及临时目录均在 D 盘：

| 检查 | 结果 |
| --- | --- |
| 模型层 lib 单元测试 | 279 通过，见 `models-final.log` |
| 三协议 HTTP、工厂、声明、生命周期等 12 个集成目标 | 首轮 104 通过、2 个旧错误格式断言失败；已迁到 SDK 错误合约并在下列 workspace 回归通过 |
| `cargo test --workspace … --test messages_sdk --test chat_sdk --test responses_sdk --test sse_utf8` | 6 个目标、24 通过；包括两项 UTF-8 回归及三协议 Agent 生命周期，见 `workspace-protocol-tests.log` |
| `cargo test --workspace … --test messages_stream --test messages_sdk_http --test messages_images --test messages_client --test messages_http --test messages_sdk` | 最终 6 个目标、37 通过，包括新增交错块和同源跳转检查，见 `messages-final.log` |
| `cargo clippy -p deepagent-models --all-targets --features http … -- -D warnings` | 通过；依赖自身仍打印既有 eventsource-stream warnings |
| `cargo check --workspace --offline --target x86_64-pc-windows-msvc -j 1` | 通过，包含 AppCore、Harness 协议和 CLI；见 `workspace-check.log`。仍有既有 unused_dependencies 等 warnings |
| `cargo fmt -p deepagent-models -- --check`、新增 runtime 测试 rustfmt | 通过 |
| `cargo fmt --all -- --check` | 未通过：既有 SDK 格式差异，且 runtime-only Anthropic snapshot 的 `lib.rs` 引用了未携带的 `tests/support/child_env.rs`；未借 P4 修改无关打包/格式 |
| SDK 来源审计 | 364 个文件核对通过；补丁已重新生成 |

原有裸 ModelAgent 测试配置未提供 Messages 必填 max_tokens，新增夹具已显式提供 128，
没有在生产层猜一个默认值。多块交错红测见 `interleaved-red.log`；移除宿主额外串行限制后转绿。
补丁文件的空白 context 行是 unified diff 的语法；源码执行普通 diff 检查，生成补丁另按
保留该语法的 whitespace 配置检查。

本轮未跑完整 workspace 全部测试、付费真实供应商请求、Tauri 桌面或冷启动验收。
未改 UI/桥接契约，因此未重复前端构建。上述专项通过不代表 P6 完整验收完成。

## 后续范围

P5 继续迁移模型发现/Files 及其旧认证，清理通用 capability/sampling/thinking 规则。
P6 再删除仍被管理接口消费的旧 HttpTransport/SSE 和依赖，完成全部调用方、真实供应商及桌面验收。
本阶段没有为了删除文件而破坏这些尚未迁移的消费者，也不把专项测试通过称为全系统验收通过。
