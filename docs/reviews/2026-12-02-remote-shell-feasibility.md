# 常驻远程 shell 与可见终端共享：可行性验证

日期：2026-12-02。范围：实验、历史定位和实现约束；本轮不修改正式执行路径。

## 结论

1. 常驻交互 Bash 能保留 cwd、export、alias 和函数，base64 + eval 可以传递多行和 heredoc。
2. 新开一条常驻通道只能保留它自己的环境，不能继承另一个终端的进程状态。目标体验需要绑定左侧具体 PTY，将同一次执行的输出同时提供给界面和模型。
3. 用户提供的哨兵解析算法存在可复现的分包、回显和消息处理缺陷，不能直接作为生产实现。
4. 升级前确实会向左侧终端写入命令，但已查到的实现还会在后端独立执行；没有将那次可见执行的输出返回给模型。应恢复目标体验，同时消除重复执行。

## 实际运行的测试

新增实验入口：`apps/desktop/scripts/probe-remote-shell-feasibility.test.cjs`。

无新增依赖。真实 shell 使用本机 `E:/Git/bin/bash.exe`，版本为 GNU Bash 5.3.15(2)。仅使用临时 HOME、合成配置和测试命令，不读取个人 profile，不访问用户远程服务器，不运行截图中的服务启动命令。

### 红灯：复现候选算法缺陷

```powershell
$env:DA_PROBE_CANDIDATE = '1'
node --test --test-name-pattern='marker prefix|split exit|every byte|ExtendedData|echoed wrapper' apps/desktop/scripts/probe-remote-shell-feasibility.test.cjs
```

结果：5 个断言失败，属于预期复现。实验用 JavaScript 等价表达所贴 Rust 的 `while let Data`、分块 `from_utf8_lossy`、`find(marker)` 逻辑，未声称已编译所贴 Rust。

| 输入 | 候选算法实际行为 | 所需行为 |
| --- | --- | --- |
| 只收到哨兵前缀，退出码尚未到达 | 提前返回退出码 -1 | 等待完整帧 |
| 退出码之后的 `__` 被拆包 | 提前返回退出码 -1 | 等待完整结束符和换行 |
| 中文 UTF-8 字符被拆成两个 chunk | 产生替换字符、输出乱码 | 保留原始字节或流式解码 |
| 收到 SSH ExtendedData | while-let 结束，被当成 shell 关闭 | 按消息类型处理；消息本身不代表关闭 |
| 带 PTY 的命令回显中出现哨兵字面量 | 把回显误判为完成 | 只认完整结果帧，不认输入回显 |

### 绿灯：受控 Bash 与完整字节帧对照

```powershell
Remove-Item Env:DA_PROBE_CANDIDATE -ErrorAction SilentlyContinue
$env:DA_TEST_BASH = 'E:/Git/bin/bash.exe'
node --test apps/desktop/scripts/probe-remote-shell-feasibility.test.cjs
```

结果：12/12 通过、0 跳过。包括上述 5 项、真实历史处理器回放，以及 6 项 Bash 实验：

- cwd、变量、合成 profile 中的 alias 和函数跨命令保留；可枚举 alias 和函数。
- 非零退出码 7、stdout、stderr 均可取得，后续命令还能运行。
- 引号、多行、中文和 heredoc 内容保持。
- `</dev/null` 使 `read` 返回 1，不会读走后续协议输入；同时证明此入口不提供交互输入。
- 独立 shell 无法读取可见 shell 的临时变量；复用同一 shell 时，用户和 AI 操作可相互继承状态，输出进入同一份流。
- 超时后关闭并新建 shell 可以恢复命令执行，但原有临时变量丢失。

对照帧解析器仅存在于实验脚本。未作为生产实现，未覆盖输出上限、所有恶意输出、真实 PTY 行规程或完整 SSH 生命周期。

真实 Bash 使用 `--noprofile --norc --login -i` 并显式加载合成 profile，以避免运行个人启动命令。此项验证交互 shell 状态保持，不代表已经验证任意服务器的 `.bash_profile` / `.bashrc` 加载规则。

### 现有路径回归

```powershell
$env:DA_TEST_BASH = 'E:/Git/bin/bash.exe'
node --test apps/desktop/scripts/check-terminal-shell.test.cjs apps/desktop/scripts/check-remote-chat.test.cjs apps/desktop/scripts/check-terminal-controller.test.cjs
```

结果：22/22 通过、0 跳过。覆盖现有远程消息路由/顺序、终端 cursor/租约/输出通知、UTF-8、关闭清理、Bash/PowerShell shell integration。

本轮实际运行使用已验证的 Node 可执行文件 `E:/miniconda3/Lib/site-packages/playwright/driver/node.exe`。以上 `node` 命令为便于复现的简写。测试设置的环境变量均在调用后恢复。

## 升级前后定位

### 历史行为

`a14ecd0a^:apps/desktop/src/components/remote/FloatingChat.tsx` 的 `handleRuntimeEvent`：

```typescript
if (toolName === "bash" && toolInput.command) {
  summary = String(toolInput.command);
  if (connectionId) sshPtyWrite(connectionId, summary + "\r").catch(() => {});
}
```

实验从 Git 读取该真实历史处理器，用 TypeScript 编译后回放 `tool_started`：即使模拟 PTY 永远不返回结果，处理器仍立即返回，并已经提交额外的终端输入。测试未执行任何历史业务命令。

同版本 `SshExecutor::run` 另外调用 `ssh.exec(&handle, command)`；模型读取的是后者结果，而不是前端额外写入那次的结果。这解释了“命令能显示到左侧”，但不构成端到端共享执行结果的证据。

`036479d4` 将终端从 connection-id 定位的旧 PTY 迁移到 `TerminalSessionController` 的具体会话、token 和输入租约；旧聊天侧仍保留 connection-id 写入，且用空 catch 隐藏失败。`a14ecd0a` 的聊天重构移除了该额外写入。上述为源码和历史回放定位，没有重启旧版本做实机回归。

### 当前非零退出处理

`crates/deepagent-ssh/src/service.rs` 中 `SshService::exec` 在 exit_code 非零时返回 `CommandFailed`，只携带 exit_code 和 stderr，stdout 没有进入成功返回值。需要让模型执行路径保留结构化输出，同时保持已有 `ssh_exec` 外部契约兼容。

### navop 的直接参考

- `借鉴/navop/crates/terminal_view/src/public_mcp.rs`：将实际终端的 `external_exec_handle`、输入、控制和 scroll proxy 注册到同一个具体终端资源。
- `借鉴/navop/crates/public_mcp/src/terminal_exec.rs`：区分 `ObservedOutput`、`ShellIntegrationExit`、`SubmittedOnly`、`TimedOut`，退出码可空。
- `借鉴/navop/crates/terminal_view/src/sidebar/mod.rs`：明确需要继承 cwd、虚拟环境、alias、函数和临时变量时使用当前 terminal_exec；Busy 时不能改用独立 ssh_exec 猜测环境。

只借鉴边界与语义，不复制其业务实现，不运行 GPUI。

## 正式接入约束

1. `RemoteView` 将当前具体 TerminalSession 引用交给远程运行绑定，包含连接代次。发送后冻结本轮目标。仅 `(聊天 session_id, connection_id)` 不能区分同服务器的多个可见终端。
2. 通过现有 `SshTerminalSessionBackend` 借用该终端。继续使用唯一 PTY actor、输出缓存及 cursor，界面和模型独立读取同一流；渲染工具事件不再执行命令。
3. 输入租约在 User/Runtime 之间受控交接，按既有权限策略授权；AI run 的访问绑定与 UI 终端原有 run 归属分别维护，不能篡改 run_id 或复用前端令牌绕过检查。
4. 已借用的用户终端不执行清空 PS1、PROMPT_COMMAND 或 HISTFILE 的初始化；这些操作会改变用户终端和既有 shell integration。利用现有命令生命周期事件，状态未知不报成功。
5. 用户接管、取消和超时后停止本轮输入。不能为恢复而直接销毁用户终端、自动重放命令或新建另一个 shell 后声称状态未变。AI 自建 shell 才可以按其所有权关闭并报告环境重置。
6. 每个终端串行写入，连接/会话映射只做短时查找；不能持有整个 HashMap 的互斥锁等待远程命令结束，阻塞其他连接。
7. cwd 首次由明确选择初始化；复用终端后以该终端实际目录为准。文件面板浏览目录不应隐式覆盖用户当前 shell 目录。
8. 上下文提供近期可见输出、目录、状态及按预算提供的 alias/函数名；需要时再查看具体定义。不要每轮重新探测或无界注入全部定义。只有真实绑定同一终端后，描述才可以写“与左侧终端环境相同”。
9. 交互输入使用已有受控 write/read 路径；带 `</dev/null` 的实验执行模式不能承诺支持 sudo 密码、top、REPL 等交互流程。

## 未验收部分

- 未编译或接入候选 Rust RemoteShell；没有正式 Rust/Tauri 行为修改。
- 未连接用户远程主机，未运行真实 conda 激活，未启动截图中的服务。
- 未通过真实 SSH + 当前 Tauri 界面 + 模型完成端到端验收，未宣称截图效果已经恢复。
- 本轮没有变更前端桥接契约或组件；没有执行完整 pnpm build、Rust workspace 编译或全量测试。

后续红灯入口应先验证当前终端绑定、同次执行只发生一次、双读者输出一致、run/connection/terminal 隔离和接管后的旧租约拒绝，再实现正式接入。
