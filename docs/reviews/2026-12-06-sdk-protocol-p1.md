# 三协议 SDK 替换 P1：客户端与运行控制

日期：2026-12-06。范围为 P1，完整的请求/历史/事件业务投影仍由 P2—P4 完成。
这次交付不是“所有普通会话已换 SDK”。

## 入口与所有权

`ModelClient::stream_sdk(SdkRequest, 现有取消标志)` 使用同一个 ModelConfig 中的 URL、
凭据和 wire_mode。显式协议不匹配在发请求前失败；不按域名/模型名推断协议或改写路径。
Responses/Chat 用 async-openai 原生 create_stream，Messages 用 anthropic-sdk-rs 原生
create_stream；返回 SDK 已解码的类型事件，失败不转旧 HttpTransport/SseParser。

新增的是既有 ModelClient 内的 typed 接入边界和可复用连接池，不是新的 run store、
会话、模型 registry、事件存储、审批或取消中心。取消复用 ToolExecutionContext 的现有
AtomicBool 兼容通道。已有 ModelAgent 仍调用旧业务投影，P2—P4 逐协议切换并删除旧入口，
不通过“SDK事件再序列化成JSON交旧parser”的方式伪装迁移。

SDK client 按次请求绑定认证与安全元数据，连接池由 ModelClient 中的 SdkRuntime 复用；
需要宿主代理/TLS设置时通过 with_sdk_runtime 注入，不接收模型生成的网络配置。
默认无额外总请求 lifetime；外部若显式传入带总 timeout 的 builder，该总策略仍由调用方负责。

## 依赖与缺口收口

正式生产 Cargo 依赖移到 `vendor/model-sdks/` 的固定 runtime 快照。上游 commit、MIT
许可证、修改范围、逐文件审核和可重新生成的差异见该目录 README/patches。
参考目录只用于核对来源，未修改其 working tree。

这一步是 P0 要求的可重建来源治理：避免依赖忽略目录中的未提交 fork。两套 SDK 的
请求序列化、发送、SSE 拆帧和类型解析仍由 SDK 完成；本项目不增加成功 wire parser。
对 SDK 的修改严格限于 P0 已证明的背压/脱敏/5xx/owned response hook 缺口。
Anthropic owned hook 默认恒等，对其他消费者无影响。

P0 Chat E1 的 thinking/replay/cache 缺口仍待 P3，不能因本次最小请求通过而宣称覆盖完成。
Files/模型发现与附加 API 仍由 P5 迁移。本次未改 provider/模型选择、权限UI或沙箱。

## 运行约束

- SDK retry 与 reqwest 底层自动 retry 都关闭，内核分类重试仍是唯一所有者；429 本机
  三协议实测每次 stream_sdk 只有一个 HTTP 请求，Retry-After 不在 SDK 内 sleep。
- 准备/响应头预算复用 TransportTimeouts.first_byte/total；成功返回后不再套总 lifetime。
  流空闲按原始 body 字节判断，心跳可延长空闲预算，不用 typed event 间距冒充 byte idle。
- Anthropic 自带 request.timeout 通过原生 before_request hook 清除，防止活跃长流被
  固定 lifetime 截断。生命周期取消包围创建与消费，返回错误/EOF时立即 drop stream。
- 关闭全部 redirect，禁止 Authorization/x-api-key 跨 origin；凭据 header 标为 sensitive。
  明确校验 URL scheme、host、user-info/query/fragment 与认证 header，SDK构造不接纳换行密钥。
- 请求沿用48MiB编码字节预算，错误响应沿用64KiB，成功 stream 新设有限64MiB字节预算；
  byte wrapper 只计数/透传，不拆帧、不解JSON。OpenAI SDK queue 改为16项有界背压。
- 状态码、允许的provider code、request ID、Retry-After 投影到既有 CoreError::Provider。
  长度/字符/凭据回显过滤应用于标识字段。原始provider message只在内存中供现有分类器判断
  context overflow/overload等语义；随后换成安全原因，不输出响应正文或密钥。
- SDK 解码失败日志移除原文；A LogLevel::Off，应用仅输出安全状态/标识。超大响应有明确
  非重试类别，防止服务器用大响应触发内核无效重复下载。

## TDD 与本机验证

回归测试：`crates/deepagent-models/tests/sdk_runtime.rs`，真实 loopback HTTP fixture，
服务端捕获请求路径、认证结构、次数并观察 socket关闭。fixture 抽取自 P0，只复用测试
服务器，不复用生产旧 parser。另有 SDK http 模块边界测试验证请求/成功响应的字节预算。

红绿证据：保留 SDK 总 timeout 时，`active_and_heartbeat_streams_outlive_preparation_budget_in_all_protocols`
在持续心跳中返回 sdk_timeout，Cargo exit101；清除总deadline并分离预算后通过。
原始日志：`D:/DeepAgent-TestTemp/sdk-p1/total-timeout-red.txt`。
响应头/流空闲的预算独立性也有回归，不能因为body idle较短就提前终止尚未到期的headers等待。
该场景先使用底层read_timeout复现无响应头时提前超时（exit101），再改为headers之后
byte wrapper的独立timeout；日志 `header-vs-idle-red.txt`，最终15项HTTP回归通过。

覆盖三协议 SDK请求/解码、认证与base前缀、SDK禁重试、状态/code/request ID/Retry-After、
准备超时、心跳与长流、流空闲、headers前取消、流中取消、背压时drop关闭连接、错误体
限额、协议不匹配/预取消/非法header不发请求、redirect、malformed类型错误及日志脱敏。

P0 21项探针继续跟随受控SDK复跑；其中5xx探针从记录旧缺失改为验证code保留。
P0两个生产红测试仍显式失败，说明P2/P3旧业务入口还未替换，不把它们静默取消。

## 数据库现有模型实测

`crates/deepagent-app-core/examples/model_sdk_p1.rs`：默认只检查当前启用的模型选择，
传 `--execute` 才发送一个固定合成提示。原数据库只以 SQLite READ_ONLY 打开，用 VACUUM
生成D盘临时快照，再在快照上构造 SettingsService → build_chat_model_client → stream_sdk。
不对真实应用库执行 Database::open 的迁移/恢复，不写真实会话、不创建任务或工具调用。
密钥通过现有 SqliteSecretStore/OS keychain 读取，外层拒绝写删 keychain。

合成调用结果：数据库选中的 `gpt-6.1-sol` / `chat_completions`。首次7个事件、首事件
4267ms；最终检查固定标识的版本仍为7个事件，首事件/完成3345ms、终态finished、
markerMatched=true。只输出是否匹配，绝不打印实际正文或密钥。

```powershell
$env:TEMP='D:/DeepAgent-TestTemp/sdk-p1'
$env:TMP=$env:TEMP
cargo run -p deepagent-app-core --features keychain,web --example model_sdk_p1 --target x86_64-pc-windows-msvc --offline -- --execute
```

只对当前选择的Chat路由做了真实付费服务调用，Responses/Messages使用本机合成服务测试；
未擅自启用其他provider、修改数据库模型选择或自动探测全部账户。

## 验证限制

普通Tauri会话与完整三协议历史/usage投影未验收，属于后续阶段；本轮未重启桌面或跑GPUI。
模型全量回归发现既有 `messages_client_uses_messages_endpoint_and_neutral_result` 失败：
旧 `messages/mod.rs::api_root` 会将 api.deepseek.com 改到 /anthropic，与测试预期冲突；
HEAD已有该分支，本轮未改动它。按计划P4删除旧路径规则；新SDK入口不含该规则。
Windows链接仍报告LNK4098/LNK4099，未用linker flag掩盖。

最终专项验证：

- `cargo test -p deepagent-models --features http --test sdk_runtime --target x86_64-pc-windows-msvc --offline -- --test-threads=1`：15项通过。
- `cargo test -p deepagent-models --features http --lib sdk:: --target x86_64-pc-windows-msvc --offline`：2项字节预算测试通过。
- `cargo test -p deepagent-models --features http --target x86_64-pc-windows-msvc --offline --no-fail-fast`最终复跑：470通过、1失败、8忽略，唯一失败为上述旧Messages域名改写断言。P1所有新增测试通过。
- `./tests/sdk-protocol-p0/run.ps1`：exit0；21项绿色通过，2项指定生产红测试仍以Cargo exit101失败，脚本核对为已知迁移缺口。
- `cargo clippy -p deepagent-models --features http --tests --no-deps --target x86_64-pc-windows-msvc --offline -- -D warnings`：通过。
- `cargo fmt -p deepagent-models -- --check`、P0测试工程格式检查、修改的example专项rustfmt：通过。
- `cargo check -p deepagent-app-core --features keychain,web --example model_sdk_p1 --target x86_64-pc-windows-msvc --offline`：通过。示例声明现有keychain/web feature要求，普通无keychain构建不会误编译此验收入口。
- `cargo test --workspace --lib --features deepagent-models/http --target x86_64-pc-windows-msvc --offline --no-fail-fast`：4650通过、19失败、64忽略（36个target）。失败分布为AppCore15项（hook取消/超时、side-call事件断言、构建发现、PTY、运行环境探测等）、builtins3项Windows符号链接行为、SSH1项真实shell依赖查找。没有宣称workspace全绿，未在P1扩范围修复这些链路。
- 第三方来源审计：O269文件、A87文件；所有变化可由固定commit再生成补丁。保留上游文件原有空白与统一补丁的context空行；本轮自写文件的`git diff --check`通过，第三方目录的空白提示单独保留，不整库重排。

以上原始日志均在 `D:/DeepAgent-TestTemp/sdk-p1/`；不提交本地运行日志。部分全量失败发生
在原有链路/并发计时中，未把它们未经验证地一概认定为环境问题；额外隔离复测结果见交付记录。

隔离复测 `cargo test -p deepagent-app-core --features deepagent-models/http --lib call_usage::tests::side_calls --target x86_64-pc-windows-msvc --offline -- --test-threads=1`：5通过、2失败，仍是
`auxiliary_budget_rejection_precedes_dispatch_and_failed_writes_are_not_success`、
`missing_cost_service_keeps_auditable_usage_without_fabricating_a_ledger_row` 的事件为空断言。
该旧业务链没有调用 stream_sdk，不能把这些失败归因于真实中转或用SDK入口通过掩盖。
其余全量失败未逐项隔离复跑，均保留原始失败记录。
