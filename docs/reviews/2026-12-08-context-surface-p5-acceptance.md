# P5：上下文表面验收与清理

本报告属于“请求观测、工具结果表面、重试、缓存”P0–P5。独立无限画布不参与修改。当前结论：已列专项用例通过，执行中采集有界仍有实现缺口，整仓验收仍有阻塞，不能宣布 P5 全部通过。

## 验收矩阵

| 项目 | 实际验证 | 结果 |
| --- | --- | --- |
| 1. 目标历史 | 复制目标会话权威日志与只读数据库快照，经生产 EventStore / Session / replay 冷重开；校验源文件哈希不变 | 通过：174 events、83 native items、51 messages |
| 2. 真实工具输出 | Windows 真实 BashTool / SystemExecutor 经 ToolExecutionPipeline：短输出、100K 长输出、exit 7、20 秒命令被 10 秒工具预算中止 | 这些用例通过；执行中内存采集边界未通过，见下文 |
| 3. 多轮退役 | 真 ChatService、已配置模型、8 轮对话、14 次物理请求、6 次 bash；每轮重建服务与数据库连接 | 通过；旧命令输出按年龄退役，无须先填满 1M 窗口 |
| 4. artifact | 长输出完整 JSON 包含 HEAD / TAIL、artifact 索引存在；通过 ReadFileTool offset / limit 读取 | 通过 |
| 5. 重启恢复 | 真实 Tauri WebView2：回复、流式生成、停止、关闭进程、最新后端冷启动、重新打开会话 | 通过；取消正文 326 字符、SHA-256 完全一致；2 条 assistant，无重复终态按钮 |
| 6. 超时与连接 | SDK HTTP 实测覆盖三协议首字节预算、流空闲预算、断连、连接释放；Runtime 验证首字节失败仅 1 次物理请求，无压缩或盲目重试 | 通过：SDK HTTP 15 项及 runtime 回归 |
| 7. 重试中取消 | runtime 全量包含 backoff 取消、部分输出回滚和工具副作用不重复提交 | 通过；未在真实中转站人为制造可重试故障 |
| 8. 缓存 / 指纹 | 真工具场景 8 轮；稳定前缀、工具 schema 各只有 1 个 hash；只有实际退役造成旧历史变化，其余为追加 | 通过；已报告 usage 加权命中 89.10%，最后一次 98.85%；2 次缓存计数缺席，不能当作零命中 |
| 9. 历史 / 右栏 | 生产组件浏览器分页 / 虚拟化与文件视图；真实 Tauri 重开取消历史、列出并打开独立工作区测试文件 | 通过；浏览器边界用合成 Tauri，桌面补测使用原生 command |
| 10. 构建 / 全量 | fmt、相关 crate 严格 Clippy、前端 pnpm build、Tauri 原生 build；整仓测试另列 | 专项通过；整仓未通过 |

## 纠正历史基线的缺失判断

`ses_01a24afc28c673d39a0fcdd9ff49d48b` 实际存在。SQLite 的 events 表没有对应行，不能证明会话不存在：权威会话记录由文件日志持有。本轮用 `Database::session_memory_path` 定位其目录，排除锁文件复制到临时根目录，并使用生产回放路径验证。没有修改原会话。

## 本轮发现与根因修复

1. **退役规则分散、旧命令长期驻留。** 年龄、压力、微压缩和旧回放共用 `retire_tool_result_text`。年龄退役限定为 bash / shell / exec_command，并保护既有最近 8 个 item；读取文件等工具仍按压力处理，避免破坏 file-read authority。
2. **执行凭据不完整。** renderer 从 `status/result` 或 `status/error` envelope 读取 exit code、timeout、耗时、字节数、artifact；失败结果保持失败，没有 artifact 时不声称已保存 artifact。短结果不扩张，receipt 不递归包装。
3. **图片在文本替换时丢失。** live 和 replay 都经 `ToolResultBody::replace_text` 保留已准入的图片引用。
4. **live / reopen 表面不同，破坏缓存前缀。** snip / doom-loop / todo 提醒以及失败 observation 的恢复提示先写入既有会话日志再采用；复用 `ContextSurfacePersistence`，没有新增 store。测试确认这些提醒不伪装成用户 UI 对话。
5. **观测值失真。** 真实退役的移除字符计入下一物理请求的 `pruned_chars`，不再恒为 0。

真实工具对话中，大结果退役后 `tool_result_tokens` 从 31,794 降到 525，下一请求体约从 178KB 降到 54KB，`pruned_chars=125339`。后续旧失败结果退役另移除 158 字符。原事件和 artifact 仍可读取，未改 artifact GC 规则。

缓存统计：已报告缓存 usage 的 prompt 总量 194,803、命中 173,568，89.099%；所有 prompt 为 214,944，2 个 attempt 缺少缓存计数，保守下界 80.750%。前缀相同不能证明供应商缓存必然命中，仍保留 `provider_cache_state_unknown`，不编造服务端首次 miss 的位置。

同一轮可能有工具前后两次请求，以下按物理请求排序；未报告缓存计数的请求标记为未知，不能解释为实际零命中。

| 请求 | turn | request bytes | prompt tokens | tool result tokens | 已报告命中率 | pruned chars |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 | 49320 | 9983 | 0 | 未知 | 0 |
| 2 | 1 | 49913 | 10087 | 66 | 97.71% | 0 |
| 3 | 2 | 50211 | 10158 | 66 | 未知 | 0 |
| 4 | 2 | 177167 | 26373 | 31586 | 38.34% | 0 |
| 5 | 3 | 177479 | 26440 | 31586 | 99.24% | 0 |
| 6 | 3 | 178684 | 26696 | 31794 | 98.77% | 0 |
| 7 | 4 | 178882 | 26740 | 31794 | 99.09% | 0 |
| 8 | 4 | 53987 | 10972 | 525 | 92.16% | 125339 |
| 9 | 5 | 54185 | 11016 | 525 | 98.77% | 0 |
| 10 | 5 | 55107 | 11176 | 551 | 90.48% | 158 |
| 11 | 6 | 55304 | 11220 | 551 | 98.11% | 0 |
| 12 | 6 | 55891 | 11327 | 616 | 98.31% | 0 |
| 13 | 7 | 56061 | 11361 | 616 | 87.88% | 0 |
| 14 | 8 | 56230 | 11395 | 616 | 98.85% | 0 |

这组结果不要求命中率单调上升：新长输出会扩大未缓存尾部，退役会重建部分历史前缀，供应商也未提供逐位置缓存证明。请求 13 的局部 fingerprint 显示仅追加，仍出现部分 miss，不能据此认定本地上下文重写。

## 清理与兼容性

- 删除 test-only 重复 `micro_compact_response_item_outputs` 及只覆盖该死路径的测试；生产 micro-compaction 仍保留，使用统一 renderer。
- 删除旧回放的独立头部截断 JSON；旧日志继续兼容，输出经相同 receipt renderer。
- 删除无效 `cleanup_on_run_end` 字段和 `with_result_policy` 的无用路径列表参数；所有仓内调用方同步。这是 Rust 源码接口调整，没有数据库迁移或新增权限设置。
- `record_memory_attachment` 泛化更名为 `record_context_attachment`，同步仓内实现；不支持的 writer 明确报错，不静默丢内容。
- 迁移本领域真实 compaction 验收 fixture 的 `RecordingTransport`：在 SDK HTTP executor 处观察 SDK 构造请求，旧 stream 入口明确拒绝；保留 SDK 的编码与解码。
- 前端只同步既有重试状态组件的测试契约（maxAttempts / retrying），未新增 UI 控件。
- 同步旧测试的 1M 默认上下文断言；没有更改模型容量配置或生产默认值。
- 同步 golden trace 的 P1 `model_attempt_receipt` 事件；保持事件顺序和单一终态断言。

## 验证命令与结果

使用 `node scripts/cargo-native.cjs` 注入已有本机编译依赖；不安装新的业务依赖。

| 命令 / 测试范围 | 结果 |
| --- | --- |
| `fmt --all -- --check` | 通过 |
| `test -p deepagent-runtime -p deepagent-core --lib --offline` | runtime 535 通过 / 3 原忽略；core 51 通过 |
| `test -p deepagent-models --test sdk_runtime --features http --offline` | 15 通过 |
| AppCore `context_runtime::`，keychain / web | 65 通过 / 8 opt-in 忽略 |
| AppCore `input_runtime::` | 37 通过 |
| AppCore `runtime_snapshot::` | 10 通过 |
| 目标历史 opt-in 回放 `--ignored --nocapture` | 1 通过；已实际执行 |
| AppCore `p5_ -- --include-ignored --nocapture` 最终重编译复测 | 3 通过，包括目标历史、真实命令 / artifact、失败 observation / 提醒恢复 |
| 相关三 crate `clippy --lib ... -- -D warnings` | 通过；依赖 eventsource-stream 仍有 Cargo 提示的告警 |
| `cd apps/desktop; pnpm build` | 1,025 测试通过 / 3 原跳过，TypeScript、Vite 通过；存在 chunk size 提示 |
| `check-history-pages.browser.cjs` / `check-files-workspace.browser.cjs` | 通过 |
| Tauri `build ... --bin deepagent-desktop --offline -j 1` | 最新生产代码构建通过；OpenSSL PDB / LIBCMT 链接告警仍存在 |
| `test -p deepagent-models --features http --test management_sdk_http --test messages_http --offline` | 过时契约修复后 7 + 4 通过 |
| AppCore `--test golden_trace` | P1 请求回执契约同步后 3 通过 |

以上通过结论不覆盖其余整仓测试。

最终整仓运行 `test --workspace --offline --no-fail-fast -j 1 --config profile.test.package.deepagent-app-core.debug=0` 已结束，exit 101：310 个目标（含 doc-tests），6,305 通过、402 失败、190 原忽略，无未完成目标。统计只取每个父测试目标的最终结果，排除子进程测试打印的重复计数。

| 失败目标 | 全量失败数 | 说明 |
| --- | --- | --- |
| AppCore lib | 64 | 包括 SDK 旧 fixture、completion build 等，未全部定位或修复 |
| AppCore golden_trace | 1 | 缺少 P1 新增的 model_attempt_receipt 事件预期；同步后该目标 3 项复测通过 |
| AppCore harness_registry_run | 8 | 尚未通过 |
| AppCore kernel_v2_e2e | 208 | 尚未通过，用户已有未提交改动未覆盖 |
| AppCore mcp_kernel_e2e | 38 | 尚未通过 |
| AppCore runtime_speculation_audit | 8 | 尚未通过 |
| AppCore usd_accounting_e2e | 5 | 尚未通过 |
| AppCore workflow_audit | 6 | 尚未通过，未修改画布 |
| builtins lib | 3 | Windows 符号链接权限 1314 |
| CLI bin | 53 | 尚未通过 |
| models management_sdk_http | 1 | 旧 sdk_timeout 断言改为结构化 total_timeout；该目标 7 项复测通过 |
| models messages_http | 1 | 旧 stream / with_client_builder 断言迁入实际 SDK 推理和发现入口；该目标 4 项复测通过 |
| runtime h55_thinking_adapter | 4 | 旧 Transport 不支持 SDK runtime / 等待旧注入点，未迁移 |
| session lib | 1 | database locked；单独重跑通过，全量再次复现，未消除并发问题 |
| SSH lib | 1 | WindowsApps 的 WSL Bash 启动器找不到 /bin/bash |

后续专项通过不回写为本次整仓全绿；尚未在这些测试修复后重跑整套 workspace。未再次运行真实 API 的全部三协议矩阵，P5 的真实模型多轮验证使用当前数据库选中的 Chat 协议；三协议错误与流控制由实际 HTTP fixture 验证。

## 整仓门禁与范围

执行中采集存在额外缺口：`crates/deepagent-builtins/src/bash_tool.rs` 的 `run_process_controlled` 使用两个 `Arc<Mutex<Vec<u8>>>`，`drain_pipe` 持续 `extend_from_slice`，返回后才进入工具结果预算。已验证的 head/tail 是模型可见表面，并不等于进程采集内存有上限。本轮没有用耗尽机器内存的方式验证该缺陷，也没有直接截断管道原文来伪装修复。完整修复需要让原文落盘与有界内存预览分离，并将已落盘原文交给现有 artifact 发布流程；当前 CommandOutcome / ToolOutput 边界仍要求完整字符串，应在该边界收敛后再验收内存上限。这是 P2 生命周期中遗留、P5 发现的未完成项。

扩大回归发现 AppCore 旧手写 Transport fixture 仍未迁移。例如 hook usage、cron 的 HeldTransport、部分 child workspace / resume fixture 仅实现旧 `stream` / `stream_cancelled`，没有 `sdk_runtime`。生产 SDK 入口拒绝它们，导致直接 SDK runtime 错误，或 usage=0、fixture 边界未到达、等待通知超时。应迁移测试注入点和合法 SDK 响应类型，不能恢复生产旧传输作为 fallback。

此外还有独立问题：Windows 符号链接测试报 1314 权限不足；SSH 测试的 `bash.exe` 解析为 WindowsApps 的 WSL 启动器，实际 `/bin/bash` 不存在；Session 并发测试曾报 database locked，单独重跑 27 项全部通过，当前不能认定根因已修。AppCore knowledge capture 单独复测仍超时，其 DelayedCapture 只有旧 stream 注入点；completion build 单独复测仍未产生 build-started，需继续定位，不能笼统视为环境或本轮表面规则问题。

本轮不扩大修改这些业务规则，不删失败测试掩盖门禁，也不修改无限画布及用户已有未提交改动。

## 本机证据

脱敏数值日志位于 `target/p5-*`，截图与隔离数据位于 `target/p5-desktop/`、`apps/desktop/target/history-pages/`、`apps/desktop/target/files-workspace/`。它们是未提交验收产物；数据库副本、密钥、真实正文、完整工具结果不入 Git。桌面验收使用独立 data root / workspace，启动回首页属于用户认可的正常行为。

## 2026-12-09：复用已保存模型与 SSH 配置补测

用户明确指出系统已有配置可以用于测试，本次直接使用它们，经只读 SQLite 快照及既有 SecretStore 解密；没有在代码、参数或日志中写入密钥，也未改原数据库。

- 新增 opt-in example `configured_services_acceptance`，复用桌面使用的 `SqliteSshConfigStore` / `SshService` / `SshHostKeyStore`。原 SSH 配置复制到临时数据根目录，沿用现有 known_hosts 及信任记录；只对副本使用 Strict，避免验收自动登记未知主机。原配置与密钥不改写。
- 当前有 1 个保存的 SSH 连接；`--ssh` 实际连接、执行固定 `printf` 标记、断开全部通过，总耗时 2,298ms，远端命令 125ms。未创建远程文件、未修改系统配置、未安装依赖。日志只保留序号、状态、耗时。
- 当前有 5 个启用模型可以读取凭据，协议均为 Chat；另一个默认 Responses 条目凭据为空。这是这次读取的配置状态，不代表供应商只支持 Chat。
- 使用现有 `cache_prefix_p4 --execute --groups=1 --turns=2`，通过正式 ChatService 向当前选中 `gpt-6.1-sol` 发送两轮真实请求；两轮均成功且历史答案正确。第二轮 prompt 9,840 tokens，缓存命中 9,600 tokens（97.56%）；第一轮缓存计数未报告，不当作零命中。
- 这次真实 SSH 通过不能替代本机 WSL Bash 失败用例；两者的执行环境不同。两轮模型通过也不能替代三协议全部矩阵或整仓失败项。

构建、整仓格式检查、新增 example 严格 Clippy（`-- -D warnings`）通过；新增 example 的命令为 `build -p deepagent-app-core --example configured_services_acceptance --features keychain,web --offline`，只输出脱敏状态。真实结果保留在 `target/p5-configured-*`，不提交数据库或凭据。本轮仅增加验收入口与报告，没有重跑整套 workspace 或修改正式业务代码。
