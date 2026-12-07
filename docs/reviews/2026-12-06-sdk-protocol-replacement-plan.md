# 三协议 SDK 完整替换执行计划

状态：P0—P4 生产协议替换已落地；P5 Models/Files、显式能力及模型特判清理已实施，完整验证结果见阶段报告。P6 旧夹具/传输删除与完整验收待继续。
用户最新要求优先于此前核查报告中的保留建议。三协议整体替换尚未完成，完整门禁和桌面限制单独记录。

## 范围修正（2026-12-07）

用户明确要求本计划以 Harness 为范围：主循环、子代理及其规划/审核/记忆等辅助模型调用。
画布使用独立的大模型管理，其供应商配置、请求发送、协议解析及计费映射不纳入本次迁移。
上一轮混入的画布SDK接入及配套测试已撤回；后续P4—P6也遵守此边界。

## 目标与完成定义

| 协议 | SDK | 必须由 SDK 接管 |
| --- | --- | --- |
| Responses | async-openai | 请求/响应类型、接口调用、HTTP、SSE 拆帧与类型解码、协议错误 |
| Chat Completions | async-openai | 请求/响应类型、接口调用、HTTP、SSE 拆帧与类型解码、协议错误 |
| Messages | anthropic-sdk-rs | 请求/响应类型、接口调用、HTTP、SSE 拆帧与类型解码、协议错误 |

完整覆盖指 Harness 的三个协议入口及所有已提供能力，包括主循环、子代理、规划/审核/记忆等
辅助模型请求，以及相应文本、reasoning、工具、图片、usage、缓存、Files 和模型发现。
不是仅启用 SDK 类型或只替换正常文本请求，也不额外建设尚未要求的 SDK 产品页面。

删除通用模型链路中按供应商名、域名、模型名称推断并改写行为的规则，包括参数硬覆盖、
URL 改写、特殊 file ID/TTL、未经选择的缓存策略、宽松手写解码与旧传输回退。
真实参数与能力来自已有显式配置和 SDK 合约；不把原特判换个名字再搬到新模块。

项目自己的 AgentKernel、运行事件、审批、取消来源、历史保存、计费、输入租约仍各有唯一所有者。
SDK 类型转换到内部事件/领域对象属于应用职责，可以保留；原始 wire JSON/SSE 的另一套解析不是。

## 手写例外规则

每个例外必须同时具备：

1. 本系统现有或用户明确要求的功能确实需要它。
2. 查过锁定 SDK 的 API、类型、扩展接口，确认 SDK 未提供。
3. 记录缺失功能、源码依据、最小适配范围、测试与删除条件。
4. SDK 原生支持的接口和类型优先；例外不能扩张成第二套客户端、通用 JSON 解码器或 SSE parser。
5. SDK 已支持后删除例外；不把“旧代码已有”“某中转偶尔这样返回”作为保留理由。

不预先批准保留 reasoning_content fork、DeepSeek tokenizer 或某一旧图片合约。
需要时在 P0 逐项证明；可用 SDK/显式配置完成的旧分支直接删除。供应商名称作为用户配置数据
可以存在，不承担隐藏协议选择或参数覆盖逻辑。

## 任务顺序与验收

### P0：建立能力清单、SDK 差距表和失败基线

完成证据：[P0 能力/缺口/删除清单与验证报告](2026-12-06-sdk-protocol-p0.md)。
21 项 SDK 探针通过；2 项显式生产红测试复现。生产链路未切换，必要例外限于报告登记边界。

- 覆盖核查报告中的 13 个文件，并补上 Messages、应用模型工厂、辅助模型消费者和历史 DTO。
- 对现有需求逐项列出 SDK 对应类型/API；覆盖 function/custom/native tool、并行工具、
  tool result、图片、reasoning/signature/encrypted replay、usage/cache usage、错误和结束语义。
- 锁定版本、许可证与维护来源，审查本地 async-openai fork 相对上游的改动。
  不能继续依赖“借鉴目录里恰好有一份修改过的代码”而不记录来源。
- 核实 SDK 的 base URL 拼接、认证、redirect、代理、错误元数据、取消、超时和重试行为。
- 先用真实本地 HTTP 夹具构造红测试；只允许合成提示和凭据，保留失败证据。

交付：三协议能力矩阵、待删除清单、经证明必要的 SDK 缺口清单、可重复运行的红测试。
未证明的字段兼容性不能在后续凭猜测补 JSON。

### P1：接通 SDK 客户端与现有运行控制

完成证据：[P1 接入与运行控制报告](2026-12-06-sdk-protocol-p1.md)。三协议 typed SDK 入口
及现有取消/预算已闭环，本机 HTTP 与数据库当前 Chat 模型的合成实测通过。
普通会话的完整请求/事件投影尚未切换，按 P2—P4 逐协议替换，绝不把 P1 视为全部迁移完成。

- 在现有 ModelClient/协议工厂中配置两套 SDK 客户端，凭据和 URL 来自原 registry。
  不新建独立会话、运行入口、事件存储或模型配置注册表。
- 使用 SDK 的可配置 HTTP client/service、request options、流取消接口；只有缺口表确认
  SDK 无法表达的运行控制才补最小包装，不另造请求发送器或拆帧器。
- 明确唯一重试所有者：保留内核分类重试和计费所有权，关闭或精确约束 SDK 自带重试，
  测试统计实际 HTTP 次数，防止三次乘多次的隐形放大。
- 将现有连接、响应头、空闲、取消语义迁到 SDK 接入边界；不得把 reqwest 的总 timeout
  当作流空闲 timeout。验证输出进展可跨越准备预算、真正空闲可终止、取消能释放连接。
- 错误转换保留 HTTP 状态、SDK/provider code、request ID、Retry-After，日志不含密钥和正文。

交付：SDK 真正发出并解码本地 HTTP/SSE 请求的最小闭环。测试替身移到 SDK HTTP 夹具，
不再为了兼容原 MockTransport 而在生产侧保留旧网络链路。

### P2：完整替换 Responses

代码/专项记录：[P2 Responses 替换与验证](2026-12-06-sdk-protocol-p2.md)。
生产Responses只走SDK；已移除旧parser/发送回退。用户补充LaySoAi凭据后，Responses生产短文本
验收已通过，并补齐有依据的元数据事件SDK缺口。P6继续长输出/历史/计费及桌面组合验收。

- 用 async-openai 请求与 item/tool 类型直接构造请求，调用 Responses API。
- 消费 SDK ResponseStreamEvent；只做类型化事件到现有 ModelStreamEvent/领域结果的映射。
- 覆盖文本、reasoning、函数/自定义/原生工具、图片、usage、终态及历史续接。
  已有原生工具能力若 SDK 缺少，必须回到缺口清单处理，不能悄悄过滤。
- 删除请求 JSON 拼装/覆写、raw Value 按 type 解码和旧 Responses 生产入口。
- 对 stream/ 子模块逐个判断：语义身份/顺序/内部累计按需要收敛；wire 字段解析随 SDK 接管删除。

验收：正常与异常分包、错误/截断、usage、工具参数增量、重试回退草稿、历史重开和真实 SDK 调用；
生产 Responses 请求只走 SDK，不允许失败后回到旧 parser。

### P3：完整替换 Chat Completions

实施/验证记录：[P3 Chat SDK迁移](2026-12-07-sdk-protocol-p3.md)。Chat生产入口使用SDK命名类型、
原生HTTP/SSE及chunk解码。画布独立管理链路不在本计划范围。已删除宽松回退与推理Files自动重发；真实LaySoAi生产短文本通过。
完整检查结果和既有Messages失败见报告，不将专项通过等同workspace/桌面通过。

- 使用 SDK Chat 请求/消息/工具类型，调用 Chat API；不再先手拼 JSON 再 round-trip SDK。
- 消费 SDK chunk 类型，删除标准路径和 permissive 手写路径的双解码。
- 删除域名/模型名决定 max_tokens、user_id、thinking 等字段的隐藏改写。
  参数必须来自 SDK 合约和显式能力配置；缺字段时按例外规则处理。
- 保留系统需要的多工具关联、语义累计和计费投影，不保留第二份 wire DTO。

验收：文本、reasoning、并行工具、工具结果、图片、usage、DONE、length/content_filter/异常结束、
错误与取消；不支持的必需能力不能被静默丢弃或冒充成功。

### P4：完整替换 Anthropic Messages

实施及验证记录：[P4 Messages SDK 迁移](2026-12-07-sdk-protocol-p4.md)。
生产 Messages 已切换 SDK 请求/HTTP/事件类型；旧发送、二次解码、自动路径和缓存规则已删除。
完整验证范围和后续 P5/P6 边界以该记录为准。

- 由 anthropic-sdk-rs Messages API 发送流式和系统需要的非流式请求。
- 使用 SDK MessageCreateParams、ContentBlock、MessageStreamEvent 等类型；删除手拼正文、
  raw JSON 预解析后再二次解析、项目自己的 Messages SSE 通道。
- 删除官方域名到 /anthropic 路径的自动改写和按模型名称选择 thinking/cache 的逻辑。
  保留用户配置的 URL、显式参数和 SDK 定义的认证语义。
- 保留 tool_use/tool_result、thinking/signature、图片、cache usage 与错误的完整内部投影。

验收：多块交错、工具参数增量、signature、工具回传、流终止/取消、缓存计量、错误与历史续接。

### P5：替换配套 API 与清除模型特判

第一批实施与验证：[P5 Models/Files 与测试边界迁移](2026-12-07-sdk-protocol-p5-management.md)。
已切换 SDK 模型发现和显式 Files 操作，删除旧上传/自动缓存及已替代测试路径；
后续规则清理及附加能力缺口审查见 [P5 第二批：显式模型能力与规则清理](2026-12-08-sdk-protocol-p5-policy.md)。
capability/thinking 的名字规则及模型家族提示词已删除；剩余旧测试夹具和完整验收归 P6。

- Files 上传/删除/响应元数据与模型列表改用相应 SDK API、类型及端点配置。
- 取消给所有客户端强绑 DeepSeekImageFileCache；删除通用 file-api-、固定 TTL 和剥 /v1 规则。
  供应商未声明支持上传时不得先试特殊接口再静默回退。
- 清理 sampling/thinking/capability 等按名字推断与强制改参的旧规则，显式配置保持原意。
- 官方模型的精确离线 tokenizer、余额/搜索等非三协议附加能力也列入审查；SDK 不提供但仍需的
  功能只能作为有依据的例外，不能混进推理请求协议或因迁移丢失既有计费数据。
- 兼容历史文档与文件引用；不删除远端用户文件，不用迁移重发或重算已记账请求。

验收：标准 SDK Files 和模型发现夹具、不同 base URL、缺能力/无效引用、重启恢复、历史兼容、
凭据不跨站发送，未授权时不对外上传真实用户文件。

### P6：删除旧实现、全链路验收和交付

- 所有调用方切换完成后删除原 ReqwestTransport、SseParser、旧 WireCodec 发送/解码职责、
  双 DTO、手写 fallback、仅为旧机制存在的依赖、测试与失真注释。确有非推理消费者时先迁移它们。
- 仅重写模拟旧 parser 的测试；真实行为、失败、重连与持久化测试必须保留或改到 SDK 网络边界。
- 三协议 × 主循环/子代理/辅助请求，统一验证取消、重试、错误、usage、成本及历史恢复。
- 真实中转使用合成内容，记录 SDK 版本、协议、参数、首事件/响应时长、request ID 和终态。
  生产页面验证流式输出、工具展示、切换会话/刷新/重启；桌面重启要避开正在执行的任务。
- 格式、模型/运行时/AppCore 测试、workspace 检查、CLI、Tauri/前端构建按受影响范围执行，
  全量失败需定位，不能把专项通过当作所有门禁通过。

交付：三协议生产调用都由 SDK 完成；旧解析/传输不能到达；全部手写例外有可验证缺口记录；
能力矩阵无漏项，usage/历史/权限与取消未丢失，提交和测试证据可审查。

## 执行纪律

- 每阶段采用 TDD：失败场景 → SDK 实现 → 同场景与相关回归 → 删除该阶段已替代的生产链路。
- 按 P0 → P1 → P2 → P3 → P4 → P5 → P6 推进；分阶段可审查提交，不把所有路径重写成大提交。
- 迁移过程中未迁移协议可继续使用其原入口；单个已迁移协议不能同时保留旧 fallback。
- 不引入新的权限选项、供应商替换、默认模型切换、UI 按钮或未经要求的功能。

## 已查证的 SDK 依据

- async-openai 0.43.0：Cargo features 区分 types 与 API；Responses::create_stream、
  Chat::create_stream 调用 SDK post_stream；Client 提供 with_http_client/with_http_service。
  依据当前本地依赖 `借鉴/async-openai/async-openai/`，不能将 fork 的扩展误称为上游原生能力。
- anthropic-sdk-rs 当前锁定 16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7：ClientOptions 提供
  base_url、timeout、max_retries、http_client；Messages 提供 create_stream 与 options 接口。
  这些接口存在不等于全部约束已可表达，具体能力必须在 P0/P1 实测。
- 任务证据来自 `2026-12-06-model-sdk-migration-audit.md`；该报告较宽的“保留供应商规则”
  建议已被本轮用户的严格 SDK 优先与例外条件取代。

计划最初提交时仅制定步骤；当前 P0—P4 的实现与专项验证分别记录在各阶段报告中。
P5/P6 及完整验收仍需继续，不能用单阶段专项通过替代全系统验收。
