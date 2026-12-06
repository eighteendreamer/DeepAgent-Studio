# P3：Chat Completions SDK 生产迁移

本轮范围：完整替换现有 Chat 生产请求、发送和流解码，保留 ModelClient、WireCodec、
ModelAgent、CallUsageObserver、运行时重试、取消与工具 attempt 所有权。Messages 和管理API
仍按 P4/P5推进，没有修改权限、沙箱、数据库模型选择或前端。

## 最终链路

`ResponseRequest / ChatCompletionRequest → ChatCompletionsCodec → SDK命名请求/消息/工具类型
→ 既有SdkRuntime → async-openai Chat::create_stream → SDK chunk → ChatCompletionAccumulator
→ 原有Response / ModelStreamEvent / ModelAgent`。

原有 native Chat API仍能在不同默认WireMode客户端上显式调用；公开stream_sdk保持协议一致性
检查，内部native入口明确选协议并复用同一SDK运行时，不新增客户端、运行存储或重试链路。

删除：手拼ChatWireRequest/ChatMessages、JSON→SDK→JSON→重新插入扩展的round-trip、SDK失败
后raw Value宽松成功解析、域名决定max_tokens/user_id/thinking、按供应商限制强制tool_choice、
伪造工具ID/名称、畸形参数伪装JSON成功，以及原client/files.rs整套自动上传/失效后内联重发链。
该文件是最后一条推理发送回退的所有者；独立Files管理/缓存模块仍供P5审查，未删除用户远端文件。

- 标准字段统一SDK `user`、`max_completion_tokens`、response_format、top_logprobs/logprobs；
  `max_tokens`公开builder名保留源码兼容，其含义是域内输出预算，不再按域名换wire字段。
- 从现有显式模型能力表读取effort映射、thinking格式和输出上限；不在Chat codec按模型名推断。
  `with_reasoning_effort`只设置effort；独立thinking只有显式toggle或声明提供时发送。
- 消息/工具直接构造SDK enum/struct。配置中的schema/tool_choice JSON经SDK类型校验；这不是
  先拼整个请求再round-trip SDK。强制函数不额外注入parallel_tool_calls=false。
- 文本、refusal、reasoning、并行function、历史tool result、JSON Schema、图片/data URL及
  显式SDK file对象均有投影。原生custom流无已证明支持，明确拒绝，不能伪装成function。
- 仅一个候选：拒绝多个choice或非零choice index，避免混合互斥回答/工具计划。ID/model身份
  变化、工具ID/name冲突、重复工具ID及非法参数失败；全部参数验证后才发布完成事件。
- 必须收到finish_reason及SDK确认DONE后才提交工具/Finished。length/content_filter/aborted/
  insufficient_system_resource保留文本及usage，均不把未完整工具交给执行器。
- 已SDK解码的usage先交原观察者，即使后续失败也保留计费；一次usage snapshot只上报一次，
  raw_usage只保留白名单数值。SDK拒绝整个未知/畸形chunk时不再从raw JSON抢救usage。
- parse_chat_usage改为严格SDK解码并返回Result，唯一跨crate消费者canvas已同步；embedding
  按其input-only契约单独投影。没有为缺字段推理响应补零或恢复宽松解析。

## SDK例外与来源

同一受控async-openai 0.43.0，固定上游commit/许可证不变，没有新增SDK包或修改Cargo registry。
AppCore测试显式复用已锁定的reqwest0.13/http作为dev依赖，以注入原生SDK执行器，不扩大生产依赖。

- E1：SDK有限类型补thinking、assistant reasoning replay、cache hit/miss与两个已有中断原因。
  依据P0类型/HTTP探针、现有历史/计费/H144需求及官方
  [Chat API](https://api-docs.deepseek.com/api/create-chat-completion)。本轮直接取得官方页面并确认
  reasoning_content、prompt_cache_hit_tokens、aborted、insufficient_system_resource字段存在。
  SDK优先级不变，没有user_id、自由effort字符串或provider名判断。选择受控SDK最小类型扩展，
  避免BYOT复制整套请求/usage/chunk DTO；上游支持后逐项删除。
- E8：红测`SDK must not hide a missing [DONE]`复现原SDK普通EOF=成功None；在SDK原有SSE
  循环区分DONE/EOF，Chat EOF返回UnexpectedEof，应用仅映射既有transport失败分类。SDK提供
  InvalidUtf8区分非法字节与EOF半码点；拒绝把SSE parser错误原文写入诊断。
- E9：红测复现HTTP200流内error丢provider code；仅SDK错误分支使用已有WrappedError，返回
  原ApiErrorResponse，保持HTTP200及真实request ID，没有宽松成功解析或发送重试。

所有例外均在vendor README登记类型边界、测试与删除条件，并重新生成来源补丁。
应用没有新增SSE parser、UTF8处理或成功响应wire DTO。

## TDD与验证证据

日志仅放 `D:/DeepAgent-TestTemp/sdk-p3/`，测试内容合成；不提交Key、模型正文或运行日志。

- 初始生产HTTP 6项：1通过、5失败。红测覆盖畸形envelope被接受、标准参数被拒绝、工具身份
  冲突/畸形参数被放行、usage含未知私密字段、缺结束原因仍完成。文件`red.txt`。
- SDK EOF及流内error独立红测：`sdk-eof-red.txt`、`in-band-red.txt`。补原生SDK后同场景转绿。
- 新HTTP专项覆盖UTF8/SSE共享边界、拒绝未知finish/choice/身份、并行工具原子提交、截断不执行、
  图片不自动上传、JSON Schema、取消后保留计费、HTTP错误分类；负面夹具不补字段或修复输入。
- 旧正面夹具在测试producer里补齐SDK必填字段，删除只证明被替代的自动Files回退的反向测试；
  新增内联/显式文件测试并在HTTP验证只发送一次。SDK HTTP fixture保留原始事件，不自动修复
  schema负测；P0两项迁移红测试均进入普通回归，脚本不再把失败当成功。
- 原用户提供的LaySoAi Key仅本次进程stdin读取，未写源码、数据库、日志，不修改模型配置。
  `sdk_live --protocol=chat_completions --model=gpt-6.1-sol`已改走生产stream_response_observed：
  13个内部观察事件、首事件3506ms、总3507ms，精确marker/Stop/usage通过。
  这是短文本验收观测值，不是性能保证或桌面展示验收。

兼容性：保留域内builder、历史与模型注册；wire统一SDK标准字段，原来依赖隐式user_id/
max_tokens改写或畸形SSE成功容错的服务需遵循所选协议合约，不再自动探测重发。
自定义legacy HttpTransport执行Chat必须显式提供SDK runtime，禁止静默丢代理/TLS策略。

## 交付边界

本轮未重启桌面、未做UI交互；没有Tauri command、事件payload或前端类型变化。
P4 Messages旧路径断言及P5辅助API/全局能力推断治理仍独立记录，不通过顺手改动美化门禁。
完整workspace非筛选测试和桌面UI验收未完成，仍属于P6，不能以专项替代。

已完成的命令与结果（Windows MSVC；产物复用D盘target）：

- `cargo test -p deepagent-models --features http --target x86_64-pc-windows-msvc --offline --no-fail-fast`：
  485通过、1失败、8忽略。唯一失败为P1/P2已记录的旧Messages端点断言
  `/anthropic/v1/messages` vs `/v1/messages`。包含13项新增Chat真实HTTP专项全部通过。
- `cargo test -p deepagent-runtime --test chat_sdk --test responses_sdk --target x86_64-pc-windows-msvc --offline`：
  10项通过（Chat5、Responses5），涵盖工具提交/中止、EOF重试草稿重置、畸形协议不重试和计费。
- `cargo test -p deepagent-app-core --features keychain,web --lib canvas_provider_usage ...`：
  4项通过，包含canvas工作流计费消费方。
- `cargo test -p deepagent-app-core --features keychain,web --lib call_usage::tests::chat_ ...`：
  原有7项通过，覆盖主循环/辅助调用/工作流、真实临时文件写入、取消、预算、持久化账本与冷启动恢复。
  旧Transport测试替身改为注入SDK原生HttpExecutor，仍经过同一AgentKernel和finalizer；取消测试
  等到已观察的chunk事件再取消，未靠固定延时制造成功。
- `./tests/sdk-protocol-p0/run.ps1 -EvidenceDirectory D:/DeepAgent-TestTemp/sdk-p3/p0`：exit0，
  23项通过（18 HTTP、3类型、2生产迁移回归）；不再保留ignored红测试。
- `cargo clippy -p deepagent-models --features http --all-targets --no-deps ... -- -D warnings`：通过。
  模型crate格式、P0格式及本轮runtime/AppCore/SDK修改文件专项rustfmt通过。
- `audit-sources.py`核对269个OpenAI文件、87个Anthropic文件和eventsource原发布包hash；
  重新生成SDK差异补丁。第三方已有lifetime/linker及AppCore既有attribute警告保留记录。
- `cargo test --workspace --lib --offline --target x86_64-pc-windows-msvc --no-fail-fast -j 2 sdk_`：
  24项通过、0失败，exit0。此前尝试未加`--lib`的相同筛选命令，在编译大量无关独立集成测试
  程序阶段主动停止（未取得测试结果），再按库范围完成此项；未宣称所有workspace测试通过。
  最终模型Clippy复查exit0。全部临时目录、构建产物及日志均置D盘。


## 画布非流式 Chat 补齐

最终全局扫描发现，CanvasModelGateway 还有独立的手工 Chat JSON/HTTP/响应解析链；仅中央
ModelClient 迁移不足以完成P3。新增红测分别复现画布接受缺少必要字段的响应、SDK非流式消息
丢 reasoning_content。补齐后画布从 CanvasModelRequest 直接构造SDK命名消息、图片及嵌套file
类型，经同一SdkRuntime的 Chat::create 发送并接收SDK完整响应。删除该路径原来的手拼用户
content及choices/reasoning宽松解析；保留原画布候选/预算/账本所有权，不新建客户端协议层。

SDK E1补充非流式响应消息的可选reasoning_content；已有官方Chat合约同样适用，红测及来源
审计登记在受控SDK补丁中。系统默认代理/TLS策略保留；Canvas原来没有外部legacy HTTP注入
接口，不存在把自定义0.12 client静默替换的问题。run作用域共享SDK连接池，临时文件仍隔离。

非流式调用设整体deadline，涵盖响应体及SDK解码；drop future沿原取消链关闭连接。
共享SDK middleware在Content-Length已声明超限时立即拒绝并关闭连接，chunked依旧逐块计数。
画布保留HTTP状态的原候选切换规则；超限、协议畸形、非stop终止均不触发候选重发。
usage先记录一次，再做完整文本/终止校验，length/filter/aborted不会伪装成功。
错误响应SDK不暴露usage时记录一次用量未知，不再从HTTP503等错误体抢救成功响应字段；
这是严格SDK边界的明确变化。错误正文不回显，状态、错误分类及安全上下文保留。
所有正面测试producer补齐SDK必填字段，畸形负测保持原始输入。

增补验证结果见本轮交付记录；先前158项画布初跑在已复现边界失败后停止，不计为通过。


最终增补实测（同一D盘构建目录，无真实配置写入）：

- `cargo test -p deepagent-models --features http --test chat_sdk_http ...`：17通过。
  非流式4项覆盖响应reasoning保留、标准请求字段、单次错误/畸形拒绝、整体deadline与连接释放。
- `cargo test -p deepagent-app-core --features keychain,web --lib canvas::canvas_model_gateway ...`：
  149通过、10既有忽略、0失败；包含新增畸形envelope及不完整终止先记账的回归。
- `cargo test -p deepagent-app-core --features keychain,web --test canvas_scenario_binding_audit
  --test canvas_provider_transaction_tests ...`：29通过、1既有忽略、0失败。
- 最终模型crate全量重跑：489通过、1既有Messages端点失败、8忽略；没有新增失败。
- 最终模型Clippy所有target（`--no-deps -- -D warnings`）通过；本轮修改文件专项格式检查通过。
  SDK来源审计重新通过，生成更新补丁。补丁文件中的单空格空行是unified diff上下文，保留其合法格式；
  除`.patch`外的暂存diff空白检查通过。

- 最终 `cargo test --workspace --lib --offline --target x86_64-pc-windows-msvc --no-fail-fast
  -j 2 sdk_`：26通过、0失败。比初次24项新增两项真实画布SDK回归；这是SDK筛选的库测试，
  不代表整个workspace无筛选测试或Tauri桌面验收。

- 最终Runtime Chat/Responses两组10项、AppCore原有Chat计费/中断/持久化7项复测全部通过。
- 最终P0脚本复跑23项通过、exit0（18 HTTP、3类型、2生产迁移）。所有最终代码已固定后再执行，
  没有以旧结果替代新增画布/共享middleware变更的复验。
