# 模型供应商解耦 P0 行为基线

2026-12-18，生产代码基线 `be5e6961`。本次只新增审计脚本、测试和文档。结论描述本地实现，不推断远端供应商会接受哪些参数。

## P6 跨连接恢复与错误降级

2026-12-19，本地设计。使用现有会话事件和 SDK 请求链路，权限、审批、沙箱和工具执行入口保持不变。

### 历史归属

- [连接绑定](../../crates/deepagent-app-core/src/model_runtime.rs)在原有供应商 ID、模型名、协议之外，为新写入的 [ModelOrigin](../../crates/deepagent-core/src/event.rs) 增加可选 `deployment_fingerprint`。它是去掉末尾斜杠的配置地址和凭据引用的 SHA-256 摘要。不会写入明文地址、凭据引用或密钥。改显示名称、切回原地址或在同一个凭据槽内轮换密钥都不会改变这个摘要。同一地址、同一凭据槽背后的账户或上游路由变化无法据此识别。
- [会话恢复](../../crates/deepagent-app-core/src/input_runtime.rs)在确定本次连接后生成消息和原生历史。仅当四项全部匹配时回传推理内容、签名、加密状态、服务端搜索和网页搜索记录。本机执行的工具保留调用和结果的配对，跨连接清除原生工具搜索的服务端条目 ID。目标协议和当前工具授权继续决定最终请求。
- 旧记录缺少来源或部署摘要时仍能读取，私有状态只留在本地，切回旧连接也无法自动证明这些旧条目的归属。用户消息、助手答复和工具结果照常恢复。原始事件不改写。Rust 代码直接构造 `ModelOrigin` 时需补充字段，旧序列化数据无需迁移。
- 对已持久化的历史裁剪，先按原始长度确定受保护的尾部，再筛选连接专属内容。[压缩边界](../../crates/deepagent-app-core/src/context_runtime.rs)用相同的连接规则匹配完整尾部，遇到歧义仍拒绝写入。运行日志 `model_history_restored` 记录消息数和省略条目数，不含原文。

### 重试和收据

[SDK 错误归类](../../crates/deepagent-models/src/sdk/errors.rs)保留明确的模型路由错误。只有归类为无效请求、HTTP 400 或 422 且明确拒绝工具扩展时，才进入已有的适配判断。[运行时](../../crates/deepagent-runtime/src/model_agent.rs)要求未产生流式活动、未取消、仍有尝试次数，并检查实际启用的扩展。降级后，本步骤内续写和压缩只刷新历史，下一步骤重新按连接能力准备请求。

[尝试收据](../../crates/deepagent-runtime/src/model_agent/diagnostics.rs)在修改下一次请求前记录本次状态。`exchange.request.compatible_tools` 为真表示本次已使用工具兼容模式，旧收据缺失该字段时表示未知。原有 SDK 请求结构、错误分类和用量字段保持不变。

### 复现与验证范围

[注册表集成测试](../../crates/deepagent-app-core/tests/harness_registry_run.rs)通过本地 HTTP 服务和项目锁定的 SDK 检查三种协议的请求。测试写入合成推理事件和工具对，重开 SQLite 后切换供应商、模型、地址和协议，再切回原连接。另有用例验证工具调用中途更改配置、Skill 和知识恢复、错误降级及续写。服务端响应由测试生成，不能据此推断线上模型的实际支持情况。

## P5 工具、文件与多模态

本地设计沿用现有注册表、工具发现、权限检查、审批、沙箱和 SDK。没有新增模型名或域名匹配。控制范围覆盖 Agent 对模型开放的工具、模型返回的本地调用及显式 Files 操作。Skill 内容加载、MCP 连接和工具授权仍由各自的宿主服务管理。

### 目录、授权与执行

[模型目录](../../crates/deepagent-models/src/discovery.rs) 支持可选 `supports_tools` 和已有的 `tool_protocol` 扩展。以下是本地测试使用的两条目录示例，实际部署可能不提供这些字段。

```json
{"data":[
  {"id":"plain","supports_tools":false},
  {"id":"tools","supports_tools":true,"tool_protocol":{"max_total_bytes":8192}}
]}
```

- [连接解析](../../crates/deepagent-app-core/src/harness_model_resolver.rs) 单独记录当前部署的工具开关。明确禁用优先于工具格式覆盖。供应商声明支持工具仍受已有本地禁用配置与权限约束。刷新时撤回缺失声明，切换地址或协议后清除旧声明。旧目录没有开关时沿用兼容策略。
- [工具投影](../../crates/deepagent-models/src/tool_protocol.rs) 复用当前准许的工具集合，按协议限制原生搜索、命名空间、工具引用和历史回放。工具关闭时不发送 Skill、MCP、搜索等定义和可选选择参数，强制指定工具在发送前失败。
- [模型执行](../../crates/deepagent-runtime/src/model_agent.rs) 在工具关闭时跳过动态工具目录和推测执行。模型仍返回可执行调用时，保留推理用量，在工具提交和历史采纳前返回错误。模型开启工具时，既有注册、审批、执行和取消路径不变。

### 协议矩阵

表中列出[协议适配器](../../crates/deepagent-models/src/protocol.rs) 和锁定 SDK 的表示能力。实际可用性还取决于部署、工具注册和授权。

| 协议 | 工具目录扩展 | 工具结果图片 | 显式上传接口 | 用户图片文件 ID |
| --- | --- | --- | --- | --- |
| Responses | 声明后可用原生搜索及 MCP 命名空间 | 支持 | OpenAI 兼容 Files | 支持 |
| Chat Completions | 函数工具 | 不支持 | OpenAI 兼容 Files | 支持嵌套文件对象 |
| Messages | 声明后可用工具引用 | 支持 | Messages Beta Files | 当前推理适配器不支持 |

[AppCore](../../crates/deepagent-app-core/src/model_runtime.rs) 在工具开启时读取协议的工具图片能力。用户图片仍按各协议的角色、媒体和大小规则校验。`input_modalities` 保持原有提示语义。普通图片不自动上传，也不在失败后换接口重发。显式[上传和删除](../../crates/deepagent-models/src/sdk/management.rs) 沿用已配置的 SDK、地址、凭据与超时。

上传返回值、图片引用和删除使用[统一的 ID 规则](../../crates/deepagent-models/src/file_references.rs)，仅接受 1 至 256 个 ASCII 字母、数字、下划线和连字符。旧 Chat 调用方传入其他格式时现在会失败。若上传后服务端给出不可用 ID，客户端会报错，远端可能已保存文件，客户端不会猜测删除路径。跨部署重用 ID 的语义和权限仍由调用者及所属服务确认。

无需数据库迁移。直接用 Rust 字面量构造 `ModelInfo` 的调用方需补充 `supports_tools`，受控 Messages SDK 的同名结构还需补充 `tool_protocol`。见[SDK 补丁说明](../../vendor/model-sdks/README.md)。

复跑使用合成输入、SDK 本地 HTTP 回环和临时数据库，无需真实服务密钥。

```powershell
cargo test --offline -p deepagent-models --test management_sdk_http --test provider_decoupling_p0 -- p5_
cargo test --offline -p deepagent-models --lib -- native_tool_search_tests file_reference_tests
cargo test --offline -p deepagent-runtime --lib -- p5_disabled_tools
cargo test --offline -p deepagent-app-core --test harness_model_service --test kernel_v2_e2e -- p5_tool_denial image_preparation:: run_capabilities::
cargo test --offline -p deepagent-app-core --test mcp_kernel_e2e -- mcp_image_output:: mcp_discovery_restore:: mcp_catalog_change::
```

## P3.5 通用 Token 计量

这是基于现有运行时的本地设计。对照本地 cc-switch 的用量解析和 Codex 的历史增量估算后，复用项目已有的 [ContextMeter](../../crates/deepagent-context/src/meter.rs)、[请求预算](../../crates/deepagent-context/src/policy.rs) 和[单次调用收据](../../crates/deepagent-app-core/src/call_usage.rs)。三种数值各有用途。

| 场景 | 取值规则 |
| --- | --- |
| 实际用量和费用 | 沿用推理请求返回的 Usage。每次重试和工具续调独立记录，预检结果及本地估算均不入账。 |
| 当前上下文 | 同一计量配置、请求头、指令和工具下，用上次真实输入加本地增减量。缺少可验证的基准时重新本地量取。冷启动只恢复上次实际输入与缓存信息。 |
| 发送前容量 | 先按当前连接的模板或通用估算计算输入并预留单次输出。接近上限且满足下述条件时用服务端计数复核。压缩候选仍沿用本地同步校验。 |

### 可选的远程计数

[协议适配器](../../crates/deepagent-models/src/protocol.rs) 按锁定的 SDK 能力限制目录声明。部署可在模型列表返回以下项目扩展，默认关闭。名称相同的模型不会共享声明，刷新撤回声明后关闭。此扩展仅在本项目中约定，不能假定官方目录会返回它。

```json
{"data":[{"id":"opaque","deepagent_metering":{"remote_input_count":true}}]}
```

| 协议 | SDK 计数路径 | 限制 |
| --- | --- | --- |
| [Responses](../../crates/deepagent-models/src/protocol/responses.rs) | `responses().get_input_token_counts` | 复用推理输入、指令、工具及相关格式投影 |
| [Messages](../../crates/deepagent-models/src/protocol/messages.rs) | `messages().count_tokens` | 只传稳定接口能表达的请求，涉及 beta 工具引用等情况时回退 |
| [Chat Completions](../../crates/deepagent-models/src/protocol/chat.rs) | 无 | 保留本地计量和实际用量校准 |

[运行时](../../crates/deepagent-runtime/src/model_agent.rs) 只在启用请求预算且预计输入达到可用输入额度的 90% 时尝试预检，含已超限情况。这个阈值用于限制额外往返。预检沿用原连接和准入检查，会向同一部署的计数接口额外发送一次可计量的文本、历史与工具定义。含图片附件、附件数据或图片文件 ID 时跳过。相同请求复用最近一次预检结果，历史或计量配置变化后重新判断。

[SDK 调用](../../crates/deepagent-models/src/sdk.rs) 的等待上限取连接总超时与 2 秒中的较小值。无有效正数、超时或接口错误时保留原投影及预算限制，取消时停止。推理返回实际用量后随即替换预检值。远程计数能否使用及准确性仍取决于部署。

### 展示与兼容性

[上下文快照](../../crates/deepagent-context/src/pack.rs) 的可选字段 `projection_source` 只描述预计总输入。各部分占用仍是本地估算。[桌面面板](../../apps/desktop/src/components/ContextCapacityIndicator.tsx) 区分本地估算、按上次用量校准和服务端预先计数，另列上次实际输入。原始计数中缺少缓存读取明细时显示“未报告”，有输入且明确零命中时显示 0%。旧快照缺少来源时不显示来源，旧记录没有原始明细时沿用已存计数。

无需迁移数据库。使用 Rust 结构体字面量的调用方需补充 `TokenMetering.remote_input_count`、`ContextUsageSnapshot.projection_source` 和受控 Messages SDK 的 `ModelInfo.deepagent_metering`。SDK 扩展见[补丁审计说明](../../vendor/model-sdks/README.md)。

下列测试使用合成数据、本地 SDK 回环或临时数据库，不验证线上供应商可用性。

```powershell
cargo test --offline -p deepagent-models --test provider_decoupling_p0 --test management_sdk_http -- p35_
cargo test --offline -p deepagent-runtime --lib -- p35_
cargo test --offline -p deepagent-app-core --test harness_model_service --test kernel_v2_e2e -- p35_ p3_metering h297_
pnpm --dir apps/desktop test:session-usage
```

## P4 变更记录

以下为本地设计。沿用现有连接配置、三种协议及 SDK。普通用户无需增加配置或迁移数据库。文末 P0 的失败记录保留作历史对照。

### 思考模式和采样

- [模型目录预设](../../crates/deepagent-models/src/thinking/catalog.rs) 接管原先 AppCore 中的版本判断。只有已解析的目录身份与协议匹配时才采用预设。[注册表](../../crates/deepagent-app-core/src/harness_model_resolver.rs) 重新解析时先撤回旧的自动策略。版本范围沿用项目的兼容规则，不能据此推断远端一定支持该能力。
- [Messages](../../crates/deepagent-models/src/protocol/messages.rs) 区分未选择、显式关闭和显式选择档位。声明 `adaptive` 只描述发送格式。没有用户选择及默认档位时，只有 `adaptive_on_omission=true` 才自动开启。原有按预算发送和显式关闭路径保留。三种协议都根据当前能力解析旧档位映射，例如 `minimal` 和 `xhigh`，不扩展供应商声明的可选档位。
- [采样解析](../../crates/deepagent-models/src/sampling.rs) 逐项优先使用请求值，其次使用客户端默认值。两者均缺失时省略参数。[协议校验](../../crates/deepagent-models/src/protocol.rs) 保留 Messages 温度 0 到 1、其他两种协议 0 到 2 的范围。Messages 不接受 `top_logprobs`。
- 有采样配置时，运行时为每次尝试发出 `ModelSamplingResolved`，记录协议、数值、各参数来源、思考及工具状态。事件反映本地解析结果，无法证明远端采纳参数。缓存指纹使用有效值，相同数值切换来源不会改变指纹。旧采样事件仍可回放。Rust 调用方若直接使用结构体字面量，需补充 `ThinkingCapabilities` 和 `EffectiveSamplingConfig` 的新增字段。穷举匹配 `SamplingReason` 时需处理 `ExplicitParameters`。

### 缓存、用量和费用

- [Chat Completions](../../crates/deepagent-models/src/chat_completions.rs) 兼容嵌套缓存计数和 [DeepSeek 的命中、未命中字段](https://api-docs.deepseek.com/guides/kv_cache)。只报告其中一项时按输入总数补齐另一项。两项都有时保留原数值用于一致性校验。缓存命中仍计入上下文。Responses 拒绝推理数超过输出总数的用量。
- [Messages](../../crates/deepagent-models/src/messages/usage.rs) 把普通输入、缓存读取、缓存写入合计为完整输入。写入优先使用总数，缺失时才将完整的 1 小时和 5 分钟计数相加。流式增量沿用未更新的字段。原始明细保留缺失状态。缓存诊断区分读数为零、没有读数和只报告写入。
- [单次调用用量](../../crates/deepagent-models/src/usage.rs) 只保留允许的计数字段。重复快照按最后一次有效值结算，同一请求正常完成或提前释放只结算一次。重试和工具续调分别计量。每次模型请求独立应用输出上限，一轮对话的累计输出可以超过单次上限。
- [费用计算](../../crates/deepagent-app-core/src/cost_service.rs)、[画布](../../crates/deepagent-app-core/src/canvas/canvas_provider_usage.rs) 和[用量汇总](../../crates/deepagent-persistence/src/cost_store/usage.rs) 采用相同的缓存写入规则。重新汇总时，只有分时明细的历史记录会计入写入量，已入账的历史费用保持原值。

以下用例使用合成输入、本地 HTTP 回环和临时 SQLite。核对 SDK 请求体、重试、工具续调、取消、事件回放与计费，无需供应商密钥。

```powershell
cargo test --offline -p deepagent-models --test thinking_declaration --test chat_thinking_tool_choice --test provider_decoupling_p0
cargo test --offline -p deepagent-models --lib -- p4_
cargo test --offline -p deepagent-runtime --test h55_thinking_adapter
cargo test --offline -p deepagent-app-core --lib -- cost_service:: call_usage:: canvas_provider_usage:: feedback::records:: model_runtime::tests
cargo test --offline -p deepagent-app-core --test harness_model_resolver --test harness_model_service --test model_capability_partial_audit
cargo test --offline -p deepagent-app-core --test kernel_v2_e2e -- h54_ h157_ h166_ h297_ fallback_cost::
```

## P3 变更记录

以下为本地设计。沿用原有 URL、密钥、模型名和协议配置，无需填写新的计量参数或迁移数据库。以下数字用于发送前的预算管理，实际用量以服务返回为准。

### 模板和图片

[注册表](../../crates/deepagent-app-core/src/harness_model_resolver.rs) 先取当前模型列表的显式声明，缺少模板时再检查 P2 确定的目录归属和精确别名。注册表不按域名分支。地址或协议变化、刷新后模型或字段消失，都会撤回旧声明并重新解析。单独使用 Rust 模型库时，旧的 `ModelConfig::deepseek` 和 `deepseek_chat` 构造器仍附带绑定初始地址的预设，改地址后原预设失效。

以下示例为可选的模型列表扩展。字段只用于本地计量，不进入推理请求。

```json
{"data":[{"id":"example-model","deepagent_metering":{"template":"deepseek_v41","image_tokens":1536}}]}
```

- [模板解析](../../crates/deepagent-models/src/tokenizer.rs) 支持 `deepseek_v4`、`deepseek_v41`。未知模板显式回退到估算，不再试用目录模板。Responses 和 Chat Completions 使用对应协议序列化后的离线估算，保留模板版本和摘要。Messages 暂无匹配的模板，且锁定的 Messages SDK 列表类型未暴露自定义扩展，无法从该列表读取上述两个字段。
- [上下文计量](../../crates/deepagent-context/src/meter.rs) 对无匹配模板的预算请求和原生压缩采用同一混合文本估算。未启用预算的诊断路径采用 UTF-8 字节估算。离线编码失败时标记失败来源并回退到字节估算。仅有模型名的 `ModelTokenCounter::for_model` 也使用字节估算，需要按连接计量时使用 `for_client`。
- 协议允许且能解析的图片按出现次数预留 Token。`image_tokens` 必须是正的 32 位无符号整数，缺省每次预留 1,024。图片块分别标明 `image_token_estimate:declared` 或 `image_token_estimate:local_default`。图片数量校验、文件和请求体大小防护仍独立生效。
- [请求计量缓存](../../crates/deepagent-runtime/src/model_agent.rs) 和服务端用量校准区分连接 ID、地址、协议、模型和计量规则。切换连接时不沿用旧校准。图片可用性变化会重算本地预留；同一连接的用量增量仍可校准。重开会话保留历史，重新计量。

### 工作窗口与兼容性

[主会话](../../crates/deepagent-app-core/src/run_assembler.rs)、[子会话](../../crates/deepagent-app-core/src/subagent_runner.rs) 和启用上下文管理的运行时共用[请求预算](../../crates/deepagent-context/src/policy.rs)。工作窗口不超过总容量。输出先受请求值或默认值和模型上限约束，再取 256,000 和工作窗口一半中的较小上限。剩余容量用于输入。装配阶段的工具预留最多占输入预算一半，实际工具定义计入请求后不再重复预留。例如工作窗口为 8,192、申请输出 32,000 且模型上限充足时，实际最多发送 4,096 的输出上限，输入预算为 4,096。

旧序列化记录缺少计量声明时采用默认值。直接构造 Rust 结构体的调用方需要补齐新增字段，涉及 `ModelInfo.deepagent_metering`、`ModelCapability.metering`、`ModelConfig.metering_preset` 和 `SurfaceTokenBreakdown.image_source`。本轮没有修改 SDK 源码。P0 中仅凭别名选择模板的旧用例已替换为双地址、显式预设和未知模板对照。

以下命令使用合成输入、本地 SDK 夹具及临时数据库，覆盖模板、图片、预算、原生压缩和冷启动恢复。

```powershell
cargo test --offline -p deepagent-models --test provider_decoupling_p0
cargo test --offline -p deepagent-context
cargo test --offline -p deepagent-runtime --lib -- p3_ h297_ request_measurement
cargo test --offline -p deepagent-runtime --test tokenizer_pressure_audit
cargo test --offline -p deepagent-app-core --lib -- p3_ h297_
cargo test --offline -p deepagent-app-core --test harness_model_service --test kernel_v2_e2e -- p3_ h297_
```

## P2 变更记录

以下为本地设计。保留现有连接、协议选择和密钥管理。无需重新添加模型。下方 P0 表格是改动前的记录。

- [模型解析](../../crates/deepagent-app-core/src/harness_model_resolver.rs) 对每个容量字段依次采用手动覆盖、当前连接声明、可确定的目录记录和本地回退。上下文与输出上限分别记录来源。更新模型列表时撤回本次未返回的旧声明。地址或协议变化后，带路由标识的旧声明不会用于新请求。标识只包含连接 ID、地址、模型名和协议的散列，不含密钥。
- 显式目录绑定优先。自动匹配使用模型列表的 `owned_by`、可核对的模型命名空间或唯一的完整模型 ID。展示名称、连接 ID、域名和候选顺序不参与消歧。有歧义时保留本地预算，不自动声明支持图片或强制发送默认推理档位。旧版本没有标明自动或手动的目录绑定会保留，用户可在模型编辑页切回自动。没有路由标识的历史声明无法还原原地址，首次读取沿用已有数据，刷新模型列表后按当前连接重新绑定。
- [运行时预算](../../crates/deepagent-app-core/src/model_runtime.rs) 保留注册表原有容量回退值。未知总窗口为 1,000,000，常规工作窗口最多为 272,000，开启完整上下文后使用总窗口。未声明输出容量时，Messages 注册表回退为 128,000，其余为 131,072。单次请求未指定输出预算时使用 32,000，最终受模型输出和总窗口双重约束。以上均为本地预算值，不能当作服务端承诺。
- [工具协议](../../crates/deepagent-models/src/tool_protocol.rs) 按当前连接的显式覆盖或模型列表声明启用扩展，再由目标协议过滤。旧的 `ToolProtocol::official_route` 为源码兼容保留，返回 `None`。此前仅凭域名自动开启的工具搜索、命名空间及 Messages 工具引用，在没有能力声明时改用普通函数调用与本地发现。P1 的具体端点参数限制继续生效。
- [列表刷新](../../crates/deepagent-app-core/src/harness_model_service.rs) 将同一协议成功返回的模型列表视为完整快照。缺少整条模型记录时也撤回该连接上次声明的容量、输入类型、推理档位和工具扩展。保留模型、激活状态、当前选择和手动配置，缺失字段重新按目录和本地预算解析。请求失败或返回数据无效时保留原记录。若服务只返回部分模型，未列出的模型也会回退。
- [注册表写入](../../crates/deepagent-persistence/src/harness_registry.rs) 在同一个 SQLite 事务中核对连接及版本并写入整批模型。拉取期间修改连接会拒绝旧响应，需重新拉取。批次中途出错会整体回滚，无需迁移数据库。

可用 `cargo test --offline -p deepagent-app-core --test harness_model_service --test harness_model_resolver --test model_capability_partial_audit` 验证目录、设置和三协议请求，用 `cargo test --offline -p deepagent-models --lib native_tool_search_tests` 验证协议切换、工具降级及权限撤回。

[切换连接用例](../../crates/deepagent-app-core/tests/harness_model_service.rs) 先用合成列表登记并选择模型，再切换到本地回环地址，按各自协议检查首次 POST 的路径、认证头、模型名和输出预算。切换后不再请求模型列表。该用例覆盖已登记模型，桌面设置页首次添加仍需拉取列表并激活。可用 `cargo test --offline -p deepagent-persistence --lib harness_registry_store_tests` 验证批次回滚及激活状态。

## P1 变更记录

下文保留 P0 观测结果。可用 `git show e0101e53:crates/deepagent-app-core/src/model_calibration.rs` 查看已删除的提示词与对照测试。当前行为以以下回归为准。

- [系统前缀](../../crates/deepagent-app-core/src/system_context.rs) 只拼接通用指导和所选样式。通用指导保留修改前检查调用方、失败后验证假设，不按模型别名追加待办、重读或执行步骤限制。
- [公共请求](../../crates/deepagent-models/src/chat.rs) 检查输入、角色和工具历史。[协议适配器](../../crates/deepagent-models/src/protocol.rs) 分别校验最终参数。Messages 允许没有名称的对象 Schema，Chat 和 Responses 要求名称。未登记模型申请 65,536 时，三种协议都沿用本地能力回退值 32,000。
- [供应商校验](../../crates/deepagent-models/src/provider_validation.rs) 采用本地设计，按官方基础地址及协议启用。独立调用 `ResponseRequest::validate()` 只检查公共与 Responses 规则。实际连接还会在客户端预估和发送阶段检查 DeepSeek Responses 的用户标识及 verbosity 限制，600 张图片上限仅作用于官方 Responses 和 Chat。中转站不会因模型同名而继承这些限制。附件解析与请求体大小防护继续生效。
- [协议回归](../../crates/deepagent-models/tests/provider_decoupling_p0.rs) 使用本地 SDK 回环及离线校验。系统前缀可运行 `cargo test --offline -p deepagent-app-core --lib system_prefix_uses_only_shared_guidance_and_selected_style`。尚未调整分词器、模态推断或自动思考策略。

## 先处理什么

1. 把 Messages 的发送校验从 Responses 校验中拆出。保留必填输入、调用配对、权限、附件安全和参数类型检查。先比较预估与实际发送使用的最终请求，再移动规则。
2. 统一未登记模型的输出上限来源。将目录容量、有效上下文、单次请求默认值、最终发送上限分开记录，避免用其中一个值覆盖其余值。
3. 将模型名触发的系统提示词单独评估。它会改变任务执行方式，不属于协议兼容要求。

## 模型名与系统提示词

P0 的 `model_calibration.rs` 记录了从 Tianshu Harness 引入的行为指导。历史提交 `bc5b4a78` 引入，`096fab2f` 恢复，[此前的清理记录](2026-12-08-sdk-protocol-p5-policy.md#L16) 将其划为提示词策略。当时 [主运行装配](../../crates/deepagent-app-core/src/run_assembler.rs#L1225) 只传入模型名，经 [上下文装配](../../crates/deepagent-app-core/src/context_runtime.rs#L1704) 加到 [系统静态前缀](../../crates/deepagent-app-core/src/system_context.rs#L183)。没有按任务类型、供应商地址或协议判断。匹配顺序为小写名称包含 `deepseek`、`mimo`、`glm`，取第一个命中。中转别名也会触发。

| 名称命中 | 意图 | 相比无匹配多出的字符 | 可能的副作用 |
| --- | --- | ---: | --- |
| DeepSeek | 修改前查消费方，重新核实超过三轮的旧信息 | 178 | 重复读文件或搜索 |
| MiMo | 限制探索范围，及时收束 | 97 | 复杂问题可能过早结束调查 |
| GLM | 用工具验证假设，拆分待办，限制同一路线的重试 | 688 | 简单任务也可能增加待办和往返 |

P0 对照测试固定临时工作区和其他输入，比较渲染后的静态前缀与动态后缀。统计包含标签和换行的 Unicode 字符数，不能直接换算成付费 Token。相同前缀可复用，不能由字符数推断实际缓存命中。提示词只影响模型接收到的指导，不授予工具权限，不会自行执行命令。

仓库里未找到开关这三段指导的任务效果对照。建议后续将按名称自动注入改为默认关闭的显式策略。可用同一模型版本、连接、工作区快照和任务集，对照无指导、通用指导、原家族指导三组。覆盖纯问答、跨文件修改、长任务和工具失败恢复，比较测试通过率、无依据结论、重复调用、总 Token 与延迟。禁止用不同模型间的成绩差代替同模型对照。

## 请求实测

[六个合成基线](../../crates/deepagent-models/tests/provider_decoupling_p0.rs) 使用应用锁定的 SDK。前四项走 `127.0.0.1` 的 HTTP/SSE 夹具，记录实际请求体或确认请求数为零。后两项只调用本地校验和计量 API。没有生产凭据、用户历史或付费调用。

| 输入 | Responses | Chat Completions | Messages |
| --- | --- | --- | --- |
| 声明上限 4,096，申请 65,536 | `max_output_tokens=4096` | `max_completion_tokens=4096` | `max_tokens=4096` |
| 不提供能力目录，申请 65,536 | 发 32,000 | 发 65,536 | 发 32,000 |
| `user` 含点号，三路预估均成功 | 本地拒绝 | 发出并保留 | 本地拒绝，错误指向 Responses |
| `json_schema` 有对象结构、无 `name` | 参见校验代码 | 本用例未测 | 预估成功，发送前被 Responses 校验拒绝 |
| 600 / 601 个图片引用 | 通过 / 拒绝 | 通过 / 拒绝 | 通过 / 拒绝 |
| 单张图片 Token 预留 | 1,024 | 1,024 | 1,024 |

已声明上限的对照还验证了 `top_p`、工具参数结构、发送字节数、流式文本和用量。未登记模型时，三个 `prepare_response_request` 都给出 32,000。Chat 的 [发送路径](../../crates/deepagent-models/src/client.rs#L739) 只在 `config.capabilities` 命中时截断。这是直接调用模型库的差异，应用主链会显式传入已选模型的能力，不能推断所有桌面会话都存在此偏差。

同一 `deepseek-flash` 名称放在官方和合成网关地址下，得到相同离线估算，缓存作用域指纹不同。未登记的中性名称无精确分词结果。名称触发的输入模态提示并不证明部署支持图片。图片测试只验证引用计数，未上传图片。

## 规则归属与迁移清单

下表为源码复核结果。阶段和迁移方式为本地设计。迁移时保留 `AgentKernel`、`RuntimeEngine`、工具权限、审批、取消、事件顺序及历史恢复。

| 阶段 | 现有位置和行为 | 处理与复核 |
| --- | --- | --- |
| P1 | [公共请求](../../crates/deepagent-models/src/chat.rs#L439) 按 Responses 角色、`user` 字符集、采样范围和 `text.format` 校验。[Messages](../../crates/deepagent-models/src/protocol/messages.rs#L35) 先调用它，[Chat](../../crates/deepagent-models/src/protocol/chat.rs#L15) 自行转换 | 明确公共语义与各协议校验的边界。预估、发送、取消入口对同一输入给出一致的准入结果 |
| P1 | [自定义工具](../../crates/deepagent-models/src/chat.rs#L146) 只允许 `apply_patch`。[Chat](../../crates/deepagent-models/src/chat_completions/request.rs#L76) 和 [Messages](../../crates/deepagent-models/src/messages/request.rs#L141) 当前只投影函数工具 | 保留注册表、参数和名称校验。自定义工具要有协议表示和执行契约后才能放开 |
| P2 | [能力回退](../../crates/deepagent-models/src/capability.rs#L176) 给未知模型 1,000,000 上下文、32,000 输出、工具和 JSON 开启、思考关闭。[应用目录](../../crates/deepagent-app-core/src/harness_model_service.rs#L26) 默认输出 131,072，Messages 为 128,000 | 区分兜底、供应商声明、用户覆盖。默认值不能作为供应商承诺 |
| P2 | [注册表](../../crates/deepagent-app-core/src/harness_model_resolver.rs#L178) 默认有效上下文不超过 272,000。缺少目录和声明时给出文本、图片和 `low/medium/high`，默认 `medium`。[运行时](../../crates/deepagent-app-core/src/model_runtime.rs#L189) 未设置输出时取 32,000 与路由上限的较小值 | 保留显式配置和已存档位，单测分别验证总容量、有效容量、实际输出 |
| P2 | [目录匹配](../../crates/deepagent-app-core/src/harness_model_resolver.rs#L400) 优先指定目录 ID，再按渠道名或 ID 提示匹配，未命中取首条，可去掉名称前缀。[供应商顺序](../../crates/deepagent-persistence/src/model_catalog.rs#L14) 影响候选排序 | 对重名、代理别名和不明确归属标注来源，不能凭目录顺序证明网关支持某扩展 |
| P2 | [工具默认值](../../crates/deepagent-models/src/tool_protocol.rs#L23) 有 OpenAI、Anthropic 官方地址与模型白名单。[路由键](../../crates/deepagent-app-core/src/harness_model_resolver.rs#L102) 绑定供应商、地址、模型和协议 | 集中管理预设，保留显式关闭、第三方同名模型和地址变更隔离测试。工具路由键不覆盖其余全部能力 |
| P3 | [模型计量](../../crates/deepagent-models/src/client.rs#L471)、[上下文计数](../../crates/deepagent-context/src/tokenizer.rs#L112) 和 [计量来源](../../crates/deepagent-context/src/meter.rs#L148) 直接识别 DeepSeek 分词器 | 保留锁定模板，按实际路由解析计量器并返回来源。未知模板标为估算，不能按零计量 |
| P3 | [图片数量](../../crates/deepagent-models/src/client.rs#L345) 和 [预留](../../crates/deepagent-models/src/client.rs#L691) 共享固定值 | 将部署限制、估算和本地资源保护分开。保留 [32 MiB 图片防护](../../crates/deepagent-models/src/image_input.rs#L15) 与 [48 MiB 请求体防护](../../crates/deepagent-models/src/client/request_body.rs#L7) |
| P4 | [旧设置](../../crates/deepagent-app-core/src/settings.rs#L310) 的开发者覆盖、场景温度、采样、`text`、`tool_choice` 和 `user` 通过 [response_defaults](../../crates/deepagent-app-core/src/model_runtime.rs#L226) 进入共享配置 | 回放旧设置时检查目标协议兼容性。保留历史设置读取、诊断和明确的用户选择 |
| P4 | [AppCore 推理策略](../../crates/deepagent-app-core/src/harness_model_resolver.rs#L339) 依据目录厂商、协议和 Claude 版本推断 adaptive 或 budget。[模型层](../../crates/deepagent-models/src/thinking.rs#L165) 读声明，另有旧档位映射和预算公式 | 分清自动、显式关闭、未声明。先解决下方三项冲突，不能用改测试掩盖差异 |
| P4 | [Chat 缓存](../../crates/deepagent-models/src/chat_completions.rs#L238) 兼容嵌套与平铺计数，[Messages](../../crates/deepagent-models/src/messages/usage.rs#L44) 合并读写及增量计数。[用量脱敏](../../crates/deepagent-models/src/usage.rs#L12) 只保留允许的数值 | 保留协议差异和缺失值语义，重试按物理请求计量，避免重复计入缓存 |
| P5 | [工具搜索转换](../../crates/deepagent-models/src/tool_protocol.rs#L168) 和 [Messages 引用](../../crates/deepagent-models/src/protocol/messages.rs#L156) 按请求重新过滤。文件操作由 [SDK 管理](../../crates/deepagent-models/src/sdk/management.rs#L148) | 保留工具调用配对、撤销过滤、文件引用隔离和零发送校验。协议无法表示的工具不可默默转换成其他权限的工具 |
| P5 | [官方网页搜索](../../crates/deepagent-app-core/src/settings/harness_registry.rs#L23) 校验启用状态、ID 和地址。[余额](../../crates/deepagent-models/src/balance.rs#L128) 使用独立账户适配 | 保留功能及凭据隔离。搜索引擎选择和对话供应商分别处理 |
| P6 | [错误映射](../../crates/deepagent-models/src/sdk/errors.rs#L219) 与 [重试](../../crates/deepagent-runtime/src/model_agent.rs#L3082) 联合判断工具扩展拒绝 | 保留无流输出、HTTP 状态、次数限制、取消及脱敏。不能把任意 400 当成能力降级 |
| P7 | [工作流](../../crates/deepagent-runtime/src/workflow/agent.rs#L1163) 有 `deepseek-chat` 字面回退，但 `with_model` 同时设置客户端和名称。另有 [发现构造器](../../crates/deepagent-models/src/discovery.rs#L104) 覆盖地址和协议 | 先证明可达性。不能仅凭构造器名称断定请求发往 DeepSeek |
| P7 | [桌面搜索事件](../../apps/desktop/src/App.tsx#L2428) 固定供应商标签，[引导页](../../apps/desktop/src/components/OnboardingWizard.tsx#L145) 优先选 DeepSeek，[命令文案](../../crates/deepagent-app-core/src/slash_runtime.rs#L280) 提及特定密钥 | 后续区分事件归属、产品默认和示例文案。仅做源码检查，未验证 UI |

## 复跑与已知失败

在仓库根目录执行。测试使用本地回环、内存数据库和合成输入，未运行 `--ignored`。本次未改生产行为、协议、数据库或 SDK。没有运行整仓测试或真实模型对照。

```powershell
node scripts/audit-model-providers.cjs --locations
node scripts/audit-model-providers.cjs --json
cargo test --offline -p deepagent-models --test provider_decoupling_p0
cargo test --offline -p deepagent-app-core --lib -- model_calibration::tests --nocapture
cargo test --offline -j 4 -p deepagent-models --no-fail-fast
cargo test --offline -j 4 -p deepagent-app-core --test harness_model_resolver --test harness_model_service --test model_capability_partial_audit --no-fail-fast
```

[扫描器](../../scripts/audit-model-providers.cjs) 只读 Git 跟踪的 `crates`、`apps`、`packages` 中 `src` 下的 Rust、JS/TS、SQL、JSON，排除 `vendor`。本次 1,861 个文件，159 个文件中有 946 行待核候选。按行和缩进启发式区分测试、注释、数据与候选；别名、跨行定义和条件编译会产生误差。SDK 类型引用、前端标签、画布、插件及外部 CLI 也可能命中。数字仅用于复查覆盖面，不能当作缺陷数。`--json` 输出相对路径、行号、类别和标签，不含源代码或请求正文。

| 范围 | 结果 |
| --- | --- |
| 新增模型基线 | 6 通过，已计入模型包 |
| 系统前缀对照及原测试 | 3 通过，其中 1 项新增 |
| `deepagent-models` 默认特性 | 421 通过，2 失败，4 忽略 |
| AppCore 三个注册表测试目标 | 47 通过，1 失败 |

- [thinking_declaration.rs](../../crates/deepagent-models/tests/thinking_declaration.rs#L498) 第 498 和 598 行断言未指定档位时没有 `thinking`，与 [Messages 自动模式单测](../../crates/deepagent-models/src/messages/request.rs#L523) 的预期冲突。
- [harness_model_resolver.rs](../../crates/deepagent-app-core/tests/harness_model_resolver.rs#L238) 空能力用例预期支持 `max`，实际运行到第 325 行遇到档位不支持。对照 [未知模型默认值测试](../../crates/deepagent-app-core/tests/harness_model_service.rs#L875) 仅开放三档。
- `cargo fmt --all -- --check` 受已有格式差异影响，首处在本地未跟踪示例。两个本轮 Rust 文件单独格式检查通过。

`observed_` 系列刻画旧行为。后续更改规则时应在同一提交中更新受影响用例、记录新旧差异并保留其他协议的对照。测试通过只证明可复现。

## P7 复核与回归（2026-12-19）

下表记录 P0 候选在 SDK 改造后的实际路径。上文的测试数字保留为历史基线。

| 入口 | 复现结果与处理 | 覆盖范围 |
| --- | --- | --- |
| [工作流直连](../../crates/deepagent-runtime/src/workflow/agent.rs) | 客户端与名称一直同时赋值，旧名称回退不可达。实际错误是直连节点强制走 Chat Completions，且遗漏了上游文本。现在成对传递连接和名称，按 `WireMode` 进入 SDK。画布仍由原网关选择连接 | [回环 HTTP](../../crates/deepagent-runtime/src/workflow/agent/model_tests.rs) 使用相同模型名逐一断言路径、输入、单请求输出限制与单次计量。提前取消及超出 u32 范围的限制均零发送 |
| [模型发现](../../crates/deepagent-models/src/discovery.rs) | 曾把 Messages 的版本前缀写回连接，切换后错误访问 `/prefix/v1/models`。现在保留原始地址，按当前协议生成路径 | [SDK HTTP](../../crates/deepagent-models/tests/management_sdk_http.rs) 分别从 Messages 切回 Responses、Chat Completions，均命中 `/prefix/models` |
| [流式传输](../../crates/deepagent-models/src/transport.rs) | 旧公开方法继续兼容已有实现。默认拒绝原始流式发送，生产推理由 SDK 负责。管理 GET 仍服务账户查询。序列化预检与 SDK 复用同一请求体大小错误 | [工作流计量](../../crates/deepagent-app-core/tests/workflow_audit/usage.rs) 改用 SDK 格式分片和可暂停的 HTTP 响应体，覆盖预算耗尽、截断、取消、重复快照与重开数据库 |
| [桌面搜索](../../apps/desktop/src/App.tsx) | 原生搜索事件只提供调用、状态、操作和查询数。移除推测的供应商标签和中英文品牌名称，保留已知引擎证据 | [搜索投影](../../apps/desktop/scripts/check-web-search-summary.test.cjs) 覆盖进行中、已完成及历史结果 |
| [连接引导](../../apps/desktop/src/components/OnboardingWizard.tsx) | 本地设计优先使用已有聊天模型的启用连接。选择接口返回空时按注册表顺序预选。读取失败或返回的连接不可用时留空，需显式选择 | [Playwright](../../apps/desktop/scripts/check-onboarding-language.browser.cjs) 使用模拟 IPC，核对选中名称、实际传给连接命令的 ID 和无法读取时的按钮状态 |
| [电脑控制工具](../../crates/deepagent-app-core/src/computer_control/execution/tests.rs) | 旧测试只注册了宿主绑定，缺少插件就绪快照。测试通过原有宿主流程加载内置声明 | 只绑定时不发布，声明就绪且授权完整后才发布。缺少驱动或授权时不发布。未启动驱动或修改生产权限 |

单次请求的输出字段分别为 Responses 的 `max_output_tokens`、Chat Completions 的 `max_completion_tokens` 和 Messages 的 `max_tokens`。工作流运行预算另行累加，多次调用可以各自触及输出上限。请求体的 48 MiB 限制是本地序列化字节保护，与输入框字符数、模型上下文和费用统计分开。

协议验证使用合成输入、SDK HTTP 执行器和回环服务，不代表线上模型、账户和中转站均已实测。独立供应商预设、分词器、账户及搜索凭据仍由对应适配层处理。

### SDK 回归中确认的差异

- [模型配置测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e.rs) 通过注册表显式声明可用推理档位及映射。模型声明的 131,072 是输出能力上限。当前 AppCore 在未设置单次预算时请求 32,000，再受当前模型和上下文约束。显式设置 65,536 的请求可以超过默认值。测试同时检查 SDK 实际请求和运行时预留量。
- [上下文测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e/output_limit.rs) 区分模型标称窗口和未开启完整上下文时的工作窗口。[刷新测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e/partial_capacity.rs) 直接使用供应商刷新结果，不再手改数据库模拟更新。
- [历史恢复](../../crates/deepagent-app-core/tests/kernel_v2_e2e/branch_boundary.rs) 覆盖旧事件未记录部署指纹时，保留可见回答和工具配对，过滤无来源的推理。[回退测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e/active_rewind.rs) 在 SDK HTTP 请求处阻塞，再验证取消、失败和成功时的会话归属。失败时只检查安全错误码和脱敏效果。
- [会话费用回放](../../crates/deepagent-app-core/src/service.rs) 原先把部分调用的账本金额显示为完整费用。若工作流已记录某次调用的 `_deepagent.usageReported=false`，保留账本和已知用量，回放时将整轮费用显示为未知。兼容没有该标记的历史记录，不更改收据版本或旧账本位置。

### 验证边界

- 整仓首轮 `cargo test --workspace --offline -j 4 --no-fail-fast` 记录 6,591 通过、292 失败、189 忽略，另有 AppCore 文档测试依赖加载失败，单独重跑成功。该次构建早于后续修复。AppCore、CLI 等集成测试中有 174 个失败输出段含 SDK HTTP 运行时不可用提示。此数字只表示日志命中，不能直接归因为同一故障。
- 模型包 537 项、运行时 596 项、上下文 88 项通过。两项压力测试在另一并发批次超时，串行复测通过。独立 SDK 探针 23 项通过。所有结果均限于已运行的本地样本。
- 修改后，模型选择、推理、输出、分支及回退 23 项通过。工作流与历史分页定向复测 15 项通过。随后完整工作流测试 144 项通过、28 项按原设置忽略，模型注册表默认配置与 web 配置各 14 项通过。插件装配及单应用授权测试已通过。另有三项 AppCore 用例及一项会话并发用例单独复测通过。没有从首轮失败数中扣除后续通过项。
- TypeScript SDK 212 项、桌面相关测试 41 项及引导页浏览器验证通过。单独 `tsc --noEmit` 和 Vite 构建通过。完整 `pnpm build` 的内置电脑控制插件内容哈希与登记值不符。未修改插件、哈希或许可检查。根工作区格式检查仍有与 P6 一致的历史差异。
- 完整验收尚未通过。仍需处理其余旧测试替身、CLI、用量与费用回归，另有 Windows 符号链接权限和 SSH 测试失败。生产路径保持 SDK 限制，未为测试恢复旧推理传输。
