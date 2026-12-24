# DeepAgent Studio 项目开发规则

## 1. 协作范围

- 每次回复先称呼用户为“程序员Eighteen”。用户本轮明确要求优先于本文件的默认约定。
- 只改任务涉及的内容。先检查工作区，保留用户和其他任务的改动。只要求分析或测试时，不改正式代码、不提交。
- 路径相对仓库根目录。修改子目录前先读沿途的 `AGENTS.md`，更具体的规则在对应目录内优先。

## 2. 项目入口

- 根 Rust 工作区成员见 [Cargo.toml](Cargo.toml)。核心代码在 `crates/`，CLI 和 app-server 在 `apps/cli/`，TypeScript SDK 在 `packages/sdk/`。
- Tauri 桌面端位于 `apps/desktop/`，前端为 `src/`，Rust 后端为 `src-tauri/`。GPUI 原生端遵循 [独立规则](apps/desktop-gpui/AGENTS.md)。两个桌面端的 Rust 工作区都需要单独验证。

## 3. 动手前检查

- 先读目标文件、同类实现、调用方和相关测试。已有实现满足需求时直接复用。涉及公共 API、协议、存储、供应商或权限时，先查清影响范围和兼容性。
- 实际行为看代码、锁定依赖、测试及可复现结果。外部接口和版本差异查对应版本的官方文档或上游源码。证据不足时说明不确定性，自定方案标明“本地设计”、理由和验证方法。
- 本地 `借鉴/` 仅供对照，按需查阅，不直接复制业务代码或将其作为构建依赖。修改受控模型 SDK 遵循 [来源与审计要求](vendor/model-sdks/README.md)。

## 4. 修复与重构

- 先用失败输入、日志或最小用例复现，沿调用链定位根因。补回归测试，修复后重跑原场景。同一路线连续失败三次，停止微调，重新检查假设和设计边界。
- 小步修改，保持可回滚。相同规则和状态只维护一处。仅在确有复用或隔离需求时增加抽象。引入依赖前核对现有能力、维护状态、许可证和版本兼容性。

## 5. 架构边界

### 5.1 Harness 平台化边界

- CLI、SDK、桌面端和 app-server 共用 AppCore 与运行时能力。复用 `AgentKernel`、`RuntimeEngine` 和 `InputLeaseRegistry`，统一处理输入、审批和取消。
- Harness 机器协议与 Tauri 视图 DTO 分开。请求和事件以 [协议定义](crates/deepagent-harness-protocol/src/) 为准，复用协议测试夹具。app-server 当前使用 stdio，新增传输需验证协议兼容性。

### 5.2 事件与持久化

- 从 `RuntimeEvent`、`RunStore` 和 `run_events` 投影事件，不另建运行或事件存储。保留会话、轮次和顺序信息，支持回放与断线续读。
- 按 `RunPhase` 和 `TerminalKind` 统一映射完成、失败、取消与中断。终态只落一次。改动序号、终态或回放语义时，补持久化、重连和重复事件测试。

### 5.3 模型与协议适配

- 保留 DeepSeek 原生能力。区分供应商、模型和协议，按当前配置及对应供应商的官方契约适配，不跨供应商套用字段或默认值。
- 在 `deepagent-models` 中由 `WireMode` 和 [codec_for](crates/deepagent-models/src/protocol.rs) 分派 Responses、Messages、Chat Completions。供应商差异留在适配层。
- 保留推理、增量工具调用、用量、缓存统计和错误上下文。复用 SDK 的 HTTP 与流式解码能力，改动共享逻辑时覆盖受影响的模型、协议及切换场景。

### 5.4 工具、MCP 与审批

- 复用 `Tool`、`ToolRegistry`、参数校验及 MCP 注册、适配、延迟加载机制。各入口共用工具发现和审批路由。
- 审批记录保留作用域、风险和审计上下文。命令执行、文件写入、网络访问和跨工作区操作都要经过权限检查，新入口不得默认放行。

### 5.5 沙箱与权限

- 共用后端权限模型，界面只映射配置。通过 `SandboxBackend` 选择执行方式。沙箱不可用时不得静默转为直接执行，例外路径须有明确授权、审计和测试。
- 映射目录遵循最小权限，检查宿主路径、工作区、临时目录与日志目录的读写边界。Windows Sandbox 配置以微软官方文档和目标系统支持情况为准。

### 5.6 UI 设计与规范同步

- [DeepAgent Studio 的 Figma 原稿](https://www.figma.com/design/vOwf1d8YvY7DfJCIS7MxCo/DeepAgent-studio) 是所有 UI 的唯一设计源。项目已有实现和组件库默认值仅供实现时参考。
- 日常开发、修复和验收使用当前 Git 版本的 [DESIGN.md](docs/design/DESIGN.md) 查规则和数值，用浏览器离线打开 [DESIGN.html](docs/design/DESIGN.html) 查看示例和交互。已覆盖的内容无需 Figma 账号、客户端或访问权限。按涉及的页面和状态检查浅色、深色、对比度与交互。
- 新增或变更设计时，由有权限的成员先更新 Figma，再将两份文档的规则、数值、示例与节点链接同步到同一提交。仅修正实现偏差且规范未变时，无需改动文档。
- 遇到缺项、歧义或冲突，记录页面、主题和状态，由有权限的成员对照 Figma 核实并同步两份文档。其余已明确的部分继续开发，未核实的部分不作为定稿验收。

### 5.7 Tauri 桌面与前端

- 保持 `start_chat_v2`、事件订阅、审批和完成通知兼容。React 页面优先复用 `apps/desktop/src/components/` 下的 shadcn 和 Arc 组件，按第 5.6 节适配主题与交互。文件选择等场景可用原生控件。

## 6. 跨层契约与错误处理

- 修改命令、事件、协议或持久化字段时，搜索所有生产方和消费方，同步类型、调用方和测试。机器协议需明确版本和序列化行为。破坏性变更说明影响及迁移方式。
- 使用项目日志设施，保留错误原因和必要上下文。关键状态变化、外部调用失败、权限判定、降级和恢复应可追踪。

## 7. 按改动范围验证

命令以对应工作区的清单、脚本和 [CI](.github/workflows/ci.yml) 为准。依赖已缓存时可给 Cargo 加 `--offline`。根工作区的 CI 静态检查为 `cargo clippy --all-targets --all-features -- -D warnings`。

| 改动 | 工作目录 | 验证 |
| --- | --- | --- |
| 仅文档 | 仓库根目录 | 检查差异、链接和示例，运行 `git diff --check` |
| Rust 核心或 CLI | 仓库根目录 | `cargo fmt --all -- --check`、`cargo test -p <包名>`。跨 crate 或共享行为再跑 `cargo test --workspace` |
| Tauri 命令或事件 | `apps/desktop/src-tauri/` | `cargo check` 和相关 Rust 测试，同时验证前端构建 |
| React 页面或前端类型 | `apps/desktop/` | 运行相关测试。桥接或类型变更执行 `pnpm build`。UI 改动需实际操作或截图验证 |
| TypeScript SDK | `packages/sdk/` | `pnpm test`。涉及真实 CLI 时按需运行 `pnpm test:stdio` 或 `pnpm test:jsonl` |
| GPUI | 仓库根目录 | 按 [README](apps/desktop-gpui/README.md) 中带 `--manifest-path` 的命令独立构建、测试并按子目录规则更新迁移记录 |

## 8. 验证结果

- 桌面交互优先用脚本自动化，复用 `apps/desktop/scripts/` 的 Playwright 用例。涉及 Tauri 时用隔离数据目录和临时项目运行真实桌面端，脚本无法覆盖的原生交互再用 Computer Use 或手动验证。
- 用同一时间线或请求 ID 关联操作前后截图、界面断言、IPC 结果和后端 trace，按需核对文件或进程等实际效果。失败时保留脱敏证据，缺少后端记录要注明，不用前端请求代替执行证据。
- 优先验证用户实际操作路径。说明模拟了哪些环节，区分编译、自动化测试和实际运行结果。检查受阻时继续可独立完成的验证，说明失败原因和未覆盖范围。

## 9. Git 与交付

- 可提交任务完成后，默认创建一个只含本轮改动的本地提交。提交前检查 `git status`、工作区和暂存区差异。提交信息使用 `【类型】中文描述`，如 `【fix】修复环境配置保存冲突`。
- 未经明确要求不推送、不创建 PR。交付时简述改动、验证结果、相关兼容性或迁移风险，并附提交 ID（如有）。

## 10. 安全与配置

- 凭据、用户数据、运行日志和模型请求响应均按敏感数据处理。日志、测试样本和报告须脱敏。不要提交密钥、私有提示词、机器配置、运行日志、缓存或构建产物。
- 修改模型接入、工具执行、权限、持久化、恢复或远程访问时，验证数据边界、脱敏和审计仍然有效。
- 删除数据、强推、绕过 Git 钩子、修改 Git 配置或其他破坏性操作，须有用户知情且明确的授权。
