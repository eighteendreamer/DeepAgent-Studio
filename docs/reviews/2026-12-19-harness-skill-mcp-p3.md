# Harness 工具规划 P3 · Skill 与 MCP 协作

2026-12-19。本地设计，适用于工具发现与请求组装。本文的 P3 与模型供应商解耦计划独立编号。已有连接、审批、沙箱、工具调用和持久化入口沿用原实现。

## Skill 如何声明需要的工具

在 SKILL.md 的标头中，用单行 JSON 数组声明依赖。示例中的 docs 是当前连接的 MCP 服务器 ID，lookup 是服务器给出的原始工具名。

```markdown
---
name: Research
description: 在文档库中检索资料
version: 1
requires-mcp: [{"server":"docs","tool":"lookup"}]
---
先核对可用的工具名，再查找相关文档。
```

[解析器](../../crates/deepagent-skills/src/skill.rs)使用项目已有的标头格式。声明最长 8 KiB，最多 16 项，服务器 ID 和工具名各限 256 字节。按声明顺序去重。格式错误时仍能读取正文，返回 dependency_error，不加载任何依赖。

模型调用 [skill](../../crates/deepagent-builtins/src/skill_tool.rs) 时，返回值包含 origin、version 和可选 dependencies。每项有 server、tool、available、name。name 是模型实际应调用的名称，保留长名称的稳定别名。未接入、无权限或超过目录预算时，available 为 false，name 为 null。依赖不会安装或启动服务器，也不会执行工具。静态目录展示和预览不激活依赖。

[清单组装](../../crates/deepagent-app-core/src/tool_manifest.rs)按当前运行的注册表和权限重新绑定查询。延迟模式下，依赖和 tool_search 共用 20 项活动集合。关闭延迟模式时，直接核对已授权的常驻定义。子代理按自己的工具白名单和权限重新绑定。实际执行仍由原工具管线校验。

## MCP 说明、预算与并行

现有服务器的 instructions 默认完整保留。服务器可使用以下独立分隔行，将后面的可选操作指南放到实际使用工具的请求中。

```text
不得修改源文档。
<!-- deepagent:guide -->
先按关键字搜索，再按文档 ID 读取详情。
```

分隔行前的约束留在每轮系统上下文中。没有可用工具、指南为空或后段超过 8 KiB 时，保留原文。每个来源的指南只附到当前可见的第一个工具描述上。未启用延迟发现时，常驻工具也会带上对应指南。供应商对描述长度的限制仍然生效，必要约束必须放在分隔行前。

[能力快照](../../crates/deepagent-app-core/src/run_capabilities.rs)为声明指南的工具增加可选 guideHash。只持久化摘要，按冻结的内容重建并逐项比对模型定义。修改过的描述、参数和重复名称仍会被拒绝。旧记录无需迁移。

[目录预算](../../crates/deepagent-app-core/src/mcp_runtime.rs)以名称、描述和参数组成的 JSON 的 UTF-8 字节数计量，按服务器 ID 和原始工具名稳定排序。

| 范围 | 默认上限 |
| --- | ---: |
| 单个 MCP 工具定义 | 64 KiB |
| 单服务器工具定义合计 | 2 MiB |
| 一次运行中所有 MCP 工具定义合计 | 16 MiB |

超额的定义不进入模型工具注册表，不占用后续工具额度，生命周期记录标记 mcp_definition_budget。此处是注册预算。协议层仍独立检查实际请求，原有 MCP 响应大小限制继续生效。专供钩子调用的连接和权限机制不变。

并行默认关闭。可信 Rust 宿主可在构建 [McpService](../../crates/deepagent-app-core/src/mcp_service.rs) 时调用 with_parallel_reads，传入用户服务器 ID、该部署的完整 McpServerConfig 和允许并行的原始工具名集合。配置变化后不再匹配。插件服务器不启用。还须满足 [适配器](../../crates/deepagent-mcp/src/adapters/adapter.rs)要求的 readOnlyHint 为 true、destructiveHint 缺省或为 false。风险等级仍为 Medium，保留 Network 权限、单次审批及调用顺序。未增加桌面设置或默认信任名单。

## 资源读取与兼容性

有文件型 Skill 时注册 [skill_resource](../../crates/deepagent-builtins/src/skill_resource.rs)。读取时传入 id 和资源清单中的相对 path，可附加 version 和 origin 进行匹配。例如 `{"id":"research","path":"references/guide.md","version":"1","origin":"workspace"}`。读取限定于注册目录的 references、examples、scripts、assets 下的文本，每次最多 64 KiB，无脚本执行能力。拒绝用户专属 Skill、失效插件、路径越界、敏感文件、无效 UTF-8 和二进制内容。资源枚举跳过链接和 Windows 重解析点，限制目录深度。版本和来源用于核对当前注册元数据，不能代替文件内容摘要。

Skill 旧序列化数据缺少 dependencies 时按空声明读取。直接构造 Rust 结构体的外部调用方需为 Skill 补 dependencies，为 McpToolDef 补 annotations，为 RemoteTool 补 read_only_hint。未声明时分别使用 Default::default()、None、false。

## 离线验证与 P4 基线

使用 [10 个模拟服务的同一输入](../../crates/deepagent-app-core/src/mcp_runtime.rs)，每个服务提供 1 个工具、1 条约束和带标记的 1 KiB 合成指南。旧实现首轮 MCP 说明区为 10,895 字节，新实现为 325 字节。10 条约束完整保留。选择目标后仅该来源的指南随工具进入请求。这个数字只反映合成说明区，不代表完整请求或实际 Token 降幅。未标记的服务器不会获得同样降幅。

[端到端测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e/mcp_tool_names.rs)通过本地 SDK 响应夹具激活 Skill，运行真实 Node stdio MCP 进程。两次审批分别通过后，服务器在第一个请求尚未答复时接收到第二个请求。测试核对实际重叠和指南去重，不用单次耗时推断吞吐提升。

```powershell
cargo test --offline -p deepagent-app-core --features web --lib -- mcp_runtime:: tool_manifest:: run_capabilities:: --nocapture
cargo test --offline -p deepagent-app-core --features web --test mcp_kernel_e2e --test harness_registry_run --test e2e_skill_activation
cargo test --offline -p deepagent-builtins --lib skill_tool::
cargo test --offline -p deepagent-skills -p deepagent-mcp -p deepagent-tools -p deepagent-context --lib
```

本轮定向验证合计通过 915 项，其中五个基础库 780 项、AppCore 相关单测 79 项、集成测试 56 项。三协议均检查了目标指南随工具定义出现、无关指南不出现。运行时快照拒绝额外篡改的描述。工作区通过 `cargo check --workspace --tests --offline`，未执行全工作区测试。

Windows 下另有 3 项已有文件工具测试因创建符号链接缺少系统特权（错误 1314）失败，复跑时明确跳过了这 3 项。全仓格式检查仍有 17 个其他文件存在差异。本轮没有修改它们。

未发送远程付费请求。多规模检索、长对话增长、缓存命中和并行耗时分布留给 P4 评测。
