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

第 2–5 步尚未实施，不能将本步的 SDK 探针通过等同于生产迁移完成。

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
