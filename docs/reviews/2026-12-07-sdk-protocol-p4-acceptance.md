# Harness SDK P4 验收

结论：**未通过完整验收**。模型 SDK、真实 API 和桌面共享链路通过，
完整后端仍有 17 个失败目标、4 个达到截止时间的目标；整仓格式检查仍失败。

范围：P4 Messages 迁移及三协议共享链路回归。不修改画布业务、模型注册库启用状态、
真实凭据、权限或沙箱设置。基于 `5d12b084`，保留现有工作区未提交修改。

## 真实供应商

使用现有启用的 LaySoAi 兼容供应商，从数据库只读快照及现有 SecretStore 读取凭据。
Key 仅在验收父子进程内存/环境中传递，不放入命令行、代码、日志或明文文件。
测试不改变供应商协议；具体 wire mode 仅在验收客户端显式选择。

| 协议 | 模型 | 场景 | 结果 |
| --- | --- | --- | --- |
| Messages | claude-sonnet-4-6 | 11 | 全通过，约 55.6 秒 |
| Responses | gpt-6.1-sol | 11 | 全通过，约 31.3 秒 |
| Chat Completions | gpt-6.1-sol | 11 | 全通过，约 36.4 秒 |

每种协议覆盖文本、历史续接、无 I/O 工具调用及工具结果续接、关闭/低/中/高/最高思考档位、
合成红色 PNG、取消、两轮缓存用量观察。Messages 的多条回复实际带 thinking signature。
缓存观察通过只表示协议及计量链路成功，不承诺供应商命中缓存。

旧远程验收夹具拦截 `HttpTransport::stream`，SDK 迁移后无法观察真实请求；已改为使用
生产 SDK runtime。精确出站参数由真实本机 HTTP 夹具验证，远程矩阵验证供应商实际结果，
不再用失效拦截器的空记录断言参数错误。辅助 example 限定只启动工作区 target 内的
`live_protocol_acceptance` 测试程序，不把凭据传给任意外部程序。

脱敏证据位于 `D:\DeepAgent-TestTemp\sdk-p4-acceptance\live-*.json`。

## 构建与完整测试

首次同时运行两套 Rust 构建及前端打包，发生 Windows 1455（页面文件不足）及
Rust `memory allocation ... failed`。这是本轮验收调度失误，已改为串行构建；
没有调整 Windows 内存/安全设置，没有清理用户数据。原失败日志保留。

前端构建链中的自动测试：1023 通过、3 跳过、0 失败，TypeScript 检查通过。
初次 Vite 打包受上述资源问题影响未完成；随后串行 `pnpm exec vite build` 退出码 0，
耗时约 3 分 21 秒，40/40 renderer assets 复制成功。存在既有 chunk/browser externalization 警告。

最新 Tauri 原生 `cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1`
退出码 0，约 8 分 14 秒；存在 OpenSSL 调试符号警告。实测程序 SHA256：
`3F0C6337386DE8F3F707CBA0BF53936929AF749A25CDB1ACE5B00DF5859BF3B8`。

`cargo test --workspace --offline --target x86_64-pc-windows-msvc --no-run --message-format=json -j 1`
完整编译成功，串行续跑约 77 分 51 秒，得到 278 个测试可执行目标。按 Cargo 返回的真实路径、
所属 manifest 目录逐目标执行，使用 `--test-threads=2`，单目标 120 秒截止，超时只终止该测试树。
统计为默认功能集合，不是 all-features，也不是一次不中断的 Cargo 全量成功结果。

- 原始结果：255 个目标通过、19 个失败、4 个截止；正常结束的目标有 4,126 个用例通过、
  227 失败、123 忽略。
- 纳入 SSH 环境复测和 SSE 夹具修正后的结果：**257 通过、17 失败、4 截止**；
  正常结束目标的用例为 **4,128 通过、225 失败、123 忽略**。
  超时目标已经输出的部分结果不累加，不能用这些数字声称所有用例执行完成。
- 模型层：43 个目标，495 个用例通过、8 忽略、0 失败（包含模型库 279 项）。
  运行时 Messages / Chat / Responses SDK 专项另有 4 / 5 / 5 项通过。
- `cargo test --workspace --doc --offline --target x86_64-pc-windows-msvc --no-fail-fast -j 1`：
  exit0，2 个文档用例通过，与上述统计分开计算。
- `cargo clippy -p deepagent-models --all-targets --features http --offline --target
  x86_64-pc-windows-msvc -j 1 -- -D warnings`：通过；依赖 eventsource-stream 自身仍有 warnings。
- AppCore 验收 example 的严格 Clippy 首跑被依赖中的既有
  `deepagent-runtime/src/loop_engine.rs:55` `clippy::type_complexity` 阻塞；该字段本轮未改。
  未改写无关运行时或加 allow 来让门禁通过。
  追加 `--no-deps` 后仍被 AppCore 库自身 7 项 lint 阻塞（包含 computer_control 的
  if_same_then_else、chunks_exact_to_as_chunks），未完成 example 的严格 lint 验收。
  example 编译及实际矩阵执行通过，本轮三个 Rust 文件的单独 rustfmt 和 diff 检查通过。

### 尚未通过的目标

用例计数为通过 / 失败 / 忽略；截止目标未执行完，不能提供完整计数。

| Crate / 目标 | 结果 | 用例计数 |
| --- | --- | --- |
| `cli` / `deepagent` | 120 秒截止 | 未完成 |
| `deepagent-app-core` / `harness_registry_run` | 失败 | 4 / 8 / 0 |
| `deepagent-app-core` / `runtime_speculation_audit` | 失败 | 2 / 8 / 0 |
| `deepagent-app-core` / `deepagent_app_core` | 120 秒截止 | 未完成 |
| `deepagent-app-core` / `office_agent_acceptance` | 失败 | 0 / 2 / 0 |
| `deepagent-app-core` / `kernel_v2_e2e` | 120 秒截止 | 未完成 |
| `deepagent-app-core` / `plugin_real_fixtures` | 失败 | 2 / 2 / 0 |
| `deepagent-app-core` / `golden_trace` | 120 秒截止 | 未完成 |
| `deepagent-app-core` / `mcp_kernel_e2e` | 失败 | 1 / 38 / 0 |
| `deepagent-app-core` / `workflow_audit` | 失败 | 138 / 6 / 28 |
| `deepagent-app-core` / `runtime_probe_responsiveness` | 失败 | 1 / 1 / 0 |
| `deepagent-app-core` / `usd_accounting_e2e` | 失败 | 3 / 63 / 0 |
| `deepagent-app-core` / `host_session_audit` | 失败 | 0 / 5 / 0 |
| `deepagent-app-core` / `harness_model_resolver` | 失败 | 11 / 1 / 0 |
| `deepagent-builtins` / `deepagent_builtins` | 失败 | 382 / 4 / 3 |
| `deepagent-runtime` / `tokenizer_pressure_audit` | 失败 | 1 / 1 / 0 |
| `deepagent-runtime` / `h55_thinking_adapter` | 失败 | 0 / 4 / 0 |
| `deepagent-runtime` / `tool_protocol_identity` | 失败 | 0 / 1 / 0 |
| `deepagent-runtime` / `deepagent_runtime` | 失败 | 447 / 78 / 3 |
| `deepagent-context` / `deepseek_tokenizer_audit` | 失败 | 8 / 1 / 0 |
| `deepagent-context` / `deepagent_context` | 失败 | 70 / 2 / 0 |

### 已复现失败的定位

- CLI 目标在 120 秒截止前已输出多项失败；截止只说明本轮没有完成该目标，不能把未输出结果
  的用例算为通过。单独重跑
  `h221_admitted_snapshot_is_consumed_by_real_provider_after_settings_change`，约 5 秒失败，
  实际 failed 终态与预期 succeeded 不符。该夹具的 `WireTransport` 只实现旧 stream/get_json，
  未实现 `sdk_runtime`；当前 trait 默认明确拒绝 SDK 运行时，不能再由旧 SSE 注入驱动模型。
  这是已确认的夹具迁移缺口，不代表其余 CLI 失败均已定位。
- 注册路由、推测执行、MCP 内核及计费目标均出现明确的 SDK runtime 未注入错误。
  注册路由另有用例要求发送 `reasoning.effort="ultra"`，当前 SDK 枚举不支持，因而发送前拒绝。
  应迁移测试 producer 并保留原领域断言，不能恢复旧发送器或放宽 SDK 合约。
- Office 两项验收报 `office_read` 可见性不符或 unknown tool；插件夹具的固定数量断言
  分别是内置插件 12 vs 9、可渲染宿主应用 8 vs 7。这些独立于 SDK runtime 错误记录，
  本轮没有改变插件启用状态或直接改预期数字。
- SSH 库初跑 59 通过、1 失败：默认 bash 命中 WindowsApps 的 WSL 启动器。
  使用测试已有的 `DEEPAGENT_TEST_BASH=E:/Git/bin/bash.exe`，单独重跑
  `generated_lookup_runs_in_a_real_shell_without_executing_command_names` 通过。
  随后同一 Git Bash 配置重跑 SSH 库全部 60 项通过。未改 SSH 业务、Windows 设置或测试断言；
  原失败与环境复测日志均保留。

## 真实 Tauri 桌面与冷启动

使用 computer-use 技能操作最新原生程序、现有数据库和“Harness SDK 桌面验收”会话，
保留原有 gpt-6.1-sol / Chat Completions 及完全访问设置。没有修改配置或启动 I/O 工具。
因此这里证明真实桌面的共享调用链；Messages 专属行为由前述真实 API 矩阵验证，
不把 Chat 桌面结果称为 Messages 桌面验收。

- 短文本实际返回 `SDK_P4_DESKTOP_OK`，成功终态持久化；界面显示耗时和用量。
- 长文本实际增量显示，点击终止后保留中断位置；数据库为 cancelled，只有一条 run_terminal，
  事件序号唯一且连续。取消前缀包含 590 个完整 `SDK_P4_CANCEL_TEST` 标记。
- 确认没有活动运行后，关闭本轮实测进程并冷启动同一程序；首页是用户要求的正常行为。
  从侧边栏打开原会话，中断正文仍可见。
- 点击该回答的“复制回答”，与只读数据库重建的增量正文精确比较：12,881 个字符，全文一致，
  SHA256 均为 `243cb21a796ea9f876964de5e218b1830a671cf0fe87c917d3a2ce2dd3b68b79`。
  重启后 run_terminal 仍为一条，没有重放出额外模型请求。

脱敏结果：本机证据目录内 `desktop-cancel-source.json`、`desktop-restart-result.json`。
数据库正文、剪贴板全文和进程日志不提交。

## 格式检查

`cargo fmt --all -- --check` 重现失败：受控 SDK 现存格式差异，以及 runtime-only
Anthropic snapshot 的 `lib.rs` 引用了未携带的 `tests/support/child_env.rs`。
未为让门禁变绿而改写第三方 runtime 源码或隐藏错误；本轮修改文件另做针对性 rustfmt/diff 检查。


## 夹具修正与证据

`sse_http_framing` 的旧夹具把所有协议事件固定为 `event: message`；Anthropic SDK
`core/streaming.rs` 按原生 event 名分派，因此会跳过真实 message_stop，而旧手写路径只看 JSON type。
先保存真实 HTTP 红测（1 通过、1 失败），再复用已有 `sse_protocol_fixture::encode` 生成原生帧，
保留 BOM、三种换行、多行 data、逐字节 HTTP chunk、取消感知入口及未闭合末帧断言。
修正后复测 2/2 通过；没有改 SDK、生产解析器或放宽协议/终态检查。

完整本地证据目录：`D:/DeepAgent-TestTemp/sdk-p4-acceptance/`。
`workspace-results.json` 保存原始逐目标结果，`final-backend-summary.json` 保存纳入两项复测后的结果；
`workspace-complete.json` 确认 278 目标已全部尝试，原始编译/测试/资源失败日志均保留。
`provider-after.json` 与启动前记录比对一致，供应商协议、启用状态和 revision 未变。

本轮只修改验收 example、两份测试及本报告；不修改 Harness/画布业务、真实凭据、权限或沙箱。
所有构建、临时文件和日志均位于 D 盘。未运行 GPUI；原有无关工作区改动保留，不纳入提交。
