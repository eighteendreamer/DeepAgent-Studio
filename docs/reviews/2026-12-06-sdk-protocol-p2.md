# P2 Responses SDK 替换记录

状态：Responses 生产链路替换与专项验收完成。真实供应商验收受现有配置限制，见文末。

## 生产路径

`ModelClient::stream_response* → ResponsesCodec → request::project(CreateResponse)
→ stream_sdk → async-openai Responses::create_stream → ResponseStreamEvent
→ ResponseAccumulator / Items → 原有 Response、ModelStreamEvent、ModelAgent`。

请求直接构造 SDK 命名 variant，避免 untagged InputItem 在反序列化历史时吞成 ItemReference。
没有请求 Value 覆写、原始 type 字符串分派、SDK 事件转 JSON 后送旧 parser，也没有失败回旧传输。
SDK 成为默认可用依赖；不启用 legacy `http` feature 也能运行 SDK 的离线 HTTP 夹具。
SDK 继续复用 P1 的预算、取消、错误元数据、无 SDK 重试和背压约束。

删除的生产代码：旧 Responses 文本/终态/native search wire 解析子模块、cache_audit 原始正文
投影、Responses Files 自动上传/内联回退、Responses 按模型/工具名称改写采样、官方域名过滤
prompt_cache_key。Chat/Messages/管理 API 的旧路径按 P3—P5 保留，未顺手迁移。

- 文本/拒绝、reasoning content/summary/encrypted state、并行 function/custom、原生
  web search/tool search、输入/工具结果图片均经 SDK 类型；服务端原生调用不会当作宿主命令。
- SDK 语义累计只负责身份、索引、顺序和完整性。工具参数完成仍为草稿；终态所有 retained
  item 校验后才发布 ToolCallCompleted/Finished，失败不会发布可执行调用。
- 完成/失败/截断明确区分；有效终态 usage 先交原有观察者，reasoning token 不重复计费；
  SDK 无法解码的整体事件不从 raw JSON 抢救计费，以免恢复第二份 wire parser。
- 缺终态 EOF 为传输错误；schema/身份/sequence 错误不可重试。取消由原有执行上下文发出。
- 当前图片走 SDK inline 或显式 file_id，不自动尝试某家 Files API；标准 Files 管理仍属 P5。
- 未配置宿主投影的原生工具/item/event 明确拒绝，不过滤或伪装成功。
- `project_tool_schemas` 现返回 Result，生产 ModelAgent 传播错误；所有已知消费方同步。

## HTTP 配置边界

默认 ReqwestTransport 通过 SDK 运行环境共享 SDK 连接池；同一个 transport 的多个模型客户端
复用它。旧 reqwest 0.12 的自定义 client/builder 无法无损转移到 SDK reqwest 0.13，必须通过
`with_sdk_runtime` 显式提供 SDK runtime；否则在联网前明确报错，禁止静默丢代理/TLS/timeout。
MockTransport 使用 SDK 原生 HttpExecutor 内存 HTTP 夹具，SDK 独占 SSE/type decoding。
其他嵌入者的自定义 legacy transport 也必须显式接 SDK seam；不自动创建联网客户端。

## 最小 SDK 缺口

E5 三处只补命名 SDK 类型：CustomToolCall 历史缺 id、可选 legacy user、客户端 tool search
失败历史状态；不合成 id，不将 user 偷换 safety_identifier，不把 failed 改成 completed。
E6 修复 SDK 依赖 eventsource-stream 0.2.3：BOM 字符边界 panic、CR-only EOF 丢帧、非法 UTF8
不及时报错。沿用上游 parser/UTF8 解码器，仅修其已复现边界；应用没有新增拆帧。
来源/许可证/发布包 SHA256、补丁、删除条件在 vendor/model-sdks/README.md，audit-sources.py
校验发布包及两个上游固定 SHA 并逐文件生成 patch。没有修改 Cargo registry 的源码。

## TDD 与验证

最初 4 项生产 HTTP 测试 2 绿 2 红：custom tool 缺 SDK format、未知事件被静默忽略。
记录为 `D:/DeepAgent-TestTemp/sdk-p2/red.txt`。随后实际切换生产链路，同一测试转绿。

- 模型完整回归（最终交付版本）：479 通过、1 失败、8 忽略（42 targets）。
  唯一失败为 P1 已记录的旧 Messages `/anthropic/v1/messages` 与 `/v1/messages` 断言；P4处理。
- 5 项新增 runtime 集成已通过：native completion/usage、工具 attempt commit、失败 usage/abort、
  未知事件不可重试、缺终态 EOF 由既有重试/草稿重置接管。模型 SDK 路径没有新建 run store、事件/审批/取消或重试所有者。
- Responses HTTP 扩展测试覆盖分包UTF8、EOF、failed/incomplete、并行工具、身份冲突、原生搜索、
  历史序列化/重开、图片、显式采样/user/cache、敏感字段、request ID、自定义HTTP策略拒绝。
- SDK 原生 HTTP runtime 15项回归、真实 HTTP BOM/LF/CR/CRLF/多行/逐字节拆包验证。
- 旧解析器单元夹具迁移为合法 SDK fixture；原始缺字段/负数/未知事件负测保持失败断言。
  删除旧“按名字硬覆盖采样”、“未知事件忽略成功”等反向验收；没有让生产 SDK 宽松解析。
- `cargo clippy -p deepagent-models --features http --tests --no-deps ... -- -D warnings` 已通过。
- Responses 真实 HTTP 专项19项、P1 SDK runtime15项、SSE HTTP framing2项通过。
- AppCore `--features keychain,web --lib run_capabilities`：18通过、1既有忽略，1860项按过滤器未运行。
- 默认无legacy http feature的模型构建通过；SDK运行时不再依赖旧transport feature；独立runtime SDK集成5项通过。
- `cargo fmt -p deepagent-models -- --check`及本轮runtime/AppCore/example专项rustfmt通过。
- P0 `run.ps1`：exit0；22项正常回归通过（21原探针＋已转绿Responses未知事件），仅余P3
  的 malformed Chat测试仍以Cargo exit101失败，被脚本核对为准确1项已知红基线。
- 完整workspace、完整AppCore/runtime既有测试集及桌面未重跑：本轮运行模型全量与新增
  runtime跨层验收、AppCore消费契约专项；未把这几项等同于全系统门禁通过。P1的workspace
  既有失败仍保留其记录；使用自定义旧HttpTransport的其他历史夹具需按P3—P6继续迁移SDK边界。

所有原始日志留在 `D:/DeepAgent-TestTemp/sdk-p2/`，不提交密钥、模型正文和日志。
本轮未重启桌面、未做UI验收、未跑GPUI。未宣称三协议替换完成；P3/P4/P5/P6仍有工作。


## 真实配置验证与限制

example `model_sdk_p1 --responses-production --provider=... --model=... --execute` 先复制只读
live DB，使用原激活检查、SettingsService、SecretStore与生产 `stream_response`；只在临时
快照里选择指定已有模型，绝不改真实模型注册、协议或选中项。只发送固定合成marker提示。

最初试验临时把当前Chat模型路由切成Responses得到HTTP200后SDK decode error；这不是
一个已配置的Responses路由，不能据此证明正式Responses供应商损坏。该临时协议覆盖已从
example删除，正式入口现在会拒绝错误协议。没有为未知中转事件引入忽略/解析回退。

P2 最初验收时，数据库唯一已启用的原生Responses模型 `deepseek/deepseek-flash`，在凭据绑定阶段返回
`provider deepseek has no API key`，没有发出请求。这是补充验收前的历史限制，不能代表下文
用户提供 LaySoAi 凭据后的结果。已有Chat模型的key不跨供应商借用，也不修改用户账户配置。
P6 的长输出/历史/计费与桌面展示仍需单独验证。

可复测命令（输出仅安全摘要；临时与日志置D盘）：

```powershell
$env:TEMP='D:/DeepAgent-TestTemp/sdk-p2'
$env:TMP=$env:TEMP
cargo run -p deepagent-app-core --features keychain,web --example model_sdk_p1 --target x86_64-pc-windows-msvc --offline -- --responses-production --provider=deepseek --model=deepseek-flash --execute
```

## 用户授权的 LaySoAi 三协议补充验收

用户提供了同一供应商的测试 Key。新增 opt-in example `crates/deepagent-models/examples/sdk_live.rs`，
只从 stdin 读取凭据，不把凭据作为程序参数、不写源码/数据库/日志；不激活或修改真实数据库
中的模型。只发送固定合成提示，检查精确 marker、正常终态及 usage，仅输出计数和时长。
该 example 使用显式 base URL、协议和模型，不根据供应商或模型名称改写请求。

初次 Responses 通过认证、HTTP 200，并收到文本增量，随后 `sdk_decode_error`。
临时诊断在内存中将合成响应交给 SDK 原类型解码，确认唯一失败事件为 `response.metadata`；
其后 output_text.done、output_item.done、response.completed 都可被原 SDK 解码。
没有恢复旧 parser、忽略所有未知事件或在失败后退回旧 HTTP 路径。

E7 证据：锁定 async-openai 的 ResponseStreamEvent 不含该 variant；本地一手参考
`借鉴/codex/codex-rs/codex-api/src/sse/responses.rs` 的 `metadata_events` 和
`tests/sse_end_to_end.rs` 明确处理 `response.metadata`。这是 Codex/服务端扩展支持依据，
不是声明公共 OpenAI Responses 文档规定了完整元数据结构。

先新增真实 HTTP 回归，成功场景复现相同 `sdk_decode_error`（metadata-red.txt）。随后在受控 SDK
补一个有限 variant、EventType 及结构：必填 sequence_number、response_id、object metadata；
metadata 的键结构保留 opaque map，不推断审查/权限语义。应用仅对 SDK 类型做身份/顺序验证、
投影既有脱敏事件摘要，元数据正文不交给模型、日志或 run_events，也不能完成响应或授权工具。
身份冲突、空身份、缺序号、重复序号、非 object payload 均失败；其他未知事件仍失败。
来源、测试与删除条件登记于 vendor README，审计脚本重新生成上游差异补丁。

修复后同一 Key 的真实复测（时长是本次短文本请求观测值，不是性能承诺）：

| 协议 | 模型 | 验收入口 | SDK/内部事件数 | 首事件 / 总耗时 | 结果 |
| --- | --- | --- | --- | --- | --- |
| Responses | gpt-6.2-sol | 生产 stream_response_observed | 19（内部观察事件） | 1934 / 1940 ms | 精确 marker、Stop、usage 通过 |
| Chat Completions | gpt-6.1-sol | P1 typed stream_sdk | 7（SDK事件） | 2646 / 2671 ms | 精确 marker、Stop、usage 通过 |
| Messages | claude-sonnet-4-6 | P1 typed stream_sdk | 6（SDK事件） | 2340 / 2340 ms | 精确 marker、EndTurn + MessageStop、usage 通过 |

Responses/Chat 显式 base 为 `https://api.layso.ai/v1`；Messages 为 `https://api.layso.ai`，
后者 SDK 自己追加 `/v1/messages`。这里没有在生产增加 URL 去重或供应商路径特判；P4迁移
仍需统一处理已有 base URL 配置契约。Chat/Messages 的真实 SDK 通过不等于 P3/P4 生产迁移完成。

可复测命令（凭据预先读入进程临时变量；不要把其值保存在脚本或 shell 历史中）：

```powershell
cargo build -p deepagent-models --example sdk_live --target x86_64-pc-windows-msvc --offline
$p2TestKey | & ./target/x86_64-pc-windows-msvc/debug/examples/sdk_live.exe --base-url=https://api.layso.ai/v1 --protocol=responses --model=gpt-6.2-sol --execute
Remove-Variable p2TestKey
```

安全摘要及红绿测试日志保留在 D:/DeepAgent-TestTemp/sdk-p2/，不提交。
本轮仍未重启桌面、未做 UI 验收；没有改变供应商、权限、沙箱或用户模型选择。

补充验证记录：

- `cargo test -p deepagent-models --features http --target x86_64-pc-windows-msvc --offline --no-fail-fast`：
  481通过、1既有失败、8忽略；唯一失败仍为 messages_client 旧路径断言
  `/anthropic/v1/messages` vs `/v1/messages`，没有改动该P4链路来美化结果。
- `cargo test ... --test responses_sdk_http`：20通过；新增的元数据成功场景红转绿、5类畸形
  事件拒绝场景通过，原未知事件、身份/计费/取消/工具执行完整性场景继续通过。
- `cargo fmt -p deepagent-models -- --check`、SDK修改文件专项rustfmt、模型全部target的
  `cargo clippy ... --no-deps -- -D warnings`通过；依赖保留既有 lifetime/linker 警告。
- `audit-sources.py`重新核对两个固定SDK commit及eventsource发布包hash；补丁仅新增本轮
  Responses元数据类型变更，没有修改Cargo registry或本地参考源码。
- `cargo test --workspace --offline --target x86_64-pc-windows-msvc --no-fail-fast`实际尝试，
  编译 `responses_custom_identity` 时遇到 rustc 内部错误（no import_res entry / unresolved
  trait item），exit101，未进入完整测试执行。不将其描述为业务测试通过，也未修改编译器或
  无关代码来规避；该编译器错误的根因本轮未确定。
  随后单独复跑同一 `responses_custom_identity` 3项、`responses_sdk_http`20项全部通过
  （显式features http）；该结果不能替代workspace组合验收。
- `cargo test -p deepagent-runtime --test responses_sdk --target x86_64-pc-windows-msvc --offline`：
  5项通过，覆盖既有Agent决策、usage、工具提交/中止和EOF重试；未新增运行生命周期链路。
