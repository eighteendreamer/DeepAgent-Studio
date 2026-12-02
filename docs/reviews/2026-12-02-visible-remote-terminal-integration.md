# 远程 AI 绑定可见终端：接入与验收

> 此文记录 b567c1c6 的历史实现。后续按用户要求移除了自动 Shell 集成及其前置条件；当前方案见 `2026-12-02-remote-terminal-stream-correction.md`。

日期：2026-12-02。前置实验：`2026-12-02-remote-shell-feasibility.md`。

## 本轮行为

- 远程聊天发送时借用当前选中的具体终端，携带版本为 1 的临时绑定；同次运行不随标签切换而改变目标。
- 现有 `bash` / Git 执行器在该运行内指向同一 SSH PTY。UI 工具事件只负责展示，不再写入第二次命令，也不会另建 shell。
- 界面与模型使用独立 cursor 读取同一份后端输出；模型初始上下文附带最近 200 行、最多 6000 UTF-16 字符的屏幕快照。绑定令牌不会进入提示词或事件持久化。
- 每个新远程 PTY 异步注入已有 Bash/Zsh shell integration，在当前 shell 内选分支，不追加独立 SSH 环境探测。不写远端 profile，不清空 PS1 / PROMPT_COMMAND / HISTFILE。
- shell integration 必须到达空闲提示符，且没有待提交输入或文件传输，才允许借出输入控制。无法判断状态时显示错误，不回落独立 SSH 或本机执行。
- 租约通过现有 `TerminalLeaseRegistry` 从 User 转给 Runtime，后端 claim 再轮换一次防止重放；终端仍保留原 UI run_id。执行权限继续经过既有工具权限与审批。
- 显示“AI 正在此终端执行”和“接管终端”；用户输入在 AI 持有租约时受阻，用户接管使旧 AI 租约失效。旧运行的迟到清理不能释放新运行的借用。
- 执行串行化；非零退出保留输出和状态。PTY stdout/stderr 合流，不能假装仍是两路输出。
- 取消、超时、输出缺口、退出状态未知时返回已取得的部分输出，不自动重放或销毁用户 shell；该借用不再允许后续命令，控制归还用户。正在运行的远端程序可能继续运行，用户接管后可决定是否 Ctrl+C。
- 绑定关系通过现有 runtime diagnostics 记录 run/session/terminal/generation；不记录租约令牌或屏幕内容。

## 代码边界

`deepagent-terminal::BorrowedTerminal` 是现有 terminal backend 的短期借用适配：没有新进程管理器、第二套输出缓存或租约中心。它通过已有 OSC 777 协议取开始、结束、提示符及退出状态。

`apps/desktop/src-tauri/src/remote_terminal.rs` 为本次运行克隆 ChatService 的配置句柄，覆盖 executor/context factory。全局 ChatService、其他运行及旧客户端没有变化。`start_chat_v2` 的绑定参数可选，旧客户端保持兼容。

前端借用链路：`TerminalSessionController → TerminalPlugin → TerminalWorkspace → RemoteView → RemoteChatPanel → startChatV2`。借出后立即禁止本地输入；后端租约变化通知采用现有 Tauri 事件机制，带 scope 和 epoch 过滤。

## TDD 与实际验收

先运行新增测试，确认缺少 BorrowedTerminal、lend 和 takeover 的红灯；随后逐步实现。另补了两个真实复现：旧借用清理释放新运行，以及 end 事件之后的迟到 prompt 被误认为下一条命令完成。

| 检查 | 结果 |
| --- | --- |
| `cargo test -p deepagent-terminal --offline` | 21 项通过，含分字节解析、输出共享、退出码、取消、超时、重放、接管及 Drop 清理 |
| `cargo clippy -p deepagent-terminal --all-targets --offline -- -D warnings` | 通过 |
| `cargo test -p deepagent-ssh --test terminal_sessions --test native_transport --offline -j 2` | 13 项通过 |
| `cargo test -p deepagent-ssh --test borrowed_bash --offline -- --ignored --nocapture` | 1 项真实 Bash + 生产 SSH 后端回环验收通过 |
| `pnpm test:terminal-session` | 63 项通过，0 跳过；之后新增 API 绑定测试所在文件另跑 8 项通过 |
| `tsc --noEmit -p apps/desktop/tsconfig.json` | 通过 |
| `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 2` | 通过 |
| `cargo fmt --all -- --check` | 通过 |
| `vite build` | 通过；仍有项目既有浏览器兼容和包体积警告 |
| 浏览器真实 React/xterm 验收 | 通过：借用同一终端、AI 控制提示、输入隔离、接管，以及新建/切换/分屏/移动/关闭布局 |

回环验收 `borrowed_bash.rs` 使用临时凭据、临时 HOME 和合成 alias，仅监听 127.0.0.1；通过现有生产 SshTerminalSessionBackend / russh 传输和真实 Bash 执行。它确认用户先设置的 `/tmp`、环境变量和 `up` 别名能被 AI 借用执行继承，输出只出现一次，退出码 7 及 stdout/stderr 保留，原 PROMPT_COMMAND 仍执行，归还后原终端仍活着。

测试服务器确认 PTY 请求但实际以管道桥接 Bash，并模拟 CR 行规程；因此不是对远端真实操作系统 PTY 的完整替代。运行该 opt-in 测试需先从前端 `remoteShellIntegrationCommand` 生成脚本，通过 `DA_TEST_BASH`、`DA_TEST_INTEGRATION_FILE` 提供路径，不在参数中传凭据。

浏览器验收使用内存传输并运行真实组件。产物在忽略目录 `apps/desktop/target/terminal-workspace/`：`remote-ai-control.png`、布局截图及 `results.json`，不是生产服务器截图。

本机默认 pnpm shim 指向缺失的 Node v24.18.1，因此本轮调用可用的 Node 和应用提供的 pnpm，仅调整验证子进程 PATH，未修改用户全局环境。真实 Bash 测试使用 `E:/Git/bin/bash.exe`。一次并发构建期间 Bash 夹具 5 秒超时，释放构建负载后原测试无修改通过。

## 全量检查限制

- `pnpm build` 已执行，停在本轮未修改的 `check-hover-info.test.cjs` 两项断言：原生 title 提示及 Web 搜索设置的 role="switch" 期望。相关终端测试和独立 TypeScript/Vite 检查通过。
- `cargo test --workspace --offline -j 2` 已执行，停在本轮未修改的 `deepagent-app-core/tests/computer_control_all_apps.rs`：根级 `use super::*` 及夹具类型未定义。没有将 workspace 全量回归标为通过。
- 未使用用户远程服务器、凭据或真实模型执行命令，未启动截图中的业务服务。尚需重启新版 Tauri 后重新打开远程终端，完成用户主机 + 模型的完整联调。
- Bash 已实测；Zsh 路径复用现有集成，本机未做真实 Zsh 验收。缺少可靠集成、忙碌、嵌套 shell、等待密码或全屏程序时不承诺自动执行。多行命令要求当前终端启用 bracketed paste。

## 使用验收

1. 运行新版 Tauri，重新打开远程终端并等待集成就绪。
2. 手动进入项目并激活所需环境；先用无副作用的 `pwd` 或环境检查请求验证同一个终端。
3. 在右侧发送操作请求，观察左侧仅执行一次命令；右侧工具卡展示该次输出。
4. 长命令运行时点“接管终端”，确认可恢复人工输入；AI 不能继续使用旧输入租约。

不需要在远程安装 Codex 或 DeepAgent daemon。
