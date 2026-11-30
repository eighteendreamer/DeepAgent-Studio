# 远程连接工作台：逐步复现方案

初稿日期：2026-11-29。R042完成源码调研与计划；后续实施状态见第10节与迁移进度R043～R048。

## 1. 本轮范围与结论

按用户六张截图和旧 React/Tauri 实现核对连接选择、新建、主机核验、终端和双栏文件工作台。继续保留旧前端入口；每阶段独立验证、记录已完成和未完成项，不用静态占位代表真实终端完成。

建议采用 **alacritty_terminal 0.26.0 仿真内核 + 当前 GPUI 的原生终端绘制 + 既有 TerminalSessionBackend**。周围按钮、表单、菜单、弹窗、标签和抽屉使用已发布 Arc SDK，侧栏及终端分栏沿用现有 Arc Resizable 适配。

R042阶段这是待 Windows 集成探针验证的技术选择；R045已新增固定版本的离线探针，具体实测与保留项见执行记录，不代表真实远程终端或端到端性能已验收。现成 GPUI 终端候选使用不同 GPUI 类型来源，不能直接混用 Entity/Window；目前没有找到能在本应用直接接入且完整覆盖旧版能力的更优成品。

## 2. 六张图对应的流程

| 顺序 | 页面 / 交互 | 复现要求 |
| --- | --- | --- |
| 图一 | 远程连接空页面 | 保留返回主窗口、可收纳左栏、选择连接入口；无连接时显示原空态 |
| 图二 | 选择连接弹窗 | 实际连接列表、选择、编辑、删除、主机信任，以及新建和 OpenSSH 导入 |
| 图三 | 新建连接弹窗 | 复用连接设置已有字段与认证能力；取消返回选择列表，保存成功继续连接 |
| 图四 | 首次连接的主机核验 | **发生在连接成功之前**；展示算法、指纹、目标/跳板角色、路由、有效期和核验复选框；拒绝、仅本次、保存并连接 |
| 图五 | 已连接的终端工作台 | 文件工作台/终端标签，真实 Shell 输出与输入；左侧协商信息和转发管理 |
| 图六 | 双栏文件工作台 | 默认左本地、右当前 SSH；端点选择、路径导航、收藏、筛选、排序、选择、双向复制和底部操作 |

用户本轮要求“进入远程连接就弹选择框”，优先于旧代码的手动打开行为：旧 RemoteSidebar 的 managerOpen 初值为 false。新实现应在无活动连接时每次页面激活打开一次，取消后不循环重开；返回仍存活的工作台时恢复原状态，不重复连接。

弹窗相对当前远程页面内容区居中，侧栏收纳后同步布局。使用现有 Arc 弹窗适配、轻遮罩和清晰边框，不加阴影；新建/导入替换选择框正文或切换弹窗层级，避免叠加多层遮罩。保留 Esc、Tab、焦点恢复、提交防重入和忙碌关闭规则。通知走 feedback，不使用 Alert/AlertDialog，不加原版没有的蓝色加载圈。

## 3. 已核对的旧实现与复用边界

下列源码路径均相对仓库根目录。

| 能力 | 旧 UI / 控制逻辑 | 新版应复用的可信实现 |
| --- | --- | --- |
| 选择、新建、导入、连接 | apps/desktop/src/components/remote/RemoteSidebar.tsx；SshConnectionFlow.ts | 原生 backend/connections 与 ext.ssh() 持有的 SshService；现有设置 connections 表单和挑战逻辑先提取公共部分 |
| 核验与认证 | SshHostKeyPrompt.tsx；SshConnectionFlow.ts | deepagent-ssh 的 begin/respond/cancel、挑战作用域/过期检查和凭据存储 |
| 工作台标签与连接生命周期 | RemoteView.tsx | 远程页面拥有当前连接及代际；切换标签保留子视图和会话，不重新启动 Shell |
| 终端 I/O 与租约 | terminalSessionController.ts；terminalInputPolicy.ts；terminalInputDispatch.ts | crates/deepagent-terminal/src/lib.rs 的 TerminalSessionBackend；SSH 与 AppCore 既有实现 |
| 本地 / SSH 文件列表 | FileWorkspace.tsx；fileWorkspaceApi.ts | crates/deepagent-app-core/src/file_workspace.rs 的 FileEndpoint/list_endpoint |
| 操作预览与提交 | FileOperationDialog.tsx；fileWorkspaceApi.ts | file_operations.rs、file_transfer_service.rs 的既有执行与 TransferCoordinator |
| 传输任务及冲突处理 | remoteTransfersApi.ts；RemoteTransfersPanel.tsx | 既有 remote_transfers_v1、watch revision、取消树与冲突响应 |
| 属性、权限与外部编辑 | RemoteFileProperties.tsx；ExternalEditorPanel.tsx | 既有 lstat/realpath、chmod 预览确认、external_editor.rs |
| 端口转发 / 协商信息 | SshForwardPanel.tsx | 原 SSH 转发任务、事件、请求校验与连接协商结果 |

旧 UI 省略路径前缀的文件主要位于 apps/desktop/src/components/remote/ 和 terminal/；terminalSessionController.ts 位于 components/plugins/，fileWorkspaceApi.ts 与 remoteTransfersApi.ts 位于 apps/desktop/src/。实际迁移时再次读取对应调用链和测试，不把本表当 API 签名。

R042调研时原生 plugins/remote 只有分栏、侧栏和空态，connection_dialog.rs 的新建/导入仍不可用，on_activate 尚未接入。此项基线已由R043/R044的公共选择器和真实连接流程替代；终端及文件工作台仍分阶段迁移。

R042时设置 connections/flow.rs 把连接成功继续为 `echo ok` 测试，表单也绑定 ConnectionsPage 的 WeakEntity。R043/R044已提取中立公共能力，共享“连接资料与挑战”，保留各调用方自己的“成功后做什么”；Remote成功只核对活动transport，设置页显式测试才继续执行 `echo ok`。

R042时原生 Services 只有 SSH 单例。R046已按旧 Tauri 装配惰性单例SshTerminalSessionBackend与原SqliteTerminalLeaseStore；R048继续接入同一原TransferCoordinator与ExternalEditorService。每个服务只装配一份，不能每个面板或 render 创建一份。

## 4. 终端库调研

以下版本为本次官方包清单/上游源码查证结果，不是最终 Cargo.lock 承诺。网页搜索服务返回 503 后，改用 crates.io API、官方源码与发布包核对；没有执行下载包中的代码。

| 候选 | 查证结果 | 判断 |
| --- | --- | --- |
| [alacritty_terminal 0.26.0](https://crates.io/crates/alacritty_terminal) | Apache-2.0；Rust 1.85；提供仿真、网格、选择、搜索、回滚、交替屏、damage/resize 和事件；不提供本应用的 GPUI View | **首选内核**，只使用仿真路径，继续使用原 PTY/SSH 后端 |
| [gpui-terminal 0.1.0](https://github.com/zortax/gpui-terminal) | MIT OR Apache-2.0；依赖 gpui 0.2.2、Alacritty 0.25.1；README 明确缺少鼠标选择和回滚导航 | 不足以直接替换旧终端，可参考 I/O 和绘制边界 |
| [bezel-terminal 0.2.34](https://crates.io/crates/bezel-terminal/0.2.34) | MIT；Rust 1.90；Alacritty 0.26；提供字节到网格、选择、回滚、键鼠和媒体协议模块，但依赖 bezel-gpui 0.3.34、bezel-theme/ui | 优先评估其 MIT renderer 的适配成本；不能直接引入另一套 GPUI 运行时 |
| [WezTerm term](https://github.com/wezterm/wezterm/tree/main/term) | MIT；独立仿真模块包含丰富终端协议；未查到可直接采用的 wezterm-term crates.io 包；termwiz 不是完整等价替代 | 保留备选，当前不为它扩大依赖和适配范围 |
| [vt100 0.18.1](https://crates.io/crates/vt100) | MIT；Rust 1.85；解析与屏幕模型 | 可用于简单场景，但未证明覆盖本项目完整终端需求，不作为主选 |

当前 Kit 0.11.0 使用 gpui-pre 0.3.14；gpui、gpui-pre、bezel-gpui 不是改依赖别名就能互通的类型。Bezel 最新版本比旧研究文档记录的 0.1.11 功能更完整，本方案更新此项判断；正式适配前仍需 Windows、IME、依赖和许可验证。

[Zed 的 terminal](https://github.com/zed-industries/zed/blob/main/crates/terminal/Cargo.toml) 与 [terminal_view](https://github.com/zed-industries/zed/blob/main/crates/terminal_view/Cargo.toml) 证明 Alacritty 与 GPUI 可采用分层设计，但这两部分标为 GPL-3.0-or-later 且依赖其工作区；只参考架构，不整段复制成产品代码。

Alacritty 的依据：[0.26.0 API](https://docs.rs/alacritty_terminal/0.26.0/alacritty_terminal/)、[Term](https://docs.rs/alacritty_terminal/0.26.0/alacritty_terminal/term/struct.Term.html)、[对应 v0.17.0 包清单](https://github.com/alacritty/alacritty/blob/v0.17.0/alacritty_terminal/Cargo.toml)、[终端事件](https://github.com/alacritty/alacritty/blob/v0.17.0/alacritty_terminal/src/event.rs)。Bezel 依赖依据：[0.2.34 发布清单](https://docs.rs/crate/bezel-terminal/0.2.34/source/Cargo.toml)。

## 5. 终端接入边界（本地设计，待探针验证）

```text
现有 TerminalSessionBackend 的原始字节 / cursor
  → 字节协议边界（含后续 ZMODEM）
  → alacritty_terminal 仿真状态
  → 可见网格 / 选区 / 光标 / damage
  → 当前 GPUI 原生 Element 绘制

键盘 / IME / 粘贴 / 鼠标 / 仿真器查询响应
  → 原输入策略 + 原会话身份 / 输入租约校验
  → 原 TerminalSessionBackend.write
```

- 不采用 Alacritty 自带 PTY/event loop，不启动第二个 ssh 进程，不新建终端服务或输入所有权系统。
- 按原 controller 先订阅再补读；仿真器处理成功后推进 cursor，保留 truncated/gap 和排空后 EOF 语义；不能先转成有损 UTF-8 文本。
- 会话/连接代际校验、续租、锁定、显式接管、释放和取消保持原规则；拒绝迟到输出、旧连接回调和过期输入。
- PtyWrite、颜色和尺寸查询等回复回到原会话，不能随用户输入广播；剪贴板读写、URL 打开沿用原权限及用户交互，不因 emulator 支持就自动授权。
- 保留原多行/危险/控制字符/超大粘贴确认和 bracketed paste；恢复键盘模式、Ctrl+C、功能键、鼠标协议、选区与链接操作。
- 文本/背景按可见行合批绘制，避免每个 cell 建 Entity；网络/文件 I/O 离开 UI 线程。解析批次与队列有界，隐藏终端继续消费输出但避免无效重绘。

采用此本地边界是因为仿真库不提供与本应用兼容的 View，而现有后端已承担安全、生命周期与恢复。通过固定字节夹具、租约/回放测试和实际原生窗口验证边界，不通过另起运行链规避问题。

## 6. 分阶段执行与验收

每阶段只完成对应范围，验收后再扩展；下列为阶段划分，实际执行状态见第10节。

### P0：提取公共连接能力

- 把设置页的可复用字段、导入和挑战交互收敛到中立 feature，设置页与 Remote 各自持有页面状态和成功续接。
- 保留 settings 的测试连接流程，Remote 的成功结果进入工作台；共用原 SshService、凭据与信任存储。
- 验收：既有设置 CRUD/导入/信任/失败保留草稿回归通过；无页面互相引用，无重复服务或新存储。

### P1：进入页面与选择连接（图一、图二）

- 接入页面激活、真实列表、空态/错误重试、选择、新建/导入入口及原记录菜单。
- 无连接时自动打开一次；取消回空页，手动仍可打开；现存工作台回来不重连。
- 验收：展开/收纳侧栏、子页面居中、焦点/Esc/键盘、取消无重开循环、记录更新一致；此阶段尚不宣称终端可用。

### P2：新建、导入、核验与认证闭环（图三、图四）

- 新建成功继续连接，取消新建/导入返回列表；编辑保存遵循原版，不自动制造第二个连接尝试。
- 沿原 begin/respond/cancel 处理主机核验、密钥口令、交互式认证和跳板；核验勾选、过期与可保存状态以后端为准。
- 状态明确为选择中/连接中/待核验/待认证/已连接/失败/已断开；以 attempt id 与 transport generation 隔离迟到结果。
- 验收：仅本次、保存、拒绝、取消、过期、切换连接和失败重试均有真实状态；后端确认连接成功前不打开终端。

### P3：原生终端离线探针

- 先用固定字节比较 Alacritty 原生绘制与 Bezel renderer 适配成本，再锁定最小依赖；不整体切换 GPUI 框架。
- 覆盖跨块 UTF-8/ANSI、中文宽字符、emoji、颜色、光标、块字符/二维码、回滚、选区、交替屏、resize/reflow、IME 和 DPI。
- 验收：当前正常 GPUI 工作区实际编译/链接并打开测试窗口；查询响应、输入编码和渲染正确；记录缺口与性能。未通过前不进入真实 Shell 集成。

### P4：单个真实 SSH 终端（图五主区域）

- 将现有 SSH TerminalSessionBackend 接到通过 P3 的视图，形成真实输入、输出、resize、续租/锁定、断开/关闭闭环。
- 文件/终端标签切换保留会话；左栏显示真实协商信息。转发控制和多终端仍按 P7 单独完成，不假装可用。
- 验收：受控测试主机上的 Shell、中文、持续输出、交互式 TUI、Ctrl+C、终止/断线；回放 gap/EOF/旧租约/迟到数据；默认自动化测试不依赖真实凭据。

### P5：双栏只读文件工作台（图六布局）

- 一个 FilePanel 复用两次，默认左本地右 SSH；两侧独立端点、路径历史、收藏、筛选、排序、滚动和选择。
- 复现顶部端点搜索/选择、返回/前进/上级/路径输入/刷新/收藏、文件筛选和排序、文件图标/大小/勾选、底部计数与复制名称/路径。
- 文件夹进入、在此打开终端、跟随终端 cwd 按端点/会话身份关联；切换目录的迟到响应不能覆盖新路径。
- 验收：实际本地和 SSH 列表、无权限/无路径/断线状态、中文和长文件名、两侧独立交互；暂未接入的修改操作不伪装成功。

### P6：文件操作与传输闭环

- 中间左右复制、上传/下载、目录与覆盖冲突、跨 SSH relay/scp/rsync、传输列表、进度、取消/重试与清理。
- 属性/lstat、显式 realpath、chmod 预览确认、安全解压、外部编辑与回传/恢复；通过原 preview → submit 及同一个 TransferCoordinator 执行。
- 保留 generation/fingerprint 校验、批次限制、符号链接规则和部分提交结果。旧版本地到本地不支持的路径明确呈现，不暗中扩为新复制执行器。
- 验收：临时测试目录和受控 SSH 上验证冲突、失败、取消、恢复；外部编辑不丢本地恢复文件；测试不得写正式项目目录。

### P7：终端高级功能与转发侧栏

- 逐项迁移终端标签/分栏、布局恢复、搜索、快捷命令、历史、高亮、广播、锁、录制/回放、ZMODEM 和 Shell 元数据。
- 端口转发单独复现 local/remote/dynamic、监听/目标、非回环显式选择、启动/停止和任务事件；不因前端替换改开放端口规则。
- 验收：多标签/分栏互不串输出，查询回复不广播，关闭释放正确；录制/回放只读、ZMODEM 字节/确认/取消完整，转发任务对接真实服务。
- 此阶段按功能继续拆小交付；单终端可用不能标注旧 TerminalWorkspace 全部完成。

### P8：预览、辅助面板与完整验收

- 文件预览标签（文本/高亮/截断、二进制预览）、外部编辑面板呈现和浮动助手按旧版逐项核对。
- 浮动助手复用 ChatService/运行事件；旧版直接写 PTY 的路径需映射到当前租约输入链，不复制绕过输入所有权的调用。主聊天尚未迁移的部分单独记录。
- 验收：完整六图流程、明暗主题、窄窗、侧栏收纳、焦点/键盘、IME、多 DPI、重返页面、断线恢复与退出；旧前端保留，生产切换另行安排。

## 7. UI 与代码组织

这是按真实复用需求提出的本地目录设计，实施时逐个创建，不预建整套空架构：

```text
src/features/ssh_connection/   公共表单、导入、信任/认证挑战交互
src/features/terminal/         会话控制、输入策略适配、仿真、原生绘制
src/plugins/remote/
  view.rs / lifecycle.rs      远程页面组合与激活/退出
  picker/                     连接选择弹窗与列表
  sidebar/                    连接信息、收纳和转发呈现
  workbench/                  当前连接与文件/终端/预览标签
  terminal/                   本页面终端工作区和布局
  files/                      双栏组合、公共 FilePanel、操作弹窗和任务呈现
src/backend/                  既有 Services 的终端/文件服务适配
```

一个页面文件不实现另一个页面业务；View、异步状态和终端绘制分开。settings/connections 与 remote 只引用中立 feature，不相互导入；Host 保持窗口/路由/插件插槽职责，不承担远程业务。

| 区域 | UI 组件与约束 |
| --- | --- |
| 按钮、表单、端点选择、复选框 | 已发布 Arc Button/Input/Select/Checkbox，保留项目紧凑矩形适配与动效；下拉搜索按原版行为 |
| 弹窗、菜单、标签、折叠 | Arc 组件及现有局部适配，保持原样式、焦点和键盘交互，不沿用展示站大椭圆按钮 |
| 外部编辑 / 辅助抽屉 | 存在抽屉交互时复用 Arc Drawer，大小与内容以旧 UI 为准 |
| 左侧栏、文件双栏、终端分栏 | 现有 Arc Resizable，保留拖动/收纳动画与默认收纳约定 |
| 文件行 | Arc 控件配合虚拟列表；只渲染可见行，不为万条数据创建常驻控件 |
| Shell 区域 | 专用 GPUI TerminalElement；普通 Textarea/Label 无法替代 VT 终端 |

## 8. 性能与回归准入

- 目标而非已测结论：60Hz 环境下本地按键到下一次呈现 p95 ≤ 32ms；远端网络延迟单独记录。列表筛选、侧栏拖动、终端 resize 需量化 UI 帧时间、积压和内存，不能只写“很流畅”。
- 覆盖连续大输出、有界回滚、多个隐藏终端、10,000 项文件目录。当前 list_endpoint 已有 10,000 项上限，虚拟化不等于解除后端限制；超限需明确反馈。
- 保持原预算：终端最多 24 标签、布局最多 8 个可见分栏；输入批次 64KiB/队列 256KiB；录制单份 16MiB/100k events、共享 64MiB；ZMODEM 16 文件/32MiB、接收共享 32MiB；历史默认关闭/最多 500 条。实施时核对当前常量及消费方，不在新 UI 另写冲突数值。
- 单元/契约测试验证状态转移、过期/取消/迟到、字节分块、cursor/gap/EOF、输入身份和文件操作预览提交。GPUI 控件测试验证真实布局、键鼠、焦点与子页面居中；截图及实际窗口验证不能由源码字符串断言替代。
- 每阶段运行对应格式检查、相关测试和当前正常工作区实际构建；共享 Rust 行为改变时扩大到相关 crate/workspace 验证。源码快照使用自己的 target，不能污染正常应用构建缓存。
- 真实远端专项使用明确指定的测试主机、凭据与临时目录，单独记录实际环境；普通测试使用夹具，不自行访问正式主机或启动正式 PTY。

## 9. 进度记录与首个交付

每次更新 gpui-migration-progress.md，逐项写清：图几/页面区域、已接入接口、可交互功能、未完成项、测试命令与结果、实际窗口验收、生产入口/回退状态。阶段完成后才勾选，不能用“框架搭完”代替功能完成。

**第一步执行 P0，紧接 P1：提取并验证公共连接表单/挑战边界，把远程页的占位选择弹窗换成真实连接选择器。** 第一份用户可见交付是进入页面弹出真实选择框、新建/导入入口可用、取消/返回/收纳正确；终端绘制和文件操作仍明确待后续阶段。

R042调研阶段只完成方案文档，未新增终端依赖或运行终端探针、真实性能测试；后续实现单独记录，不把此前连接设置验收当作远程工作台验收。

## 10. 执行记录

**当前状态（2026-11-30）：按用户要求，前端迁移暂停于远程连接界面。** 最后完成 R050（文件右键菜单与可关闭终端标签，代码提交 `752d497c`）；P7 剩余高级终端能力、P5 本地终端/实时 cwd 和 P8 仍保留。等待用户恢复指令后再续接，不将暂停记为全部完成；最新交互与验证见迁移台账 R050。

- R042（2026-11-29）：完成上述研究与计划，未修改产品代码。
- R043（2026-11-29）：执行P0/P1，连接设置与Remote复用公共features/ssh_connections及原配置；远程接通自动选择弹窗、列表、新建/编辑、OpenSSH导入、主机信任、二次确认删除和取消/焦点恢复。选择只保存配置选择状态；真实连接续接、创建后自动连接、终端与文件工作台仍待P2及后续阶段。具体实测与边界见迁移进度R043。
- R044（2026-11-29）：执行P2，选择/首次保存继续原SSH连接流程，接主机核验、私钥口令/交互式认证、过期/取消/失败重试、迟到隔离与transport确认。R043“只选择配置”的阶段限制由本次替代；终端/文件工作台仍待P3以后，详细验证与边界见迁移进度R044。
- R045（2026-11-29）：执行P3，新增Alacritty 0.26.0与当前GPUI的独立离线网格/输入探针；第三步的实现、验证与保留项见迁移进度R045及gpui-terminal-probe.md。P4真实会话/PTY和P5双栏文件工作台仍待后续接入。
- R046（2026-11-30）：执行P4，接通共享SSH终端后端、单终端工作台、输入/输出/resize/租约/锁定/接管/关闭和会话内粘贴确认；真实协议夹具与窗口验收、保留项见迁移进度R046和gpui-ssh-terminal.md。P5双栏文件与P7多终端/转发等继续独立实施。
- R047（2026-11-30）：执行 P5 双栏只读文件核心，接入原本地/SSH 列表、独立端点/路径历史/收藏/筛选/排序/选择/复制信息、可见行虚拟化、Arc 分栏，以及确认后的 SSH 目录终端。P5 的本地终端入口与实时跟随 Shell cwd 仍有缺口，不能视为旧版文件工作台全部完成；P6 文件修改/传输、P7 多终端与 metadata、P8 预览继续按阶段实施。细节见 gpui-file-workspace.md 与迁移台账 R047。
- R048（2026-11-30）：执行 P6，接入原持久传输队列和外部编辑服务，补齐左右复制、上传下载、冲突决策、进度/取消/重试/清理、属性与权限、安全解压和编辑回传/恢复。UI 按职责拆分，普通 Arc 弹窗在文件内容区居中，任务默认收起；旧前端保留。验证与外部专项边界见 gpui-file-operations.md 与迁移台账 R048；P5 保留项、P7/P8 继续分步实施。
- R049（2026-11-30）：执行 P7.1，多终端标签/四向分栏、拖放/排序、关闭确认、结束后重开、显式布局恢复与真实 local/remote/dynamic 转发侧栏。文件目录终端新增标签并保留原 Shell；复用原终端后端/租约与转发服务，Arc 唯一持有分隔条动效状态。实现边界见 gpui-terminal-workspace.md，验证以迁移台账 R049 为准。P7 的搜索/快捷命令/历史/高亮/广播/录制回放/ZMODEM/metadata 尚未迁移；P5 保留项和 P8 继续单独推进。
