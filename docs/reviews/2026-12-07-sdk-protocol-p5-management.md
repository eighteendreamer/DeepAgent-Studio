# P5 第一批：SDK 管理接口与测试边界迁移

基线提交：`8921ee1b`。本批落实 Models、Files 和已被替代的自动文件链路删除，
并迁移与其相关的标题、费用和图片测试。**P5 尚未全部完成**，剩余项列在末尾。

## 生产变更

- OpenAI 风格模型发现使用 async-openai `models().list_byot()`；SDK 负责 HTTP、
  认证、状态码、JSON 解码。`ModelDiscovery` 不再调用旧 `get_json_authenticated`
  或 `serde_json::from_str`。没有 SDK 失败回退到旧 GET 的路径。
- 原生 Messages 使用 anthropic-sdk `models().list()` 及其分页类型，SDK 产生原生
  `x-api-key`、版本和分页参数；拒绝游标不前进，不把第一页当完整列表。
- 目录保留显式配置的部署路径，不再将 `api.deepseek.com/anthropic` 特判为站点根目录。
  Messages 的标准 `/v1` 资源后缀仅按 SDK 固定端点合约归一，部署前缀不变。
- `SdkRuntime` 暴露 SDK 类型的 `create_file`、`upload_message_file` 和 `delete_file`。
  上传 purpose、expiration、filename/bytes 均来自 SDK 请求类型，没有固定 TTL、
  隐式上传探测、推理失败后重传或私有 file-api- 前缀假设。
- SDK 原生负责两套 multipart 编码、上传元数据和删除响应解码；删除确认必须匹配
  请求的文件身份。文件 ID 只做路径段安全检查，旧 `file-api-*` 与其他安全不透明 ID
  都接受，拒绝 `/`、查询、fragment、百分号转义等路径逃逸。
- 管理请求复用当前 SDK 池、敏感头标记、响应字节预算、错误脱敏、请求 ID 和唯一重试
  所有权。管理响应保持 16 MiB 上限，模型发现保留 30 秒上限，不使用生成的 300 秒上限。
  上传 future 由调用方持有；取消/drop 会释放真实 SDK 连接。
- 已删除旧 Files multipart 发送/解析、`FileUploadRequest/UploadedFile` 重复 DTO、
  上传/删除的旧 HttpTransport 方法、DeepSeekImageFileCache 及 SQLite cache service，
  删除模型工厂的全局缓存强绑。仓库内全部引用同步移除，不保留无调用方的发送器。
- 删除 sampling 中按 Flash/Pro、思考和工具推断 top_p 的计算函数及旧模拟测试；
  历史证据 DTO 留存，当前请求继续保留调用方显式参数。其余名字规则还未删除。

没有迁移或删除用户数据库里的旧缓存记录，没有删除或重新上传远端文件。历史附件和
显式文件引用保持可读取。画布供应商管理、发送、解析和计费链路未修改。

## SDK 依据与最小扩展

- `vendor/model-sdks/async-openai/async-openai/src/model.rs`：Models::list 的 BYOT 扩展。
- 同 SDK `file.rs`、`types/files/file.rs`、`types/files/form.rs`：标准 Files API、请求、
  元数据、purpose/expiration 和 multipart 实现。
- `vendor/model-sdks/anthropic-sdk/src/resources/models.rs`：原生模型目录与分页。
- 同 SDK `resources/beta/files.rs`：Files 上传、删除及其类型。
- `reqwest-0.13.5/src/async_impl/request.rs::multipart`：SDK multipart 请求会设置已知
  Content-Length。现有预算检查增加对 SDK 产生的有界 multipart 与无正文 GET/DELETE
  的支持；未知长度仍拒绝，不新增 multipart 编码器。

OpenAI SDK 标准 `Model` 没有系统已有的 context_window、max_output_tokens、
input_modalities、effort 字段，且标准 created 等必填字段在现有兼容目录里可能缺席。
因此使用 SDK 文档支持的 BYOT，将现有领域目录 DTO 交给 SDK 直接解码。这是需要的
元数据扩展，没有原始 Value 预解析、另一套 HTTP 或 SDK fork。SDK 后续覆盖这些字段
与兼容形态时应回归后收回 BYOT 扩展。

Anthropic SDK 的 Models::list 没有 BYOT，原始 ModelInfo 同样缺少上述字段。
后续真实 HTTP 红测复现 `context_window: Some(123456)` 被丢成 None；为保留已有
显式元数据，在 SDK 的 ModelInfo 中增加四组可选字段及命名 effort 类型，宿主只做
字段到领域对象的转换。没有另建 parser 或从 ApiResponse 再解析 raw body。
本地变化已登记 vendor README，并重新生成 anthropic-sdk.patch、通过三 SDK 来源审计。

## 测试迁移纪律

测试只在 SDK HTTP 边界提供合成响应，SDK 仍执行真实序列化/解码；测试中的 JSON 是
服务端样本或请求断言，不是执行旧生产 parser 的替代链。

- MockTransport 的目录样本现在由 SDK HTTP executor 返回 JSON；生产不调用其旧 GET。
- 标题、费用、模型元数据、图片完整性/预算/模态 fixture 移到共用 SDK executor；
  不再实现可执行的旧流式 producer，旧 stream 入口直接 panic。
- 标题的等待和 I/O 失败发生在两个带 usage 的 progress 快照之后、终态之前。
  取消 drop 真实 SDK body future；不再模拟“成功终态之后继续等待或报错”。
  继续保留单次计费、重试归属、唯一主终态、取消、用户改名和数据库重开断言。
- SDK 会对不可信 HTTP/流错误文本脱敏，相关错误检查改为稳定的 provider/SDK code，
  没有删除费用、请求数、字节上限、摘要、重试、完整性或恢复断言。
- 原 `retained_image_reuses_deepseek_file_id` 的“自动上传一次”期望与 P3/P5 新合约冲突。
  改为验证三次请求均保留相同的已验证 inline bytes，重开数据库后仍一致，不隐式调用
  Files。显式 SDK Files 上传/元数据/删除用真实 loopback HTTP 单独覆盖。

## 验证记录

证据保存在 `D:/DeepAgent-TestTemp/sdk-p5/`，全部合成凭据、提示、附件和临时 SQLite。
未发送付费模型请求，未读写真实模型配置，未重启桌面或操作画布。

- 红测实跑：目录绕过 SDK GET；DeepSeek 域名改写；标准上传文件 ID 被旧前缀校验拒绝。
- 第一轮模型 crate 44 个目标：42 个通过；另两个暴露旧目录 fixture 未更新与原生目录
  样本缺少 SDK 必填字段/Content-Type。已按 SDK 合约迁移，错误/安全断言保留。
- 新管理接口 7 项专项通过；三协议 HTTP 48 项通过；模型库 269 项通过。
- AppCore 第一轮：费用 62 通过、4 失败；图片历史 17 通过、5 失败；元数据专项通过。
  本轮未将这几个失败作为产品变更依据：逐一迁移其旧 fixture，并用稳定错误码代替
  被 SDK 安全脱敏的文字；最终结果另行补充，不覆盖红测和首轮记录。

### 复测结果

- `messages_http` 4 项通过。目录样本补齐 SDK 必填类型/日期/展示字段与真实 Content-Type，
  Models 和 Messages 均验证 SDK 原生认证，不再要求旧目录客户端的额外 Bearer 头。
- `usd_accounting_e2e` 66 项全部通过；其中标题的 16 项原失败已通过 SDK HTTP 验证。
  保留可选 usage、单次计费、失败/取消费用、主运行终态不被标题改写及 SQLite 恢复断言。
- `kernel_v2_e2e` 中 `image_preparation::` 22 项全部通过，333 项未运行；这不是整个
  Kernel 目标通过。覆盖当前/历史图片、真实 DACL 拒绝、摘要校验、实际字节预算、
  503 重试与 529 不重试、取消、四种格式和数据库重开。
- `model_capability_partial_audit` 3 项通过。其目录已经从 SDK GET 边界返回，
  继续验证部分容量元数据的来源与上下文策略。
- 费用目标不再链接旧 EventSink producer；共享数据样本只有一份，剩余未迁移的
  Kernel/MCP 调用方暂时通过原回调模块使用同一份样本，不能因此宣称它们已迁移。
- 删除原缓存机制的模拟测试是替代机制删除，不是忽略失败；旧缓存不再属于生产行为。
  不拿测试总数量减少宣称通过率提高，也不将整仓旧失败列表直接扣减。

### 最终门禁与范围

- SDK 目录元数据扩展之后，管理 HTTP 7 项、原生头/错误 HTTP 4 项、Messages SDK
  HTTP 11 项再次通过。AppCore 的 66/22/3 项完成于该可选字段扩展之前；之后已执行
  上述直接管理/协议回归和完整严格类型检查，不冒称又重跑了整个 AppCore。
- `cargo fmt --all -- --check` 通过；修改过的 Anthropic SDK 源文件另行 rustfmt 检查通过。
- `cargo clippy --workspace --all-targets --keep-going --offline --target x86_64-pc-windows-msvc -j 1 -- -D warnings`
  最终通过，耗时 3 分 46 秒。范围为 Windows 当前默认功能集合，不是 all-features。
- 第三方 eventsource-stream 与 Cargo manifest 仍打印既有 warning，未宣称依赖警告清零。
- 修改源码的 diff 检查通过。生成 patch 中保留统一差异格式的空白上下文行；对
  anthropic-sdk.patch 单独执行 `git apply --reverse --check` 通过，并通过固定上游 SHA
  的三 SDK 来源审计。没有为消除格式提示破坏可应用的差异补丁。
- 本轮 36 个文件的新增内容扫描未发现常见密钥、token 或私钥模式。Cargo.lock 的
  原有改动，以及 GPUI、SSH、MCP、画布等已有 WIP 均不纳入本次提交。
- 没有重跑完整 Workspace 行为测试、真实付费 API、前端构建或新桌面交互。
  公共的旧 Files DTO/方法已移除，项目内所有调用同步更新；外部 Rust 调用方需切换
  到 SDK 类型的管理接口。SDK 目录失败会显式报错，不再使用旧 GET 兜底。

## 剩余范围

- capability.rs 的名字猜容量/思考，thinking.rs 的模型/域名别名和默认值仍需下一批
  迁移到显式能力配置；不能把这些表换个文件继续用于通用请求。
- tokenizer、余额等 SDK 不提供的附加能力仍需按 P0 的需求、缺口、最小边界和删除条件
  审查；不能因为 SDK 无接口就删除真实功能或混入推理协议。
- 其他 CLI、Hook、Cron、子代理和 Kernel 旧 Transport fixture 仍需按模块迁移。
  先前整仓 412 项剩余失败不能用本轮专项扣减推算，必须最后全量重跑。
- P6 仍需删除其余旧 SSE/传输职责，核对所有辅助调用方，并进行完整 Workspace、
  真实三协议 API 及新桌面实机验收。本轮没有宣称这些完成。
