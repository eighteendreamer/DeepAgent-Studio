# Harness 供应商解耦 P7 验收

2026-12-19，接续 [P0 至 P6 审计记录](2026-12-18-provider-decoupling-p0.md)。本次只检查 Harness。未变更生产模型接入、权限、审批、沙箱或无限画布。

## 验收结论

本次选定的 4 条连接覆盖 2 个 HTTPS 主机和 5 个模型 ID。三种协议各完成一次文本请求和一组两次请求的工具往返。9 次请求均收到 HTTP 200、预期终态和 Usage，SDK 请求收据中的单次输出上限均为 512 Token。每种协议的 3 次授权额度已用完。

这组结果验证了选定部署的流式文本、工具参数、调用 ID、工具结果续接和用量读取。模型 ID 来自连接配置，不能据此确定上游身份或推断所有官方模型、网关都兼容。

| 协议 | 模型 ID | 场景 | 输入 | 输出 | 推理投影 | 终态 |
| --- | --- | --- | ---: | ---: | ---: | --- |
| Responses | deepseek-flash | 文本 | 39 | 20 | 14 | Stop |
| Responses | gpt-6.1-sol | 工具请求 | 4,208 | 19 | 0 | Stop，含工具项 |
| Responses | gpt-6.1-sol | 工具续接 | 4,243 | 8 | 0 | Stop |
| Chat Completions | gemini-3.7-flash | 文本 | 11 | 71 | 65 | Stop |
| Chat Completions | gpt-6.1-sol | 工具请求 | 61 | 19 | 0 | ToolCalls |
| Chat Completions | gpt-6.1-sol | 工具续接 | 96 | 8 | 0 | Stop |
| Messages | deepseek-v4-flash | 文本 | 92 | 18 | 0 | Stop |
| Messages | claude-sonnet-4-6 | 工具请求 | 584 | 97 | 0 | ToolCalls |
| Messages | claude-sonnet-4-6 | 工具续接 | 717 | 11 | 0 | Stop |

表中用量为生产客户端的统一投影。推理量不重复累加到输出。所有缓存读取投影均为 0，缺失字段也可能投影为 0，因此无法判断缓存是否生效。容量来源方面，deepseek-flash 使用连接元数据，其余使用内置目录快照。该来源只描述容量，不能证明模型身份、实际计费或推理能力。

### 同名模型的输入差异

同一主机上的两条连接使用相同的 gpt-6.1-sol 模型名和合成工具场景。首次输入差为 4,208 − 61 = 4,147，续接差为 4,243 − 96 = 4,147，两边续接都增加了 35 个输入 Token。两次输出量也分别相同。

- [Responses 投影](../../crates/deepagent-models/src/stream.rs)直接取 SDK 的 `input_tokens`，[Chat 投影](../../crates/deepagent-models/src/chat_completions/accumulator.rs)直接取 `prompt_tokens`。这两处均未加入本地分词估算。
- [Messages 投影](../../crates/deepagent-models/src/messages/usage.rs)合并输入、缓存写入和缓存读取，保留增量事件中省略的已有字段。
- 两条连接和协议同时变化，不能据此定位差异来源。保留服务端计数，不从账单或上下文估算中硬扣 4,147。若要继续定位，需要同一部署的请求级计量明细或受控对照。本次没有追加请求。

## 源码核对与修正

1. [模型运行配置](../../crates/deepagent-app-core/src/model_runtime.rs)按当前连接解析模型、协议和推理选择，使用中立的 `ModelConfig::new`。[协议工厂](../../crates/deepagent-models/src/protocol.rs)按 `WireMode` 分派，[SDK HTTP](../../crates/deepagent-models/src/sdk/http.rs)关闭自动重试和重定向。所查主调用链未发现 Agent 循环按 DeepSeek 模型名选择工具或推理规则。
2. [旧远程测试矩阵](../../crates/deepagent-models/tests/live_protocol_acceptance.rs)曾对所有场景使用专用预设并注入五档推理及默认 high。离线未知模型用例先在 Responses 复现，修正后覆盖三协议。仅明确测试思考映射和签名回放的场景保留合成声明。上表使用独立的生产客户端入口，未调用旧矩阵。
3. [容量常量](../../crates/deepagent-models/src/capability.rs)保留 1,000,000 上下文兜底和 32,000 单次请求默认输出预算。[注册表解析](../../crates/deepagent-app-core/src/harness_model_resolver.rs)在容量缺失时的输出上限为 Messages 128,000、其余 131,072。未启用完整上下文时，工作窗口最多 272,000。实际请求会按模型容量收紧。这些兼容值可能高于未知部署的实际容量，本次未调整生产默认值。

## 复现范围

[生产客户端验收入口](../../crates/deepagent-app-core/examples/model_sdk_p1.rs)使用只读数据库快照和现有凭据服务。选择只写入临时副本。可选的 `--provider=` 与 `--model=` 必须成对传入。以下命令只校验配置或使用本地 HTTP 测试服务，不连接模型服务。

```powershell
cargo run --offline -p deepagent-app-core --features keychain,web --example model_sdk_p1 -- --harness-case=text
cargo test --offline -p deepagent-app-core --features keychain,web --example model_sdk_p1
cargo test --offline -p deepagent-models --features http --test live_protocol_acceptance
```

仅显式添加 `--execute` 才发送付费请求。文本模式最多 1 次，工具模式 `--harness-case=tool` 最多 2 次。工具响应在内存中序列化和还原，核对工具名、参数和调用 ID 后回传固定合成结果。未执行模型指定的宿主工具，未发送仓库内容、用户历史或画布数据。

[跨连接回放测试](../../crates/deepagent-app-core/tests/harness_registry_run.rs)使用本地 HTTP 服务、SDK 和 SQLite，覆盖连接切换、私有推理隔离和工具历史恢复。本次远程请求未运行完整 AgentKernel，未验证线上跨协议历史切换、真实工具审批、图片、文件、取消或正向缓存命中。新增的脱敏供应商计数输出仅经离线验证，无法追溯补齐本批请求未保留的原始字段。
