# 远程终端改为直接复用输入输出长连接

日期：2026-12-02。替代 b567c1c6 中依赖 Shell 集成的共享执行设计。

## 根因与本轮选择

用户需要点击连接后已有的持久终端供人工和 AI 共同使用。上一轮把命令完成检测误设为共享终端的前提，在每个终端打开时自动注入 Bash/Zsh 集成。虽然没有另开 AI shell，但回显污染了终端和模型屏幕上下文；普通远程操作也被集成状态限制。

用户本轮明确选择持续读取输入输出。当前实现直接绑定已有 PTY，不自动注入任何初始化命令、结束标记、环境探测或 Shell 钩子，也不改成“第一次 AI 操作时再注入”。

证据参考：navop 的 terminal exec 明确区分 `ObservedOutput` 与 `ShellIntegrationExit`；既有 DeepAgent 终端后端已经支持有游标的独立输出读取、可写 stdin 和输入租约。读到了输出不等于获得命令退出状态。

## 当前执行链

1. 点击连接、打开终端和 AI 借用终端时，命令写入次数均为 0。
2. `bash` 工具把指定命令写进当前终端一次；已有 cwd、环境、alias、函数继续存在。
3. 返回有界的实际输出，`exit_code=null`、`completion=output_observed`、`process_may_be_running=true`。工具请求成功表示完成了输入/读取，不表示远端程序已经退出或成功。
4. `read_process(session_id="visible")` 从本轮同一个游标继续读取后续输出，不发送任何命令。
5. `write_stdin(session_id="visible", chars=...)` 发送明确的原始输入，支持回答交互式程序；Ctrl+C 只有明确输入时才发送。仍走现有权限和审批。
6. 每次读取最多等待 1 秒；已收到输出后可在 200ms 静默窗口后返回快照。窗口只控制本次读取的响应时间，不推断 shell 是否空闲或程序是否完成。之后可以继续读取。
7. 不自动重发命令、不自动清空用户输入、不因一次读取返回、超时或取消而关闭/重建终端。

租约、接管、跨运行旧令牌拒绝和原 UI run 归属继续复用原体系；借用结束时归还控制权。输出仍由 SSH 服务保存一份，UI 和 AI 使用独立游标读取。中文 UTF-8 尾部跨多次读取保留，超出输出预算的字节留在原历史中供继续读取，不增加另一套输出存储。

终端菜单原有的**用户主动启用** Shell 集成功能保留，用于需要目录/历史等增强功能的场景。远程连接和 AI 输入输出路径不依赖它。

## 修改边界

- `TerminalPlugin.tsx`：移除自动初始化、自动脚本生成器，以及 AI 绑定中的 nonce/集成就绪条件；普通输入立即可用。
- `RemoteTerminalBinding` 升为版本 2，不再携带 nonce；旧的临时绑定明确拒绝，不静默误解。该 DTO 不持久化，无数据库迁移。
- `BorrowedTerminal`：去掉 OSC 命令帧状态机，改为原始输入、有界读取、持续 cursor；终端仍非 AI 所有。
- `CommandExecutor` 新增默认关闭的持久终端能力标识及运行作用域 I/O 工具扩展。Box/Arc 转发该能力；普通本机/独立 SSH 执行器行为保持原样。
- AppCore 在现有工具注册表中注册该执行器提供的 `read_process` / `write_stdin`，不另建 registry。远程执行器限定当前连接。
- Bash 工具对持久终端返回明确的观察状态和句柄，不将未知退出码误报为命令失败，也不伪造 0。

## 验证

先新增浏览器断言，复现打开远程终端时已有 1 次未经任务触发的写入；另补原始 stream 测试，复现原借用器缺少持续 read。随后实现。

- 浏览器运行真实 React/xterm：打开终端 0 写入、AI 绑定 0 写入、同一终端、接管及多标签布局验收通过。夹具不再模拟初始化成功来解锁 AI。
- `cargo test -p deepagent-terminal --offline`：21 项通过，覆盖真实命令原样写入、后续 read 不重发命令、跨读取 UTF-8、输出预算截断与 EOF、取消、接管与租约作用域。
- `cargo test -p deepagent-builtins --lib bash_tool::tests --offline -j 2`：27 项通过，含未知退出码的观察语义及权限/取消回归。
- `cargo test -p deepagent-ssh --test borrowed_bash --offline -- --ignored --nocapture`，设置 `DA_TEST_BASH=E:/Git/bin/bash.exe`：真实 Bash + 生产 SSH 后端回环验收通过；不需要生成或传入集成脚本。
- 回环测试覆盖：用户提前设置目录、环境变量和 alias；AI 复用后读到对应输出；非零命令的 stdout/stderr 保留但不编造退出码；多次 read 取得延迟输出；远端 `read` 阻塞后通过 stdin 回复；同一终端保持存活。
- 前端定向聊天/控制器/API/交互测试 40 项通过。TypeScript 和 Tauri 编译检查通过。
- `cargo fmt --all -- --check` 通过；独立 `vite build` 通过。
- `cargo clippy -p deepagent-terminal --all-targets --offline -- -D warnings` 通过。
- `cargo test -p deepagent-app-core --lib remote_executor_tests --offline -j 2`：1 项通过，验证远程执行器缺失时明确拒绝本机回退。AppCore 测试编译仍有既有重复属性、未使用导入和链接器警告。
- 完整 `pnpm build` 已运行，但停在本轮未修改的 `check-hover-info.test.cjs` 两项断言（原生 title 与 Web 搜索开关 role），没有把独立打包通过等同于完整构建通过。
- `cargo test --workspace --offline -j 2` 已运行，因本轮未修改的 `computer_control_all_apps.rs` 在集成测试根层使用 `use super::*`，并缺少 `Fixture`、`CountingGate` 等类型而编译失败（9 项错误）；未宣称全量回归通过。

回环服务器只监听 127.0.0.1，使用临时凭据及临时 HOME；确认 PTY 请求后用管道桥接真实 Bash，模拟 CR 行规程，因此不等于远端真实 OS PTY + 模型联调。

没有操作用户远程服务器、没有安装远端服务，也没有更改个人 Shell 配置。旧运行中已注入的函数及旧屏幕内容不会靠改代码自动消失；使用新版并重新打开远程终端后才进入无自动注入的路径。
