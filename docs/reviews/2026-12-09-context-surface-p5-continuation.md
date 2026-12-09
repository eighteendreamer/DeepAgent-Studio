# 上下文 P5：MCP 发布、时序回归与桌面恢复验收

本轮继续上下文 P0–P5 的最终验收。只提交 Harness 的 MCP 修复、测试时序和独立桌面验收脚本；不修改独立无限画布、权限、超时配置、用户模型配置或其他已有 WIP。完整 P5 尚未通过。

## 修复及依据

MCP 配置保存和 Ready 发布原先不在同一同步边界：禁用后下一次 admission 仍可能读到旧能力。配置变动现在在返回前撤回对应能力，推进 host generation 并取消旧 host waiter；后台发布与保存持有相同 active-fingerprint 锁，且核对 slot 指纹。插件共享连接和已入场运行保留自己的客户端；未变配置不触发失效。新增断言验证共享插件 owner、内置 owner 和未变配置；H-219 保留禁用后立即 admission 的断言。

初始化测试先前只等待连接 connected，而 Ready 发布是独立步骤。现改为等待合法工具实际发布，再运行原工具执行断言；没有放宽结果。

会话记忆和子代理测试将数据库/SDK 准备耗时与取消/截止时间断言分开，复用已有 preparation_clock。前者到真实笔记编辑边界后恢复实时时钟；后者到真实工具/审批边界后推进原有一秒截止时间。仍验证控制门、唯一终态、工作树保留和失败恢复，不修改生产超时。

## 最新验证

| 验证 | 结果 |
| --- | --- |
| AppCore lib，4 个测试线程，最终 MCP 同步修复后 | 1,827 通过、0 失败、44 原忽略；331.43 秒 |
| mcp_kernel_e2e，同次最终回归 | 39 通过、0 失败；46.41 秒 |
| cargo fmt --all -- --check / git diff --check | 通过 |
| Tauri 后端原生 build，最终同步修复后 | 通过；OpenSSL PDB / LIBCMT 链接告警保留 |
| 前端构建 | 前一轮构建通过；本轮无前端业务代码变更 |
| 新增 check-partial-recovery-native.cjs | 真实 Tauri 取消后，4,370 字符在冷进程重启前后逐字一致；UI 重新打开可见；一个物理模型请求、一个取消终态、无 pageerror |

桌面脚本使用本机 loopback Responses fixture、独立 data root 和 WebView 数据目录，不使用真实凭据。请求构造、SSE 解码、ChatService、持久化、UI 和重启均走正式路径。fixture 保持流在 terminal 前挂起，用户侧停止按钮触发取消；重启后不会重发请求。验收产物位于 apps/desktop/target/partial-recovery-native/，不提交。

执行方式：从 apps/desktop 运行 node scripts/check-partial-recovery-native.cjs src-tauri/target/debug/deepagent-desktop.exe。Playwright 可通过既有 DEEPAGENT_TEST_PLAYWRIGHT 指向本机已安装模块；没有新增项目依赖。

## 整仓结果与剩余门禁

完整 workspace --offline --no-fail-fast --test-threads=4 已结束，exit 101：310 个父目标，6,423 通过、295 失败、190 忽略，无未完成目标。统计按每个 Running / Doc-tests 目标的最后结果，排除嵌套子进程重复计数。此轮全量开始于最终 MCP 互斥补充之前；补充后重新运行上述 AppCore lib 和 MCP 目标，不把专项结果加减成新全量结果。

| 失败目标 | 数量 |
| --- | --- |
| harness_registry_run | 8 |
| kernel_v2_e2e | 209 |
| runtime_speculation_audit | 8 |
| usd_accounting_e2e | 3 |
| workflow_audit | 6 |
| builtins lib | 3 |
| CLI bin | 53 |
| runtime h55_thinking_adapter | 4 |
| SSH lib | 1 |

295 个失败中，212 个失败块直接报告旧自定义 Transport 没有 SDK runtime。其他包括等待旧 fixture 通知的超时、不被 Responses SDK 支持的 reasoning 枚举和待定位断言；不能把所有失败都归为同一原因。builtins 三项明确是 Windows 符号链接权限 1314；SSH 本机 Bash 环境问题仍在。剩余夹具应继续迁入 SDK HTTP seam，不恢复旧生产 fallback，不删断言。

严格 clippy -p deepagent-app-core --lib --offline -- -D warnings 未通过：依赖 deepagent-models 在未启用 http 的配置下，provider_error.rs 的 from_json_error / sanitize_message / redact_token_like_key 被报告 dead_code；reqwest_transport.rs 的调用者属于 http 功能。该门禁未放宽，本轮没有修改模型层或画布来消除告警。

## 真实服务结果及限制

本轮延续任务已执行的三协议真实矩阵：Responses 10/11、Chat Completions 10/11、Messages 1/11。Responses 缓存场景遇上游流失败，Chat 缓存场景遇 429，Messages 多项返回 502；取消成功不能证明其余能力通过。未通过项仍需在上游恢复后补验。

隔离数据的四轮真实 ChatService 对话均成功、历史答案正确；已报告缓存请求加权命中率 98.09%，未报告缓存的已知 prompt 计入分母后下界 73.70%。四轮共五个物理 attempt，第二轮有一次上游失败后重试；不能将未知缓存计数当成已知零命中。真实 SSH 连接/固定只读标记/断开通过（本轮日志 2,700ms）；这不替代 SSH 本机 Bash 测试或有界采集修复。

Sandboxie / Windows Sandbox / SSH 的采集无界特征基线已有独立报告，本轮未声称这些执行路径已经完成有界内存治理。数据库、密钥、模型正文、完整工具输出及本机日志均不提交。
