# P7.1：多终端工作区与端口转发

日期：2026-11-30。入口：更多 → 远程连接 → 连接 → 终端。承接 R046 的真实 SSH 终端与 R048 文件操作。原 Tauri/React 和生产入口保留。

本批是 P7 的第一部分，不能表示旧 TerminalWorkspace 全部迁移。搜索、快捷命令、历史、高亮、广播、录制/回放、ZMODEM 与 Shell metadata 继续分批接入；本地目录终端、实时跟随 Shell cwd 和 P8 文件预览/辅助面板仍未完成。

## 对照与代码边界

已对照旧 `TerminalWorkspace.tsx`、`terminalLayout.ts`、`terminalPreferences.ts`、`terminalInputDispatch.ts`、`SshForwardPanel.tsx`、`RemoteSidebar.tsx` 和 Tauri forwarding commands。

- `features/terminal/layout.rs` 只负责布局树、标签身份、校验和序列化，不持有 Shell、输入租约或分隔条动画。
- `plugins/remote/terminals/` 按布局协调、动作、呈现、普通 Dialog 与测试分文件。一个标签保留一个 `Entity<LiveTerminal>`，标签移动、排序、切换和分栏拖动不会重建 Shell。
- `workbench.rs` 仅组合文件/终端视图和目录打开终端事件，删除旧单终端替换/重开/确认逻辑。独立终端工具栏与工作区菜单共用同一锁定/接管方法，不保留两套业务处理。
- `backend/terminal_layout.rs` 复用现有 DocumentStore 的 `native_ui_preferences_v1`，每个连接一个 `remote.terminal.layout:{connection_id}` 文档。没有新建会话或终端 store。
- `backend/forwarding.rs` 直接投影原 `SshService::{connection_details,list_forwards,start_forward,stop_forward}`；`plugins/remote/forwarding/` 负责表单和观察，没有第二套转发 registry。

## 终端交互

每栏顶部显示紧凑标签、`⋯` 菜单和新增按钮。R050 为每个标签增加独立 Arc × 按钮，使用类似可删除 Tag 的紧凑圆角矩形外观，保留活动态、标签拖放及原关闭确认；点击后台标签的 × 不先激活它。菜单使用已发布 Arc ContextMenu，仅把小按钮作为触发器，普通终端点击继续用于聚焦/选择。支持新增标签、上下左右分栏、标签拖放/排序、锁定/解锁、输入所有权失效时显式接管、结束后的重新打开，以及关闭确认。

最多 24 个标签、8 个分栏。R050 按用户要求允许关闭最后一个标签，保留空态和新建按钮，不自动新开 Shell；空布局作为同一版本文档中的空根节点校验/保存，再次新增使用当前工作台连接。关闭标签关闭其真实 Shell、释放原租约；空栏自动合并。其他标签保留原会话与回滚。文件目录的“在此打开终端”改为新增标签，保留原 Shell；仍使用原 SSH 目录终端请求和正确的目录引用。

分隔条唯一状态由现有 Arc Resizable 持有，横/纵向均复用同一组件。布局树只接收比例投影用于保存，不另写拖动或动画状态。恢复时比例校验范围沿旧版 15%～85%；当前 Arc 最小尺寸为 96px，极端拖动后的保存比例会收敛到该范围。

布局变化经过 500ms 合并并串行保存。文档不包含 backend session UUID、transport generation、租约 token、密码、进程或终端输出。读取校验版本、标签/节点一致性、重复项、深度/节点/标签数量、路径与 64KiB 上限；CAS 拒绝旧窗口迟到覆盖，冲突后需明确重新读取。

下次进入先打开一个新终端，菜单提供“恢复已保存布局”。恢复必须经过普通 Dialog 确认，先验证各连接当前 transport，再关闭现有终端并按保存布局创建新会话；不会自动认证/连接，也不恢复上次进程。连接校验失败保留现有会话；锁定时禁止恢复。

输入和仿真器查询回复始终通过各自 LiveTerminal 的原 Client/租约进入 `SshTerminalSessionBackend`，查询响应不随标签或未来广播串到其他终端。可见分栏只绘制活动标签；后台标签继续消费输出。隐藏页面保留会话并停止无效绘制，退场/连接更换关闭对应终端。关闭/恢复确认相对终端子页面居中，轻遮罩、无阴影，复用 Arc 进退场并恢复到存活标签的真实焦点；提示走 Notification。

## 转发侧栏

侧栏显示活动 transport 的密钥交换、主机密钥、加密、上下行 MAC、Agent/X11 启用状态。任务显示 local/remote/dynamic、实际监听端口/目标、状态、通道数、累计字节和事件，可显式停止。字节累计沿原服务在通道正常完成时结算，不宣称为逐字节实时统计。

完整表单包含类型、监听地址/端口、目标主机/端口和非回环显式勾选。监听地址必须是明确 IPv4/IPv6；监听端口可以为 0 由服务分配，目标端口必须为 1～65535；SOCKS5 不读取目标字段。修改监听地址清除非回环勾选，后端仍做原有校验。

观察沿旧版每 5 秒串行读取，启动/停止立即刷新；revision、mutation 和轮询 ticket 防止旧响应覆盖新结果或出现多组定时循环。收起侧栏（按钮或拖动）、离开页面和连接更换停止旧观察；隐藏不会停止用户已启动的转发，连接断开后的取消/清理由原 authenticated transport 负责。重新连接不自动重建转发。

## 验证与保留项

实际命令、通过数量、窗口验收与日志见迁移台账 R049。测试使用临时数据库、MemorySecretStore、随机回环端口 SSH/SFTP 服务器；夹具不执行 Shell、不读取用户凭据、不连接请求中的外部目标。

多终端测试覆盖真实控件拖放/分隔条、保留会话、输入与查询隔离、关闭取消/确认/焦点、结束后重开、显式恢复新身份、恢复失败保留旧会话与保存冲突恢复。转发使用真实 SSH direct-tcpip、forwarded-tcpip 和 SOCKS5 协议验证数据往返、停止、事件、代际拒绝和断开。共享夹具同时回归 P4/P5/P6。

实际外部 SSH、长时多终端大输出、不同服务器的转发策略、跨进程退出恢复、DPI/IME 和定量性能仍需专项环境；窗口验收不代替这些项目。本批没有引入新终端库或改变权限/沙箱边界。
