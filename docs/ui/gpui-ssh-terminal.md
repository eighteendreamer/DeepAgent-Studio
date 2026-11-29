# P4：单个原生 SSH 终端

日期：2026-11-30。承接 R044 的认证连接和 R045 的 Alacritty 显示内核。普通桌面入口保持渐进迁移，原 React/Tauri 保留。

## 页面与交互

- 进入“远程连接”仍使用共享选择器及配置。只有原后端确认连接并读回 transport generation 后，才打开工作台中的一个 SSH Shell。
- 顶部保留旧版“文件工作台 / 终端”的标签关系。当前文件区域明确显示待迁移；切换标签、收纳或拖动侧栏、离开后返回原页面，都保留同一个终端实体和会话。终端容器使用既有 Arc Resizable，周围操作使用已发布 SDK 的紧凑适配。
- 左侧展示本次 transport 的真实 KEX、主机密钥、cipher、上下行 MAC；没有硬编码协商结果，也未加入转发操作或加载蓝圈。
- 终端显示 Alacritty 网格；键盘、中文提交、Ctrl+C、特殊键及 resize 走原后端。退出、打开失败、断线、锁定、输入所有权失效和关闭有独立状态；关闭终端单独释放其 session，重新打开是用户显式操作。
- 锁定/解锁复用后端 session lock，本阶段使用“保留输出可见”的锁定模式。输入租约失效后停止输入，只有用户确认“接管输入”才调用原 takeover；不自动接管。输入框提交、取消、离开页面及关闭后清空，密码不写日志。
- Ctrl+V / Ctrl+Shift+V 与平台粘贴进入原版策略的 Rust 映射：多行、控制字符、高风险命令、超过 32K UTF-16 单元的文本先确认；原始粘贴超过 256 KiB 拒绝。Arc 普通弹窗在当前终端内容区居中、轻遮罩、无阴影，不使用 Alert。确认属于该会话实体，连接更换或关闭后不能发给新终端。

## 可信实现与本地边界

| 旧版 / 原服务 | 原生接入 |
| --- | --- |
| `SshTerminalSessionBackend::for_service` | `Extensions::terminals` 惰性单例，与连接管理共用同一个 `SshService` |
| `SqliteTerminalLeaseStore`、`execution_leases`、原 30 分钟 TTL | 同一存储和验证逻辑，每 60 秒显式 renew；未建立另一套租约或持久化表 |
| `TerminalSessionBackend::open/read/write/resize/close` | `backend/terminal` 的有界 UI 工作者，不实现 PTY 或 SSH 协议 |
| 先 subscribe 再补读、解析 ACK 后推进游标 | 原输出 readiness 与 `TerminalReadChunk`；原字节保留、截断重置、排空后 EOF |
| `terminalInputPolicy.ts` / `terminalInputDispatch.ts` | `features/terminal/policy` 映射检查，确认绑定当前 LiveTerminal；没有广播路径 |
| 原 `RemoteView` / `TerminalWorkspace` | `plugins/remote/workbench` 只组合标签和单终端；文件业务不混入终端文件 |

本地设计只负责当前 GPUI 与后端的显示、调度衔接：原服务没有本项目 View，因此需要 retained `LiveTerminal` 与有界请求/事件通道。Shell、trust、authentication、PTY、租约校验和终态数据仍由既有服务拥有；本地 CancellationToken 只停止视图工作者并调用原 scoped close，不按 connection ID 断开其他消费者。

输出通道容量为 2，每个数据批次等待仿真器解析 ACK 再读下一批；没有把网络字节无限排入 GPUI。UI 游标只在解析成功后推进。原后端读取时保存的 durable cursor 语义保持原样，本轮未改造成新的解析 ACK 存储。截断时重置解析状态并显示明确说明；EOF 冲刷 UTF-8 尾字节及同步更新缓冲。查询回复和用户输入是不同的视图事件，均写回所属 session；回复不弹粘贴确认、不广播，也不借此绕过锁/租约。

输入批次 64 KiB、排队总量 256 KiB、控制命令队列 64；整次粘贴先占用预算，再串行按 64 KiB 写入，避免超量时先写一半。bracketed paste 的包裹字节也占预算，因此到达 256 KiB 边界时可能因包裹开销被拒绝。尺寸变化保留最新值并按 80ms 合并。隐藏终端持续消费输出但不通知无效重绘，恢复显示时使用原屏幕状态；不靠重开 Shell 恢复布局。

打开前后都核对连接代际。若打开请求迟到，已关闭的视图不会发布会话；仍通过原后端关闭该迟到 session。连接更换时先禁用旧终端，旧数据和确认框没有新实体引用。应用退出先取消工作者并等待原 close；原 lease 已被其他消费者接管时，不强行绕过所有权关闭对方的 PTY，清理错误必须保留。

## 验证与后续

具体结果见迁移进度 R046。测试只使用 127.0.0.1 随机端口、生成的测试密钥、测试数据库/临时 known_hosts；协议服务器返回固定文本并记录请求，**不执行 OS Shell 命令**。真实 GPUI 集成使用库的 `allow_parking` 模式允许真实 Tokio/网络唤醒；固定网格测试继续使用确定性调度。另有默认忽略的本机窗口夹具，要求显式指定固定 `.tmp/gpui-terminal-r046/native` 目录，最多存活 8 分钟，不作为产品服务入口。

P4 不等于旧版终端工作台完整迁移。文件读写/传输、端口转发、多标签/多分栏、搜索、历史、录制/回放、ZMODEM、Shell 元数据、鼠标报告、Kitty 键盘和图片协议仍按 P5～P8 实施。当前颜色和等宽字体沿 R045 内核默认值，终端偏好/完整明暗主题投影未接；Windows 真实 IME 候选、外部 Unix/Windows 主机上的真实 Shell/TUI、长期大输出与网络断线性能、跨屏 DPI 仍需专项验收，不由本机协议夹具代表。
