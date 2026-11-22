# SSH 高级功能实现与验证（R069～R071）

日期：2026-11-20。范围：完整升级方案的 S09、S10、S14、S23、S24、S25。

## 功能入口与行为

| 项目 | 已接入的行为 | 边界 |
|---|---|---|
| S09 加入 Agent 身份 | 连接设置和侧栏编辑器提供私钥文件、口令、驻留秒数、指纹预览和明确授权；后端同时支持私钥正文 | 驻留时间为 1～86400 秒；指纹重新核验；已存在的身份保留原约束；拒绝 constrained add 时不退回无限驻留；不清除用户已有身份 |
| S10 Agent 转发 | 每连接独立开关与 provider；PTY 创建时先检查本机 Agent、请求并等待服务端确认；复用当前 SSH transport 的 Agent channel | 默认关闭，与登录认证独立；远端仅可查询身份、请求签名和 session-bind，不能增删或解锁身份；最后一个 PTY 关闭、断线、transport 换代后结束桥接 |
| S14 旧算法兼容及协商信息 | 每连接显式兼容 DSA、RSA/SHA1、SHA1 DH/KEX 和 MAC；工作台展示实际 KEX、主机密钥、cipher、双向 MAC | 现代算法优先，默认移除弱算法；私钥和 Agent 登录共同遵守兼容开关；不做失败后的自动降级；协商回调不保存 shared secret |
| S23 本地转发 | 工作台“SSH 转发与协商信息”面板创建、停止本地监听，复用 direct-tcpip channel；显示实际端口、状态、活动连接、累计字节和有界记录 | 默认回环地址、端口 0 自动分配；非回环须明确确认；端口冲突直接报错；转发任务保有连接资源租约 |
| S24 远程转发与 SOCKS | 远程 tcpip-forward/cancel，端口 0 回显实际分配；SOCKS5 CONNECT 支持 IPv4、IPv6、域名 | 域名交给远端解析；拒绝 UDP/BIND 和不支持的认证；远程回调只匹配已分配或正在发送的任务；停止失败的任务不会撤销其他监听 |
| S25 X11 | 本机 X server/Xauthority 探测；PTY 请求确认；每 transport 假 cookie；校验后替换成本机真实 cookie 并转发 | 仅本机 display；不可用和服务端拒绝明确报错；错误 cookie 不连接本机 X server；大小端 setup 均处理；最后一个 PTY 关闭后结束通道 |

保存配置不会打开监听或向 Agent 加入私钥。转发任务只属于当前 transport generation，不在重连时自动重放。每连接最多 64 份任务记录、32 条活动转发通道，每任务最多 32 条事件。

私钥与 Xauthority 读取上限为 1 MiB，Agent 帧上限为 256 KiB；私钥、口令、真实 X11 cookie 不进入返回 DTO、配置新增字段或新日志。

## 源码与跨层契约

- `crates/deepagent-ssh/src/advanced.rs`：默认策略与旧算法控制、协商投影。
- `agent.rs`、`extensions.rs`、`forwarding.rs`、`x11.rs`：身份加入及 transport 资源边界。
- `config.rs`、`service.rs`、`transport.rs`、`pty.rs`：持久化、generation、协议回调和 PTY 接入。
- `apps/desktop/src-tauri/src/lib.rs`、`apps/desktop/src/api.ts`：同步请求/返回契约和七个高级能力命令。
- `SshAdvancedFields.tsx`：两个既有编辑器共用；`SshForwardPanel.tsx`：既有远程工作台入口，保留终端标签挂载。

新增字段使用 serde 默认值；旧配置默认关闭高级选项，旧更新请求省略字段时保留原配置。前端同步四语言资源，敏感操作只使用桌面 IPC，浏览器环境不会伪造后端成功。

## 已取得的验证

- `tsc --noEmit --incremental false`：当前工作树和独立提交版本均通过。
- 前端相关专项：70 项通过；完整 `pnpm build` 的前置测试合计 582 项通过、0 失败，随后 Vite 打包因堆内存上限退出。
- SSH 专项：真实 `deepagent-ssh` 包的 lib、advanced_configuration、forwarding、protocol_extensions，69 项通过、0 失败。
- 当前工作树完整 SSH 包回归：406 项通过、0 失败、1 个需外部服务器的 PTY 用例忽略；不与上述专项重复相加。
- 从 HEAD 与本轮差量生成的独立提交版本：完整 SSH 回归 377 项通过、0 失败、1 个外部服务器 PTY 用例忽略；前端专项 70 项与类型检查通过。隔离版本排除了此前尚未提交的删除和 Terminal 等改动，因此与当前工作树的测试数不同，不能合并计数。
- 实际组件手动检查：使用真实组件和语言资源、隔离模拟 IPC，检查指纹授权、X11 不可用提示、转发启动/停止、非回环确认、SOCKS 表单及协商信息。此证据不等于原生 IPC 或外部 SSH 验收。
- 相关 Rust 文件 rustfmt 检查通过；Tauri 大文件仅解析成功，未将其整体重排，也未视为原生编译通过。独立拟提交源码副本的离线锁定 metadata 通过。

首次 Rust 编译发现 Agent 公钥比较的 `Cow<PublicKey>` 类型错误，已修正后取得上述通过结果；编译错误不计作行为回归 RED。

## R069 收尾时尚需补齐的验证

当前工作树 163 份和独立提交版本 159 份冻结 Rust 输入在测试后逐一复核无漂移。独立版本仅验证本轮差量及必要前置修正，不代表整个 workspace 已通过。

Vite 先后触及设定的 1024 MiB、2048 MiB Node 堆上限并退出，完整前端构建未通过；没有继续提高内存上限。桌面后端离线 metadata 因锁定 `async-trait 0.1.92` 在既有 vendor 中缺失而失败；没有修改锁文件绕过此问题。Tauri 原生编译、真实 OpenSSH/Pageant 新增身份及远端二次 SSH/Git、外部 X server/旧设备、三平台和性能验收尚未完成，六项不能标为整体验收完成。

## 资源与修改隔离

本轮源码位于 `D:\code\DeepAgent-Studio-worktrees\remote-transfer-notices`。Cargo home、target、TEMP、日志、审查副本均在 D 盘；复用 `r057-ssh-target`，单任务构建，禁用 incremental 和 debug symbols。启动仍要求可用虚拟内存至少 12 GiB、物理内存至少 4 GiB、D 盘空间至少 12 GiB；运行中低于 6 GiB 虚拟或 4 GiB 物理时只停止已核验的本轮进程子树。

既有 Terminal、安全删除、AppCore、模型等未提交修改保留。拟提交副本从 HEAD 与本轮基线差量生成，仅额外保留此前用户已授权的 AppCore russh 测试依赖 `0.55.0 → 0.65.2` 前置修正；尚未据此宣称整个工作树已验证。

证据：`D:\DeepAgent-Build\remote-upgrade\evidence\r069-ssh-six\`。

## R070：用户提供环境的真实测试（2026-11-20）

本轮使用用户授权的两台云服务器和本地 Docker 2222 端口。密码只通过测试进程环境或临时内存口令服务传递，私钥正文没有复制到测试文件。主机公钥由 Git 附带的 OpenSSH 10.6 扫描，单独固定在 D 盘测试目录；这是网络首次使用固定，不等于服务器控制台独立核验。用户原有 known_hosts 保持原位。

| 环境 | 已实际执行 | 结果与证据边界 |
|---|---|---|
| 密码云服务器 | OpenSSH 密码认证、最小远程命令、Python/SSH 工具探测 | 通过；独立客户端对照，尚非六项能力的项目验收 |
| 密钥云服务器 | OpenSSH PEM 密钥认证、最小远程命令 | 通过；独立客户端对照，尚非项目密钥认证验收 |
| 本地 Docker | OpenSSH 密码认证；复用上一轮已编译的 Rust `pty_shell` 测试程序，实际连接 2222、创建 PTY、输入与调整大小 | 两项均通过；Rust 测试 1 通过 / 0 失败。该旧测试的 marker 验证不能替代新增综合用例中 `stty size` 对实际行列数的检查 |
| 隔离 Agent / 旧算法 / X11 | 在现有 Docker 的独立临时目录准备真实 OpenSSH Agent、独立回环 sshd，以及独立解包的 Xvfb；`xdpyinfo` 对真实 X server 的认证对照通过 | 尚未通过项目完成三项验收；未安装或升级系统包，未重启主 sshd、启用 Windows Agent 服务或修改原 PEM 权限 |

新增 `crates/deepagent-ssh/tests/external_acceptance.rs` 提供四个显式忽略的真实环境入口：认证/PTY/三类转发与清理、Agent 身份/签名/转发/过期、旧算法默认拒绝与显式启用、X11 真实认证与 PTY 清理。连接配置使用内存存储；不记录 shell 输出；只有调用者明确注入环境参数时才执行。新测试已通过 rustfmt 和离线锁定 Cargo metadata 的目标发现，**尚未编译或运行，不计作通过**。

两轮各五分钟的构建预检均在等待既定资源门槛，尚未启动 Cargo 编译；可用虚拟内存持续低于 12 GiB。继续沿用单任务、无 incremental / debug symbols、D 盘既有 target / Cargo home / TEMP 的约束。为减少占用，已按进程创建身份仅停止本轮隔离 Agent、sshd、Xvfb 及传输桥。原生六项共同验收、Pageant、三平台和性能范围仍未完成，矩阵不因此改成通过。

本轮证据：`D:\DeepAgent-Build\remote-upgrade\evidence\r070-external-ssh\`。新测试尚未获得编译与执行结果，因此暂未提交。

## R071：真实 SSH 高级能力验证（2026-11-20）

资源恢复后，先等其它会话的 AppCore 编译结束，再按原 12/4/12 门槛编译新的 `external_acceptance` 目标。继续复用 D 盘 target、Cargo home、TEMP，单编译任务、关闭 incremental 和 debug symbols。原大数据容器已经停止；本轮没有重启它，而是用原镜像创建仅运行 SSH、映射回环 2222 端口的临时容器。

| 场景 | 通过的项目服务路径 | 证据边界 |
|---|---|---|
| 密码云服务器、PEM 云服务器、临时 Docker | 三个端点分别通过认证、实际协商信息、PTY 输出与 `stty` 实际 100×31、本地转发/停止、SOCKS5 IPv4/远端域名 CONNECT、远程端口 0 分配/字节往返/取消；原 exec 仍可用，断线关闭监听，重连后拒绝旧 generation | 三组真实外部用例通过；不是原生桌面 IPC 或长时性能验收 |
| 真实 OpenSSH Agent | 加入用户指定 PEM 对应身份、120 秒约束、重复加入保留既有约束、Agent 签名登录密钥云服务器；经密码云服务器的远端 OpenSSH，再次登录密钥云服务器；随后真实 Agent 自动变空 | Windows 标准命名管道透明桥接至临时容器的真实 OpenSSH Agent，未模拟 Agent 协议、未启用 Windows Agent 服务；不代表原生 Windows 服务或 Pageant 已验 |
| 真实 SHA1-only sshd | 默认策略拒绝；显式兼容后成功，实际协商 `diffie-hellman-group14-sha1`、`aes128-ctr`、双向 `hmac-sha1` | 独立回环 sshd；不是老旧硬件、DSA 或全部旧算法组合验收 |
| 真实 X11 | 远端 `xdpyinfo` 经项目 SSH X11 通道连接真实 Xvfb，并通过 MIT-MAGIC-COOKIE-1 认证；移除该会话生成的远端 xauth 条目后关闭 PTY/服务 | Xvfb 使用隔离解包的现成包和独立 cookie；不代表原生桌面可见图形应用或三平台 Xauthority 已验 |

首次综合测试在三个端点都通过认证，但 PTY 测试错误地要求尺寸输出前必须紧邻 CRLF；安全诊断确认预期尺寸已出现。Readline 可在输出前加入终端控制序列，且窗口调整异步发送；测试现只匹配结果并有界轮询实际尺寸。旧算法夹具首次进入交互认证，查明独立配置默认开启 keyboard-interactive；将其关闭，与主密码服务保持一致后通过。两者均为测试问题，没有据此修改产品实现。

测试使用内存配置存储，四个入口默认忽略，仅显式注入真实环境时执行。用户密码、PEM 正文不进入源码、日志、fixture 或命令参数；云服务器主机公钥仍为 R070 的网络首次使用固定，临时 Docker 公钥经 `docker exec` 独立读取后固定。二次 SSH 仅通过转发 Agent 签名，未向云服务器复制私钥。

六项已取得真实服务端核心路径证据，矩阵仍为“局部已验”。原生 Tauri IPC/界面、Windows OpenSSH 服务/Pageant、Unix 原生 Agent socket、实际图形应用、IPv6/旧设备组合、三平台和长时性能仍未验；R069 的 Vite 堆上限与原生依赖阻塞不因本轮外部测试而消失。

本轮证据：`D:\DeepAgent-Build\remote-upgrade\evidence\r071-external-ssh\`。本轮只新增可复用的外部测试并更新记录，产品源码保持原样；累计工作树中其它修改继续保留。
