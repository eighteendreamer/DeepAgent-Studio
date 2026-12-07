# P4 门禁修复与 Workspace 再验收

日期：2026-12-07。接续 `2026-12-07-sdk-protocol-p4-subagent-runtime.md`。

## 门禁根因与修复

- 将 `VerificationPlan.select_steps` 的函数指针签名提取为
  `VerificationStepSelector`，调用方与执行语义不变。
- 格式化原报错的 persistence、eventsource-stream、async-openai 五个文件。
  只改变排版，不改 SQL、SSE、UTF-8 或 SDK 类型语义。
- Anthropic snapshot 的源码内测试依赖 `tests/support/child_env.rs`，打包时漏带。
  从固定提交 `16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7` 通过 `git show` 恢复原文件，
  不编写空模块、不删除测试引用。它使用子进程独立环境测试 SDK 默认值，
  不在并行测试进程中修改环境。来源审计确认新增文件与锁定上游相同。
- 修正后续暴露的 AppCore 七项库 lint：多余借用、单字符追加、相同分支、固定长度
  分块，以及 MCP startup transport 的重复复杂类型。权限、进程身份选择和生命周期不变。
- AppCore 测试模块有 24 组连续 `#[path]`，分布于 12 个文件；其中三组的第二条指向
  其他功能的同名测试。核对模块内容后保留原先第一条有效路径，删除冗余声明。
  画布文件仅删除三个重复测试属性，未改业务或已有未提交改动。
- CLI 管理进度测试移至文件末尾，修正两处 `is_none`、测试中的多余 clone/deref 和
  persistence 测试的固定长度分块。没有加全局 lint allow。
- 删除两个历史独立测试包装入口 `cost_service_contract.rs`、
  `recording_service_contract.rs`。它们重新载入生产源码及其原单元测试，造成重复编译
  与未使用代码告警；费用和录音原断言仍在生产模块 `#[cfg(test)]` 内，按原分组执行。
- runtime 的 protocol fixture 已由共用 HTTP fixture 引入，改用该模块而非重复加载源码。
- 复现 `tool_protocol_identity` 与 `tokenizer_pressure_audit` 的旧传输未接入 SDK 错误后，
  将其测试 producer 移至共用 SDK HTTP executor。保留真实调用次数、原生历史配对、
  SQLite 重启恢复、工具不重复执行及上下文预算断言，旧 stream 不再可用。
- CLI 的 ScriptedTransport、WireTransport 与 Kernel 的 ReplayTransport、HangingTransport
  改为共用 SDK HTTP executor。请求捕获发生在 SDK 构造请求后，回放事件通过 SDK
  流解码；取消测试等待 SDK 请求实际进入后，再验证原有两秒取消终态要求。
  没有恢复生产旧传输，也没有迁移其余所有自定义测试 Transport。

## 已运行检查

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets --keep-going --offline --target
  x86_64-pc-windows-msvc -j 1 -- -D warnings`：修复后通过。为 Windows 当前默认功能集合，
  并非 CI Linux 的 all-features 结果。依赖 eventsource-stream 与 Cargo manifest
  仍输出既有 warnings；没有将这些 warnings 称为已清零。
- 锁定 SDK 来源审计：OpenAI 269 文件、Anthropic 88 文件、eventsource-stream 8 文件，
  通过；重新生成本地差异清单。
- 临时独立测试程序直接引用恢复的 helper 与 SDK env 模块：3 项通过，覆盖子进程环境
  与调用方隔离、缺省读取、ECMAScript 空白处理；未读取真实凭据。
- `pnpm build`：通过，包含脚本测试、TypeScript 与 Vite；renderer assets 40/40 复制。
  保留既有打包体积和浏览器 externalization 警告。
- 前端测试：1023 通过、3 跳过、0 失败。
- 本轮重新编译的 `model_sdk_p1` 与 `live_protocol_acceptance`，使用现有 SecretStore
  与数据库副本执行真实 API：Chat、Responses、Messages 各 11 个场景，全通过。
  Chat/Responses 使用 `gpt-6.1-sol`，Messages 使用 `claude-sonnet-4-6`；
  覆盖文本、历史、工具延续、五档思考、图片、取消与缓存观察。缓存观察不要求服务商命中。
  未修改真实模型选择、供应商、凭据或用户会话。
- `tool_protocol_identity` 1 项与 `tokenizer_pressure_audit` 2 项，本轮 Workspace 中通过。
- 原 cost_service 24 项、recording_service 6 项，保留在 AppCore 库测试中，全通过。

## Workspace 验收方法

```text
cargo test --workspace --features deepagent-app-core/runtimes,deepagent-app-core/web,deepagent-app-core/keychain --offline --target x86_64-pc-windows-msvc --config profile.test.package.deepagent-app-core.debug=0 --config profile.test.package.deepagent-cli.debug=0 --no-run --message-format=json -j 1
```

只调整本次测试进程的 debug 信息生成，不写仓库 profile、不修改系统内存设置。
重型 Rust 编译串行；从 Cargo JSON 获取本次真正生成的 executable 和 manifest。
每个目标在其 crate 目录执行。上轮失败或截止目标拆分逐例限时 30 秒，其他目标
以两个测试线程执行、目标限时 120 秒；两个测试子进程并行。超时单独记录，
不把未结束或原忽略用例算为通过。必要复测须保留原失败并单列结果。
这是 Workspace 单元／集成测试可执行目标的验收，未运行 doctest、全部可选功能
或其他操作系统的 CI；不能等同于不带限制的 `cargo test --workspace` 全部通过。

所有临时文件和日志在 `D:/DeepAgent-TestTemp/sdk-p4-gates/`。
Workspace 逐项证据在其 `workspace/` 子目录，不提交请求、日志、用户数据库或密钥。

## Workspace 首次完整结果

本次 276 个目标全部编译成功。首次执行 4147 次测试进程：262 个目标通过，
14 个目标包含失败或截止；可取得完整结果的用例计 6172 通过、607 失败、196 忽略，
另有 4 个用例被外层截止。逐例进程数与用例数不同，不能混用。

| 首次失败目标 | 失败／截止进程数 | 范围 |
| --- | ---: | --- |
| `deepagent` | 46 | CLI 自定义流、队列、并发、配置夹具 |
| `kernel_v2_e2e` | 305 | Kernel 回放、工具、历史与取消夹具，含 1 个截止 |
| `deepagent_app_core` | 122 | 库内模型辅助请求、Hook 等夹具，含 2 个截止 |
| `usd_accounting_e2e` | 63 | 用量／预算场景使用独立旧回放 Transport |
| `mcp_kernel_e2e` | 38 | MCP 与模型联合场景的旧模型 Transport |
| `harness_registry_run` | 8 | registry 到运行的模型夹具 |
| `runtime_speculation_audit` | 8 | 推测执行模型夹具 |
| `workflow_audit` | 7 | 工作流模型探针与 1 个外层截止 |
| `h55_thinking_adapter` | 4 | adapter 自定义 Transport 与启动等待 |
| `deepagent_builtins` | 3 | Windows 符号链接创建返回 1314，当前进程无所需特权 |
| `sse_framing` | 1 | 一个进程含 3 个失败用例，LocalTransport 没有 SDK runtime |
| `audit_provider_retry` | 1 | 一个进程含 2 个失败用例，自定义旧 HTTP client 没有 SDK runtime |
| `harness_model_resolver` | 1 | 跨协议的旧自定义 Transport |
| `deepseek_tokenizer_audit` | 1 | 格式计价测试仍使用旧自定义 Transport |

实际日志确认多处失败首先是 `SDK HTTP runtime is unavailable`，并非服务商请求失败；
对应的请求计数为零或“等待请求开始”超时是下游症状。尚未逐项证明其余所有断言失败
都属于同一原因，不能把未分析项统一归为夹具问题。

模型库单元测试 279 项与 runtime 库 525 项通过（runtime 另有 3 项原忽略）。
SDK 集成测试目标另外计入 Workspace，没有把单元测试数量称为模型层全部数量。

## 截止用例独立复测

- 工作流 120 种并发排列：首次 30 秒截止，独立预算 180 秒，36.57 秒通过。
- MCP `h137_real_production_refresh_deadline_withdraws_tools_and_discards_late_response`：
  真实测试本身验证 30 秒超时，独立复测 30.98 秒通过。
- MCP `h47_unrelated_view_keeps_the_real_startup_timeout_and_caches_its_failure`：
  真实测试本身验证 30 秒超时，独立复测 30.32 秒通过。
- Kernel 两秒取消：等待旧 Transport 的启动通知是首次截止原因；本轮已迁移到
  SDK 请求通知，最终结果以新编译的复测程序为准。

独立复测不覆盖或删除首次失败记录，也没有更改产品超时和原断言。

## 桌面与环境边界

本轮没有完成新后端的真实桌面交互／冷启动验收。两个桌面自动化入口均把
DeepAgent 标题窗口识别为 Codex；只读截图实际显示另一个应用，未点击错误窗口。
当前运行的桌面进程仍是旧构建，不能作为本轮后端验证证据。

构建、日志、测试数据库均放在 D 盘。为避免链接产物占满 D 盘，只清理本轮已经
执行完成目标的可再生成 PDB，逐一核实位于仓库 target 内且没有进程使用对应 exe；
保留测试可执行文件、源码、用户数据与真实桌面程序。未改变系统权限或符号链接策略。

## 最新源码复测与最终门禁

等待整仓编译结束后，沿用相同 features、target 与 package debug 配置，串行重新编译
CLI、Kernel 两个目标，再逐例完整执行 585 项，未使用首次旧程序代替复测。

| 目标 | 通过 | 失败 | 原忽略 | 外层截止 | 首次失败／截止转为通过 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `deepagent` | 199 | 24 | 7 | 0 | 22 |
| `kernel_v2_e2e` | 55 | 293 | 7 | 0 | 12 |

逐项比较首次和最新结果，本轮共消除 34 项失败／截止，没有原通过项转为失败。
Kernel 的两秒取消测试通过，包含初始化的整个测试进程为 1.78 秒；
真正取消窗口仍由原断言检查，未放宽。

合并同一用例的最新复测及三个独立超时复测，当前证据计 6209 通过、574 失败、196
原忽略、无剩余外层截止。此为各阶段的逐项最新结果汇总，不是又一次完整 Workspace
运行。14 个目标仍含失败，因此完整验收未通过；尚未迁移的自定义 Transport、
Windows 符号链接权限和未逐项查明的断言不得标为已修复。

最新代码的 `cargo fmt --all -- --check` 通过；再次执行 Windows 默认功能集合的
`cargo clippy --workspace --all-targets --keep-going --offline --target
x86_64-pc-windows-msvc -j 1 -- -D warnings` 通过（36.02 秒）。
依赖与 manifest 的已述 warning 仍存在；没有通过添加全局 allow 让门禁变绿。

后续验收应逐类迁移并验证 AppCore 辅助请求、CLI 阻塞／并发／背压、Kernel 其余
路由、用量与 MCP 模型夹具，然后重新运行全量。对于网络 loopback 测试，应提供显式
SDK runtime 或直接配置本地 provider URL，不能恢复被替代的生产传输作为测试后门。
