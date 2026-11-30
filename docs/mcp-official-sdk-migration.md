# MCP 官方 Rust SDK 迁移步骤

日期：2026-11-30。选型：官方 `modelcontextprotocol/rust-sdk` 的 `rmcp = 3.12.0`。

## 范围与推进规则

替换 `deepagent-mcp` 内的协议与连接实现，上层保留插件、设置、ToolRegistry、审批、附件、RunStore 和生命周期策略。每步有独立验证和提交；某一步尚未完成，不能宣称整条运行链已切换。

本次是 SDK 迁移，不实现 Cua computer use、不更改电脑权限规则或 UI。后续电脑控制仍按用户确认的档位：请求批准禁止，替我审批和完全访问可进入现有权限判定；后台操作及临时环境清理由电脑控制实现单独验收。

## 分步实施

| 步骤 | 工作与删除范围 | 验收门槛 |
| --- | --- | --- |
| 1：依赖与契约基线 | 固定 SDK、确认 MSRV/features/license；跑现有测试；新增独立 SDK wire 探针。暂不切换生产连接 | 旧测试通过；SDK 接受当前旧协议与 Cua legacy 版本；错误握手拒绝；标准文本/图片/结构化证据保留 |
| 2：stdio 与生命周期 | 将真实连接切换到 SDK client service；删除被替代的握手/ID 分发/通知实现；只保留有必要的有界 IO、脱敏 stderr 和 Windows 进程 owner | 首次与重连均只初始化一次；并发/取消不串响应；环境隔离、消息上限、退出和后代清理回归通过 |
| 3：HTTP/SSE | 使用 SDK Streamable HTTP；保留现有配置入口、鉴权 header、有限预算和错误脱敏；删除手写 SSE/session 协议路径 | JSON/SSE、session、鉴权、取消及超限回归通过；不默认重放业务请求 |
| 4：统一工具适配与清理 | 统一发现、分页、目录变更、运行取消、连接代际和重连；删除遗留生产实现及失效测试 | 参数/schema admission、插件 owner、发现快照、图片、私有 metadata、未知扩展不回归；旧错误映射兼容 |
| 5：跨层验证和交付 | 相关 crate、workspace 和必要的 Desktop 构建；回看完整 diff，按任务文件提交 | 实际结果与环境限制记录完整；SDK 成为唯一生产协议实现；无隐式旧实现 fallback |

## 目前进度

### 第 1 步：已完成

- 迁移前命令：`cargo test -p deepagent-mcp --features http --offline`。
- 首跑有 16 项失败，均出现 Node shim 找不到 v24.18.1 或其后续等待超时；未修改业务代码来绕过。
- 只在验证进程的 PATH 前置已存在的 Node v24.22.3，重跑通过：173 项通过，2 项辅助测试按设计忽略。机器全局 PATH 和 Git 配置未修改。
- 根 workspace 固定 `rmcp = "=3.12.0"`，关闭默认 features；MCP crate 先开启 `client`、`transport-async-rw`。HTTP features 等实际迁移时再启用。
- SDK 声明最低 Rust 1.88，与项目一致；验证机器 rustc/cargo 为 1.100.0，不能据此声称已经做过 Rust 1.88 的实际构建。
- `official_sdk_contract` 用真实 JSONL framing 和独立 duplex peer 验证 SDK，未借用当前手写 McpClient；`2025-06-18` 是 Cua 的协议夹具，不是已编译运行过 Cua。
- 当前生产连接仍走原实现；第 2 步切换前必须保持此事实清晰。
- 探针实际发现：rmcp 3.12.0 的 legacy initialize 不拒绝服务端返回的未知版本。新增 `sdk::LegacyVersionGuard`，在 SDK 接收握手响应时用 SDK 的已知版本集合做宿主准入，拒绝未知版本及尚未接入的无 initialize 协议，确保拒绝发生在发送 initialized 前。握手顺序、ID 和连接循环仍由 SDK 负责，不复制其实现。
- SDK 接入后的完整回归：`cargo test -p deepagent-mcp --features http --offline -j 1 --quiet`，176 项通过，2 项辅助测试按设计忽略。此前默认并行编译测试程序触发 Windows 页面文件不足；单编译任务重跑通过，未更改系统页面文件或资源配置。
- `cargo fmt --all -- --check` 通过；`cargo clippy -p deepagent-mcp --all-targets --features http --offline -- -D warnings` 通过；文档本地链接检查通过。
- 未执行实际 Rust 1.88、Linux/macOS、真实 Cua/REA 连接、workspace 全量测试或 Desktop 构建。本步仅增加 SDK 准备边界及契约探针，生产连接尚未切换；这些后续验证分配到第 2–5 步。

### 第 2 步：stdio 生产连接迁移

- stdio 的真实握手、wire ID、响应等待与关联、取消通知路由及连接循环交给 `rmcp::service`。`McpClient` 的既有调用接口通过 `initialize_session` 适配 SDK，重复初始化读取同一连接的结果；重连工厂继续复用这一入口。客户端本地 ID 仍服务现有 HTTP/mock 契约，与 SDK 的 wire ID 分离。
- 删除 stdio 的旧 `ResponseDispatcher`、响应 oneshot 分发表和 wire ID 分配器。宿主仅保留有界 IO、环境白名单、脱敏 stderr、Windows Job Object，以及派发阶段/取消控制；后者不保存响应发送端，不替代 SDK 的响应关联。
- **本地设计：无损 IO 适配。** SDK 标准结果类型不能完整保存未知扩展，因此通过官方 `Transport<RoleClient>`、`CustomRequest`、`CustomResult` 扩展点接入现有无损 DTO。初始化交给 SDK 的类型校验，另保存原始结果；业务响应使用 custom result 交还现有工具投影。解析前仍执行消息预算，重复/无主响应不进入结果缓存。用真实子进程验证 `_meta`、未知 content、text 扩展、structuredContent 与初始化扩展不丢失。
- **本地设计：原生 IO 与 SDK 生命周期衔接。** 保留原有 Windows 写入/flush 边界与最后 owner 的进程清理能力，避免 SDK 的 EOF 清理提前终止仍由宿主持有的后代进程。公开的底层 raw transport 测试接口使用 SDK `serve_directly`，正常 App/registry 连接使用 SDK 完整握手；没有旧 stdio fallback。
- 取消继续区分未派发与远端结果未知；排队取消用原子准入阻止未发请求进入写入，部分 frame 中断使连接失效。调用 future 被丢弃后，SDK 独立持有 writer：完整 flush 后只取消该请求，保持共享连接；未完成写入仍使连接失效。清理名额保留到 SDK 等待项退出，超时终止连接以释放残留状态。
- 首连、重连均验证一次 initialize/initialized；stdio 采用 SDK 的 `LATEST_WITH_INITIALIZE`（固定版本中为 `2025-11-25`）发起协商，同时接受已验证的 `2024-11-05` 和 Cua legacy `2025-06-18`。AppCore 的握手契约断言同步到 SDK 广告版本，HTTP 的旧版本常量不变。Cua 使用协议夹具验证，没有运行真实 Cua/REA。业务调用断连后不重放，仅为后续新调用恢复连接。
- HTTP/SSE 仍使用原实现与原握手验证，留待第 3 步；工具 registry/adapter、权限、插件、设置和 UI 没有在本步迁移。

本步验证：

- `cargo test -p deepagent-mcp --features http --offline -j 1 --target-dir target/mcp-sdk-step2 --quiet`：181 项通过、2 项辅助测试按设计忽略；验证进程使用与第 1 步相同的 Node v24.22.3，未修改全局 PATH。
- `cargo clippy -p deepagent-mcp --all-targets --features http --offline -j 1 --target-dir target/mcp-sdk-step2 -- -D warnings`、`git diff --cached --check` 和文档本地链接检查通过。全仓库格式检查前次通过；收尾复查时其他并行工作新增的 `deepagent-persistence/src/model_pricing.rs` 等文件有格式差异。本次修改的全部 Rust 文件单独 `rustfmt --edition 2021 --check` 通过，没有格式化其他任务文件。
- `cargo test -p deepagent-app-core --offline -j 1 --test mcp_stdio_dispatch --test mcp_environment`：2 项通过、1 项子进程辅助测试按设计忽略。
- 随后执行 `cargo test -p deepagent-app-core --offline -j 1 --test kernel_v2_e2e mcp_`，被其他并行修改产生的 AppCore 编译错误阻塞，未运行到测试：包括 `cost_service.rs`/`run_finalizer.rs` 的 `cost_usd`、`cost_yuan`/价格字段契约不一致，以及 `service.rs:764` 的 tuple/Option 分支不匹配。Kernel 的 MCP 集成验收仍待仓库恢复可编译后补跑；没有将这些无关文件纳入本步修复或提交。
- `cargo test --workspace --offline -j 1` 已执行，编译受未修改的 `crates/deepagent-app-core/src/subagent_runner/subagent_resume_tests.rs:449` 阻塞：`TrackedSubagent` 初始化缺少 `view` 字段；本步没有修复该无关测试，不能宣称 workspace 全部通过。
- 未执行 Desktop 构建/界面验收、真实 Cua/REA 连接、Rust 1.88 或 Linux/macOS 验证。本步未修改 Tauri command、前端类型或 UI。

### 第 3 步：HTTP/SSE 生产连接迁移

- HTTP 和原有 `sse` 配置统一使用 `rmcp::StreamableHttpClientTransport`。SDK 负责握手、session、协议版本 header、请求 ID/响应关联、GET 通知流、取消路由及关闭时的 DELETE；删除旧的 POST/session 管理、`parse_sse_response` 和手写取消通知。此处的 `sse` 延续原系统的 Streamable HTTP 含义，不是新增独立 endpoint 的旧 HTTP+SSE 协议。
- 通过 SDK `StreamableHttpClient` 接口复用现有 reqwest 0.12 客户端；没有为 SDK 内置 reqwest 适配额外引入另一版 HTTP/TLS 栈。启用 `transport-streamable-http-client`，新增与 SDK 相同的 `sse-stream` 0.2.6（MIT OR Apache-2.0）解析依赖及 workspace 已有的 futures。
- **本地设计：有界、无损 HTTP IO。** JSON、SSE、错误、202 通知和 DELETE 响应在解析或状态处理前计数。延续原来的整个 HTTP body 预算，SSE 也按累计原始字节拒绝超限，不将其放宽成无限数量的小 event；GET 通知流采用同一有限预算。JSON 直接使用 SDK custom result；SSE 在 SDK 类型解码前保留已准入请求的原始结果，在 transport receive 边界还原 custom result，避免未知 content/text/result/初始化字段丢失。该状态只存证据和准入阶段，不存响应发送端。
- **本地设计：过滤无主 SSE 响应。** SDK 在 POST 流中收到首条 response 后会结束该流；宿主在交给 SDK 前排除不属于当前请求的 response，保留原实现按 ID 查找的行为，避免无关帧提前结束真正的响应。畸形 SSE 的错误只报告类别，不带响应体。
- 明确关闭 SDK session 过期重试、SSE 自动重连/恢复、reqwest 自动重试与重定向；404 过期或丢失响应返回现有错误体系，由现有 `ReconnectingTransport` 为后续新调用恢复，业务请求不重放。初始化和运营请求均采用与 stdio 相同的 SDK 版本准入，支持已验证的旧协议和 Cua legacy 协议。
- 取消立即结束用户等待；后台 SDK 清理最多 1 秒，期间保留并发名额与调用证据，排队取消不会发出请求或取消通知。1 秒预算覆盖底层连接器默认 300ms 的 IPv6/IPv4 回退等待，避免原先 100ms 导致 localhost 控制请求尚未建连就被取消。底层 HTTP future/流绑定连接生命周期；显式 close、丢弃或启动取消释放 IO，DELETE 自带有限超时。
- **本地设计：启动阶段关闭。** rmcp 3.12 的 HTTP worker 在等待 initialized 时只等待消息通道，取消令牌不会打断该等待；协议拒绝时释放 SDK transport/sender，避免等待 SDK close 形成死锁。已进入 initialized 的连接继续等待 SDK 的有限关闭和 DELETE；拒绝未知协议的真实 HTTP 回归用于验证这一边界。
- 配置入口、headers、response_limit_bytes、插件 owner、工具权限和审批保持现有边界；配置 header 标记为敏感，网络和解析错误不附带 URL、凭据或响应体。stdio 与 HTTP 复用同一个 SDK 通知 handler；没有新增 UI、Tauri command 或新旧后端开关。

本步验证：

- `cargo test -p deepagent-mcp --features http --offline -j 1 --target-dir target/mcp-sdk-step2 --quiet -- --test-threads=1`：184 项通过、2 项辅助测试按设计忽略。沿用现有独立构建目录，验证进程前置已验证的 Node v24.22.3，未更改全局环境。首轮已有 Windows Job Object 夹具启动超时，最终串行复查通过；没有更改该夹具或放宽其断言。
- 真实 HTTP 新回归覆盖 JSON 与不结束的 SSE body、无主响应、未知扩展、同一连接只初始化一次、鉴权/session/version header、GET 通知、DELETE、已派发取消和共享连接复用、排队取消不发出请求或通知、404 后不重放与后续新调用恢复、畸形 SSE 脱敏，以及未知版本在 initialized 前被拒绝。既有 JSON/SSE/错误/202/chunked/伪造 Content-Length 的预算测试及丢失 HTTP 响应的 unknown outcome 回归通过。
- `cargo clippy -p deepagent-mcp --all-targets --features http --offline -j 1 --target-dir target/mcp-sdk-step2 -- -D warnings` 通过。
- `cargo check -p deepagent-mcp --no-default-features --offline -j 1 --target-dir target/mcp-sdk-step2` 通过，HTTP 依赖仍由 feature 控制。
- 本次全部 Rust 文件的 `rustfmt --edition 2021 --check`、任务 diff 检查通过。`cargo fmt --all -- --check` 复查只报告其他并行工作中的 `crates/deepagent-app-core/src/cost_service/pricing_tests.rs:69` 格式差异，未修改该文件。
- `cargo test --workspace --offline -j 1` 已尝试，编译至 AppCore 后以退出码 `-1` 结束，日志没有编译诊断或最终测试结果，原因未确认。本步不能宣称 workspace 全量通过；完整跨层验收仍需后续补跑。
- 未执行 Desktop 构建/界面验收、外部真实 MCP/Cua/REA 服务、Rust 1.88 或 Linux/macOS 验证；本步没有 UI/Tauri 契约变更。

### 第 4 步：统一工具适配与清理

- SDK 客户端信息、协议广告版本和 list_changed handler 收敛到同一个构造入口；两种传输共用初始化/业务结果适配与 JSON-RPC 响应/错误投影。原始未知扩展继续交给现有 `ToolCallResult` 和宿主 metadata/image 投影，不直接序列化 SDK 的有损标准工具结果。
- 删除 `McpClient` 内的旧握手 DTO、固定版本准入与手写 initialized 顺序。真实 stdio/HTTP 使用各自 SDK service；既有自定义 `McpTransport` 返回 `None` 时，使用 SDK 握手兼容适配，保留方法签名、原始初始化扩展与 typed transport 错误。兼容适配只关闭自己的握手 service，实际宿主连接留给后续业务调用；失败仍由现有 client 关闭 owner，没有旧协议实现 fallback。
- 普通 registry 调用委托同一个携带 `ToolExecutionContext` 的派发入口；分页、schema/参数准入、owner/别名、目录快照与刷新、连接代际和重连继续复用已有 `McpClient`/`McpRegistry`/`ToolCatalog`/`ReconnectingTransport`，没有第二套工具注册或重试策略。
- 删除无仓库调用方的手写 `SseFrames` 解析器、公共导出及仅测试旧解析器的三项测试。**辅助 API 兼容性变化：** 外部代码若引用 `deepagent_mcp::SseFrames` 或 `protocol::SseFrames`，需切换到 SDK/`sse-stream`；仓库内已全局检查，没有遗漏消费方。`MCP_PROTOCOL_VERSION` 留作历史兼容常量，生产协商使用 SDK。其余客户端、registry 和传输公共方法签名保持。
- 新增同一合成 RPC 服务在 stdio/HTTP 两种真实连接上的工具链回归，经过 registry、adapter 和现有 ToolRegistry：验证分页与坏 schema 隔离、opaque cursor、插件式 owner 与稳定别名、Network 权限拒绝与参数拒绝不派发、deferred/source、图片宿主存储引用、私有 metadata/未知扩展、业务 `_meta`、JSON-RPC/工具错误、目录更新与冻结快照、运行取消及断连后的 unknown outcome 不重放、跨连接分页不发布混合目录。
- README 同步到 SDK 架构与接口清理；配置、权限档位、审批、RunStore、插件管理和 UI 没有新增实现。

本步验证：

- `cargo test -p deepagent-mcp --features http --offline -j 1 --target-dir target/mcp-sdk-step2 --quiet -- --test-threads=1`：186 项通过、2 项辅助测试按设计忽略。新工具链回归的三组测试均实际执行 stdio 与 HTTP 两种模式；另有自定义 transport 初始化扩展/所有权、typed 超限失败保留与 owner 只关闭一次的回归。
- `cargo clippy -p deepagent-mcp --all-targets --features http --offline -j 1 --target-dir target/mcp-sdk-step2 -- -D warnings`、`cargo check -p deepagent-mcp --no-default-features --offline -j 1 --target-dir target/mcp-sdk-step2`、`cargo fmt --all -- --check` 和本次 Rust 文件的单独格式检查通过。
- 先执行 `cargo test -p deepagent-app-core --features web --offline -j 1 --test kernel_v2_e2e mcp_`，在 LLVM 编译该集成测试时内存不足，未运行到用例；同一时段 MCP 构建出现 Windows 页面文件不足（os error 1455）。随后单独、串行重跑 MCP 全套通过，未调整系统内存/页面文件、未停止其他任务进程或修改测试断言。
- `cargo test --workspace --offline -j 1 --quiet -- --test-threads=1` 已执行，编译 `deepagent-app-core` 库时出现 `memory allocation of 1280 bytes failed`，命令退出码 101，未完成全仓测试；不能宣称 workspace 全量通过。未执行 Desktop 构建/界面验收、实际 Cua/REA、Rust 1.88 或 Linux/macOS；图片门槛在 MCP 层使用宿主 image store 测试实现验证引用与顺序，不能替代 AppCore 真实附件入库/模型发送的最终验收。

### 第 5 步：跨层验证和交付

- 复查真实连接选择、首次/重连初始化及工具发布链路：stdio 和 HTTP/SSE 均进入官方 SDK；自定义 transport 的握手兼容层也使用 SDK。宿主保留的无损 DTO、有界 IO、进程 owner、权限/审批与 catalog 不构成第二套协议会话；未发现隐式旧生产实现 fallback。
- 原 `kernel_v2_e2e` 整体编译再次触发 LLVM 内存不足。先通过命令行 `--config profile.test.package.deepagent-app-core.debug=0` 关闭 AppCore 测试调试符号，库编译成功，整体测试程序仍超限；于是将九个既有 MCP 模块移到独立 `mcp_kernel_e2e` 测试入口，复用原模块与夹具，不复制用例或重复注册。原 canonical schema hash 测试 oracle 提取到共享 support；其他 kernel 测试保留原入口。不更改仓库 profile、系统页面文件或其他任务进程。
- 新入口首次实际运行发现两项旧 wire 精确断言不接受 SDK 自动添加的 `_meta.progressToken`。依据本机 rmcp 3.12.0 `Peer::send_cancellable_request` 的统一请求路径与数值 token provider，明确检查 metadata 仅包含数值 progressToken，再严格比对原工具名、业务参数和恰好一次调用；没有删除生产 metadata、跳过用例或放宽业务行为断言。

本步验证：

- `cargo test -p deepagent-app-core --features web --offline -j 1 --config profile.test.package.deepagent-app-core.debug=0 --test mcp_kernel_e2e --test mcp_stdio_dispatch --test mcp_environment -- --test-threads=1`：**41 项通过、1 项子进程辅助测试按设计忽略**。其中 39 项独立 kernel MCP 回归全部通过，覆盖初始化拒绝与发布门槛、目录变化/冻结、发现与冷恢复、owner/alias/审批、真实 stdio 调用和取消、unknown outcome 不重放与持久化、图片真实入库/顺序/冷恢复后的 typed 模型输入、私有 metadata 隔离。Windows 链接器有既有 `LNK4098` 默认库冲突警告，但命令退出码为 0。
- 最终串行复查 `cargo test -p deepagent-mcp --features http --offline -j 1 --target-dir target/mcp-sdk-step2 --quiet -- --test-threads=1`：186 项通过、2 项辅助测试按设计忽略；`cargo clippy -p deepagent-mcp --all-targets --features http --offline -j 1 --target-dir target/mcp-sdk-step2 -- -D warnings` 严格检查通过。
- 对本次 workspace 命令刚编译的剩余 `kernel_v2_e2e` 程序直接执行 `mcp --test-threads=1`，另有 5 项通过、1 项 audit 按默认忽略，覆盖 instructions、名称冲突、静态 hook 拒绝与 schema 准入；随后显式执行 `pending_host_mcp_initialization_does_not_block_conversations --exact --ignored --test-threads=1` 也通过。本步 AppCore MCP 相关用例共 **47 项实际通过**；唯一未直接运行的是已由父用例启动的环境隔离子进程辅助入口。
- `pnpm test:mcp-response-budget`：1 项通过；`node node_modules/typescript/bin/tsc --noEmit` 与 `node node_modules/vite/bin/vite.js build` 通过，Vite 的浏览器外置模块与大 chunk 警告保留，未调整打包策略。
- `pnpm build` 已执行，在 `check-bundled-plugin-logos.test.cjs:16` 处因插件清单实际 9、断言预期 10 失败，后续链式检查未执行；该无关清单没有在本轮修改，不能将独立 TypeScript/Vite 成功描述为完整 build 通过。机器默认 pnpm/Node shim 指向未安装的 v24.18.1，验证改用已存在的 bundled pnpm 与 Node v24.22.3，只前置当前进程 PATH，未修改全局环境。
- `cargo test --workspace --offline -j 1 --config profile.test.package.deepagent-app-core.debug=0 --quiet -- --test-threads=1` 已执行；降低调试符号并拆分 MCP 用例后，剩余 kernel 集成程序也完成编译/链接，但 AppCore 的 lib test 编译被既有 `subagent_runner/subagent_resume_tests.rs:449` 阻塞：构造 `TrackedSubagent` 缺少 `view` 字段（E0063）。命令退出码 101，未运行到全仓测试；该无关子代理测试未修改，不能宣称 workspace 全量通过。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 通过，实际检查 SDK MCP、AppCore 和 Tauri shell；桌面依赖启用 `web` 并选中 HTTP 支持，独立桌面 lockfile 也解析为 rmcp 3.12.0 与 sse-stream 0.2.6。此结果不是完整 Tauri 打包或运行交互验收。
- `cargo fmt --all -- --check` 通过；`cargo tree -p deepagent-mcp --features http --offline -i rmcp` 确认单一 `rmcp 3.12.0`。任务 diff 与文档本地链接检查通过。
- AppCore 定向严格 Clippy（`--test mcp_kernel_e2e --test kernel_v2_e2e -- -D warnings`）在现有 `src/subagent_view.rs:302` 的 `clippy::single_char_add_str` 告警处失败，未修改该无关代码；后续仅为诊断新测试入口显式豁免这一 lint 的检查不能等同于严格 Clippy 全通过。
- `cargo clippy -p deepagent-app-core --features web --test mcp_kernel_e2e --offline -j 1 -- -D warnings -A clippy::single_char_add_str` 通过，记录为“显式豁免单项既有 lint 的定向诊断”，不将该豁免写入源码、CI 或仓库配置。

未进行真实外部 Cua/REA 服务连接、桌面交互验收、Rust 1.88 或 Linux/macOS 构建；本轮不新增 computer-use 功能或权限档位。自动化夹具与生产宿主链路的成功不代表这些外部环境已经验收。

## 迁移中必须保留的边界

1. **单一生命周期**：SDK 负责一次真实握手与请求关联；不得在外层和 SDK 内各跑一次 initialize。既有 client API 如保留，只能作为适配接口。
2. **元数据无损**：现有 `ToolCallResult.extra` 和 text block extra 保留未知字段；宿主 `_meta` 不向模型泄漏，业务 `structuredContent._meta` 不误删。SDK 标准 CallToolResult 没有同等的未知字段 flatten；不能未经验证直接序列化其结果替换当前无损 DTO。第 2/4 步需选择 SDK 可扩展传输/结果适配点，避免标准解码前丢失原始扩展。
3. **取消与派发**：区分未派发和已派发结果未知；丢弃调用 future 不等于服务端动作取消；已写入部分 frame 的连接不能继续拼接新请求。
4. **未知结果不重放**：断连、超限或取消后的业务调用保持 unknown outcome，不让 SDK 的自动恢复策略重试原调用。恢复只为后续新调用服务。
5. **资源归属**：取消一个 run 不杀共享服务；最后 owner 释放后清理自有子进程与后代；未发布的启动任务取消后也不得泄漏。
6. **预算先于解析**：stdout frame、HTTP JSON/SSE/error/notification 都在无限分配前限流；不只检查 Content-Length。
7. **权限与来源**：复用现有 MCP adapter/权限/插件 owner，不让换 SDK 改变已授权范围；SDK 不替代本系统审批。
8. **避免长留双实现**：第 1 步不切生产；第 2/3 步按 transport 切换后移除旧生产路径，不新增用户可选的新旧后端配置或静默降级。

## 依据

- [官方 SDK](https://github.com/modelcontextprotocol/rust-sdk)、[固定版本](https://crates.io/crates/rmcp/3.12.0)。实施时以下载到本机的 3.12.0 crate 源码/API 为准，不将移动中的 main 当成固定版本证据。
- [现有 MCP crate](../crates/deepagent-mcp/Cargo.toml)、[客户端](../crates/deepagent-mcp/src/client.rs)、[取消传输契约](../crates/deepagent-mcp/src/transports/transport.rs)。
- [现有无损结果与模型投影](../crates/deepagent-mcp/src/adapters/adapter.rs)、[Windows 进程归属](../crates/deepagent-mcp/src/transports/stdio_windows_job.rs)。
- [本地 Codex 的 SDK 封装参考](../借鉴/codex/codex-rs/rmcp-client/Cargo.toml)。仅研究边界，不复制其业务代码。
