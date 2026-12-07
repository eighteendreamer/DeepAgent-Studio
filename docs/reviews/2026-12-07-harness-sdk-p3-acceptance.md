# Harness SDK P3 验收结果（2026-12-07）

结论：**未通过完整验收**。前端、Tauri原生构建和真实桌面主调用链通过；后端回归仍有失败与超时。
本轮范围是Harness及其模型接入，不修改画布业务、真实模型配置、权限或沙箱规则。

## 执行范围与统计口径

- 首次`cargo test --workspace --offline --target x86_64-pc-windows-msvc --no-fail-fast -j 2`
  被`computer_control_all_apps.rs`误识别为独立集成测试阻塞，9个编译错误。该文件其实由
  `computer_control.rs`作为子模块加载。仅移动为`computer_control_all_apps/mod.rs`，内容逐字节
  校验一致，父模块声明不变。父测试已执行：6通过、31忽略，包含该模块的两个普通用例。
- 修正后全Workspace `--no-run --message-format=json`编译成功，得到275个测试可执行目标。
- 复用前轮73个已完成目标结果，保留3个已确认超时目标（AppCore库、golden_trace、kernel_v2_e2e）。
  其余199个目标逐个续跑；使用Cargo返回的真实可执行路径、所属manifest目录，`--test-threads=2`，
  单个目标120秒截止，超时终止该测试进程树并保留日志。非正常超时不能算作通过或忽略。
  这是跨两轮完成的目标级覆盖，不是一次不中断的Cargo全量成功结果，也不是all-features验收。
- 汇总：275目标中250通过、21失败、4超时；250包含准备正确CLI产物路径后通过的1个目标。
  完整结束的目标汇总为4104用例通过、230失败、123忽略。超时目标已输出的部分用例不重复累加，
  所以这230不包含它们内部已观察到的失败；不能用这些数字宣称全部用例已执行完成。
- `cargo test --workspace --doc --offline --target x86_64-pc-windows-msvc --no-fail-fast -j 2`：
  exit0，2个文档用例通过；文档用例与上述4104单独计算。
- 本轮未再次重编译前端：复用上一轮`pnpm build` exit0、1012前端测试通过、TypeScript与Vite打包通过。
  桌面复用本轮源码对应的新构建，SHA256与上轮验收一致，原生构建exit0；不使用更早的旧程序替代。

## 真实Tauri桌面

使用现有数据库、项目cs-workspace与已选gpt-6.1-sol / Chat Completions，不新建隔离配置，
不写入新Key，不改变模型供应商设置。电脑交互使用computer-use技能；前次用户Esc已终止，
本次在用户明确“继续验收”后重新启动桌面自动化。

- 上轮真实发送、增量渲染与取消已有证据；两次成功、一次取消、一次失败均为单一终态，序号唯一连续。
- 本次补完冷启动：启动前无DeepAgent桌面进程，启动后从侧边栏打开原验收会话，成功正文、错误信息、
  累计用量和模型选择可恢复，终态没有重复。启动与刷新仍落首页，不自动恢复当前会话。
- 新发现：取消时已显示的部分正文，冷启动打开后只剩`cancelled by user`；原增量事件仍存数据库。
  这是历史展示/恢复缺口，不能把“终态持久化正常”扩大成“所有草稿恢复正常”。
- 工作区内真实文件工具成功：创建唯一的`sdk-harness-acceptance-20261207.txt`，精确内容
  `SDK_WORKSPACE_TOOL_OK`；一次tool_started、一次tool_completed、一个succeeded终态。
  文件为验收产物，保留在用户现有cs-workspace，未修改其他文件，未使用终端工具。
- 上次跨工作区文件请求仍为失败：完全访问下检查点层报`checkpoint target escapes workspace`，
  文件未创建且错误可见。检查点的`confined`分支只接受workspace_root内路径。
  记录为需核对的权限/检查点边界问题；本次没有放宽任何限制。

## 失败定位与后续顺序

1. 多个Harness/Runtime/计费测试明确报`SDK HTTP runtime is unavailable`，自定义旧HttpTransport
   夹具没有接SDK runtime。必须迁移真实测试producer，保留计费/取消/工具断言；不能恢复旧协议回退，
   也不能据此推定所有失败只是测试问题。Hook计费用量0而预期1000已单项复现。
2. Harness SDK stdio初跑14失败，原因是硬编码`target/debug/deepagent.exe`缺失。
   将本轮已构建CLI sidecar的相同字节准备到该期望位置，不覆盖已有程序；复测15/15通过。
   原失败和复测均保留，暂未修改该测试的路径解析代码。
3. Messages端点期望仍为`/v1/messages`，当前旧路径为`/anthropic/v1/messages`，按P4处理。
4. Windows符号链接测试存在错误1314（缺少所需特权）；未修改Windows安全或权限配置。
5. 其他插件清单、Office描述符、探针缓存、MCP安装生命周期、SSH shell等失败仍独立列出，
   未进行基线对比，不能自动宣称是既有问题。应在处理SDK测试夹具后逐项复核。
6. 超时目标需要独立调查等待与取消；本轮使用截止时间完成覆盖，不删除、忽略或改写其断言。
7. 用户已确认刷新/重启返回首页是预期行为，不列为缺陷。取消草稿恢复另行处理；
   跨工作区检查点边界仍待独立核对，本轮不放宽写入范围。

## 尚未通过的目标

用例数字依次为通过 / 失败 / 忽略；超时目标不提供不完整的最终计数。

| 目标 | 结果 | 用例计数 |
| --- | --- | --- |
| `deepagent-ssh` / `deepagent_ssh` | 失败 | 59 / 1 / 0 |
| `deepagent-app-core` / `harness_model_resolver` | 失败 | 11 / 1 / 0 |
| `deepagent-app-core` / `mcp_kernel_e2e` | 失败 | 1 / 38 / 0 |
| `deepagent-app-core` / `harness_registry_run` | 失败 | 4 / 8 / 0 |
| `deepagent-app-core` / `host_session_audit` | 失败 | 0 / 5 / 0 |
| `deepagent-builtins` / `deepagent_builtins` | 失败 | 383 / 3 / 3 |
| `deepagent-mcp` / `deepagent_mcp` | 失败 | 134 / 3 / 1 |
| `deepagent-runtime` / `deepagent_runtime` | 失败 | 446 / 78 / 3 |
| `deepagent-context` / `deepagent_context` | 失败 | 70 / 2 / 0 |
| `deepagent-app-core` / `deepagent_app_core` | 超时 | 未完成 |
| `deepagent-app-core` / `golden_trace` | 超时 | 未完成 |
| `deepagent-app-core` / `kernel_v2_e2e` | 超时 | 未完成 |
| `cli` / `deepagent` | 超时 | 未完成 |
| `deepagent-app-core` / `usd_accounting_e2e` | 失败 | 3 / 63 / 0 |
| `deepagent-app-core` / `runtime_probe_responsiveness` | 失败 | 1 / 1 / 0 |
| `deepagent-app-core` / `plugin_real_fixtures` | 失败 | 2 / 2 / 0 |
| `deepagent-app-core` / `runtime_speculation_audit` | 失败 | 2 / 8 / 0 |
| `deepagent-app-core` / `office_agent_acceptance` | 失败 | 0 / 2 / 0 |
| `deepagent-app-core` / `workflow_audit` | 失败 | 138 / 6 / 28 |
| `deepagent-mcp` / `npx_install_lifecycle` | 失败 | 3 / 1 / 0 |
| `deepagent-runtime` / `tokenizer_pressure_audit` | 失败 | 1 / 1 / 0 |
| `deepagent-runtime` / `tool_protocol_identity` | 失败 | 0 / 1 / 0 |
| `deepagent-runtime` / `h55_thinking_adapter` | 失败 | 0 / 4 / 0 |
| `deepagent-context` / `deepseek_tokenizer_audit` | 失败 | 8 / 1 / 0 |
| `deepagent-models` / `messages_client` | 失败 | 7 / 1 / 0 |

## 本地证据与交付

### 取消正文恢复桌面复验（2026-12-07）

- 基于 `437ed4f3` 构建最新 Tauri 后端：`cargo build --manifest-path
  apps/desktop/src-tauri/Cargo.toml --offline -j 1`，退出码 0。
  构建、临时文件和日志均在 D 盘。存在 OpenSSL 调试符号链接警告，未阻止构建。
- 实测程序 SHA256：`B58162BA6EE7E78C6CFC1B926E309A93F23F94A572E6C1C20BD9570EC907718E`。
  关闭旧程序后启动该程序，确认使用现有数据库，且没有运行中的任务。
- 使用 computer-use 连续完成两次进程冷启动；两次均正常进入首页，再从侧边栏打开
  “Harness SDK 桌面验收”。取消的历史回复可见，保留 656 个完整的 `SDK_CANCEL_TEST`
  标记，第 657 行停在原中断位置。
- 两次分别点击该回复的“复制回答”，与只读查询所得原始增量正文比较：均为 13,022 字，
  全文完全一致，SHA256 均为
  `5b07613c1b14c1ee8fc4c3527841b14d2534f009f0c8f96ac3aa4eebd4a32a95`。
  不再只显示 `cancelled by user`，没有文本重复。
- 原运行的 241 条 run_events 未变化，run_terminal 仍只有一条，未新增模型请求。
  文件变更列表显示在总结正文之后、数据统计之前；结束后输入框上方的变更胶囊未显示。
- 本次复验范围为既有取消回复的重启恢复，未新发生成请求、未修改权限或模型配置，
  未执行文件撤销。应用最后保留运行。该专项通过不代表前述 Workspace 全量失败已解决。
- 脱敏摘要与比对脚本保存在
  `D:/DeepAgent-TestTemp/cancelled-prefix-desktop-acceptance/`；不提交数据库正文和运行日志。

完整证据目录：`D:/DeepAgent-TestTemp/sdk-p3-acceptance/`。
`final-backend-summary.json`为275目标逐项结果，`resume-plan.json`记录复用/续跑分配，
`resume-results.json`记录199目标退出码、耗时、超时与日志；`cold-start-summary.json`和
`workspace-tool-summary.json`记录只读数据库核验的安全摘要。原日志留本机，不提交敏感运行数据。
本轮测试及编译目录均在D盘；不修改画布业务代码，不运行GPUI。

提交只包含测试模块目录修正和本验收报告。其他既有未提交改动保持原样。
