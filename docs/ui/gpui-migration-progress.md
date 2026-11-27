# GPUI 页面与功能迁移台账

更新：2026-11-27。方案见 [gpui-migration-plan.md](gpui-migration-plan.md)。

## 状态口径

- **待迁移**：现有功能仍由 React/Tauri 提供。
- **实现中**：已有部分原生源码，尚不能据此称为迁移完成。
- **预览已验证**：新入口对应功能通过列明的检查；默认入口仍保留旧实现。
- **已切换**：正式入口已转到 GPUI，旧入口可回退。
- **整页完成**：全部功能已切换并通过稳定期；删除旧代码另记。
- **专项调研**：仅完成候选库与边界研究，未迁移生产功能。

当前正式切换页面：**0**。旧前端删除：**0**。关于页只推进下表明确列出的功能。

## 功能级台账（持续追加，不用页面名称掩盖缺项）

| ID | 页面 / 功能 | 旧入口 | GPUI 位置 | 状态 | 尚未替换 / 验收 | 正式入口 |
| --- | --- | --- | --- | --- | --- | --- |
| P1-H01 | 原生窗口和页面插件插槽 | `App.tsx` | `apps/desktop-gpui/src/main.rs`、`host.rs`、`plugins/mod.rs` | 预览已验证 | 独立窗口打开/关闭通过；目前只有一个插件，多页面切换、页面跨切换保活与正式路由尚未验收 | 旧应用 |
| P1-H02 | 提示反馈 | `components/message.tsx` | `src/feedback.rs` | 预览已验证 | 成功 Notification 实际显示通过；其他反馈类别按后续真实需求扩展 | 旧应用 |
| P1-H03 | 默认浅/深色主题基础 | `theme/themePresets.ts` | `src/theme.rs` | 预览已验证（基础） | Windows 无衬线基准、浅深色切换测试通过；用户主题/字体选择/透明度、DPI 均未迁移 | 旧应用 |
| A01 | 关于：名称、版本、项目描述 | `settings/AboutSettings.tsx` | `src/plugins/about/view.rs`、`text.rs`、`build.rs` | 预览已验证（部分） | 中文原生展示、窄窗测试通过；描述/简介使用 Kit 可选择文本，原生拖选项目描述后 Ctrl+C 与旧文案比对通过；不等于整页完成 | 旧页面 |
| A02 | 关于：技术栈展示 | 同上 | `src/plugins/about/view.rs`、`assets.rs` | 预览已验证 | 对齐图标/双列/分区间距，展示原生预览的四项栈；旧页六项含 Tauri/React/Vite，不复制成原生依赖声明；没有接入运行时 | 旧页面 |
| A03 | 关于：复制项目地址 | 同上 GitHub 入口；原页没有此独立复制按钮 | `src/plugins/about/view.rs` → `host/actions.rs` | 预览已验证 | 真实点击、系统剪贴板地址比对和 Notification 通过；属于首批交互探针 | 旧页面 |
| A04 | 关于：打开 GitHub 项目 | 同上 `openExternalUrl` | `src/plugins/about/view.rs` → `host/actions.rs` | 实现中（回调已测） | 控件测试验证固定 HTTPS 目标，底部项目链接恢复；真实点击曾出现目标仓库浏览器标题，最终地址因 Computer Use URL 校验阻止而未验收 | 旧页面 |
| A05 | 关于：开发者介绍、头像、仓库 | 同上 `DeveloperBlock` | `src/plugins/about/developer_card.rs`、`model.rs`、`assets.rs` | 预览已验证（部分） | 两位资料从旧 locale 取值、头像和代码/外链图标原生显示，两个固定仓库目标测试通过；外部导航/完整像素对比仍待验收 | 旧页面 |
| A06 | 关于：联系对话框与逐字段复制 | 同上 `ContactDialog`、`CopyContactField` | `src/plugins/about/contact_dialog.rs`、`contact_field.rs` | 预览已验证（部分） | 两人各四字段复制、1.2 秒状态复位、重复复制重新计时、关闭释放状态、Escape/焦点恢复通过测试；原生复制与系统剪贴板比对通过。新增复制失败 Notification 有实现，系统失败分支尚未注入验收 | 旧页面 |
| A07 | 关于：支持对话框和二维码 | 同上 `SupportDialog` | `src/plugins/about/support_dialog.rs`、`assets.rs` | 预览已验证（部分） | 原始四张二维码嵌入、两人弹窗/图像控件/关闭与焦点测试通过；原生窗口人工核对与剩余差异见 R002；跨 DPI/极小窗口仍待验收 | 旧页面 |
| A08 | 关于：国际化、窄窗口、深色 | locales、theme、SettingsView | `model.rs`、`view.rs`、`theme.rs` | 预览已验证（部分） | 13 个旧 locale 源复用，中英文 about 文案及其他语言中文回退；窄窗卡片堆叠、菜单切英文和浅深色测试通过。生产语言/主题配置读取、其他 DPI/IME/字体未接入 | 旧页面 |
| A09 | 关于：动效、键盘与视觉精确验收 | `GlobalModal`、旧样式 | Kit Dialog / TextView / Button | 实现中 | Kit 中心 FadeSlide 与旧按钮中心缩放不等价，时长/缓动/关闭过渡未对齐；hover/pressed/tooltip、Tab/Enter、DPI 逐项验收尚未全部完成；不能标整页完成 | 旧页面 |
| T01 | 终端：VT 仿真和显示 | `plugins/TerminalPlugin.tsx`（xterm） | — | 专项调研 | alacritty_terminal、gpui-terminal、bezel-terminal 候选；尚无原生终端 | xterm |
| T02 | 终端：IME、键鼠、选择、搜索、链接 | xterm 及 terminal 子目录 | — | 待迁移 | 中文/emoji、鼠标模式、bracketed paste 和查询响应 | xterm |
| T03 | 终端：会话订阅、重连、resize、锁和租约 | controller、deepagent-terminal、AppCore | — | 待迁移 | 复用原 backend；不得另起第二套 PTY | 旧工作台 |
| T04 | 终端：分屏/标签/广播/快捷命令/历史 | `TerminalWorkspace.tsx` 等 | — | 待迁移 | 每项逐条补齐，不因能显示 ANSI 就标终端完成 | 旧工作台 |
| T05 | 终端：录制/回放/高亮/ZMODEM/Shell integration | terminal 子目录 | — | 待迁移 | 字节顺序、预算、只读回放、秘密信息边界 | 旧工作台 |
| C01 | 画布：平移/缩放/坐标/网格/小地图 | `canvas/CanvasApp.tsx` | — | 专项调研 | gpui-flow/FerrumFlow 等候选的 Kit 兼容性和输入集成尚未验证 | React Flow |
| C02 | 画布：节点/端口/边/框选/拖动/吸附 | CanvasApp、WorkflowNodeShell、WorkflowEdge | — | 待迁移 | 各交互逐项迁移，保留节点 ID 和连线语义 | React Flow |
| C03 | 画布：撤销/重做/复制/片段/导入导出 | workflow store/utils | — | 待迁移 | 文档格式、视口和操作历史边界 | 旧画布 |
| C04 | 画布：创作/专业参数编辑、媒体和绘制 | workflow components/nodes | — | 待迁移 | 表单、文本编辑、图片/视频/裁剪/绘制/扩图 | 旧画布 |
| C05 | 画布：运行/流式状态/审批/取消 | `workflowExecutor.ts` → `start_workflow` | — | 待迁移 | 继续现有 runtime 工作流链 | 旧画布 |
| C06 | 画布：持久化/恢复/冲突处理 | workflowPersistence → canvas commands | — | 待迁移 | 失败不覆盖、revision、重启、旧格式兼容 | 旧画布 |

## 页面目录（全部保留旧入口）

| 页面族 | 已盘点入口 | 当前状态 / 仍由旧前端提供 |
| --- | --- | --- |
| 开始 / 聊天 | StartView、ChatView、Composer、chat-timeline | 全部待迁移：项目/环境、输入/附件、消息/工具/审批/取消/replay |
| 技能 / 插件 | SkillsView、PluginsViewReal | 全部待迁移：发现、详情、安装/启用、配置和生命周期 |
| 自动化 / 知识库 | AutomationView、KnowledgeView、KnowledgeGraph | 全部待迁移：增删改查、运行、图谱、检索 |
| 远程 / 文件 / Git | remote、FilesPlugin、FilePreviewPlugin、git | 全部待迁移：SSH 信任、连接、传输、预览、diff 等 |
| 设置：基础 | General、Personalize、Appearance、Shortcuts、About | About 部分实现中；其余及 About 缺项见功能台账 |
| 设置：运行与开发 | Models、Env、MCP、Hooks、Config、Computer、Browser、RuntimeResource、Git、Worktree | 全部待迁移；实际分类 ID 以 settingsCategories.ts 为准 |
| 设置：其他 | Usage、Archive、Connections、Pet、ProjectMapDebug | 全部待迁移 |
| 工作台插件 | Browser、Recording、SideChat、ProjectMap、FilePreview | 全部待迁移，页面与插件内容分别验收 |
| 无限画布 | CanvasApp、workflow | 仅专项调研，生产区域未替换 |
| 终端工作台 | TerminalPlugin、TerminalWorkspace | 仅专项调研，生产区域未替换 |
| 系统壳与窗口 | 标题栏、侧栏、导航、引导、启动屏、Pet、Canvas 窗口 | 原生预览仅有独立窗口，以上生产功能全部待迁移 |
| 复杂媒体 / 文档预览 | 视频编辑器、文件/Office/PDF、画布媒体 | 全部待迁移，浏览器依赖需单独适配 |

## 执行记录

### R001 — 2026-11-27：建档与首批原生源码

- 工作基线：`main`，工作区原有 `.workbuddy/` 和 `公告.txt` 未追踪，保留不动。
- 核查：AGENTS、workspace Cargo、toolchain/rustfmt、desktop package scripts、CI、关于页/主题/页面入口、terminal 协议和 Canvas/workflow 生产链。
- 调研：GPUI Kit 0.11.0 发布源码；终端、画布候选库见专项文档。
- 建立独立 `apps/desktop-gpui`，首批仅关于页的一部分，不接入模型、生产配置、数据库、PTY 或工作流。
- 产品版本和中文简介从原 desktop package/locales 构建读取；旧源码不修改。
- 安装 gpui-shell 的早期尝试未得到成功结果，不能记为已安装；最终采用原生 Rust Host，不依赖该命令。

#### 实际验证

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 通过。首次发现字体样式扩展 trait 未导入，按 0.11.0 源码补导入后通过，没有修改上游依赖 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 1/1 通过。实际挂载 Host/About 插件和 Root，核对版本标签与按钮几何，点击复制后检查测试剪贴板，点击项目后检查测试平台目标 URL；不等于真实浏览器或系统剪贴板验收 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| Markdown 相对链接 | 方案、台账、选型和新入口 README 的本地链接均可解析 |
| 无 Alert 检查 | 新入口源码没有 Alert/AlertDialog/alert 实例，提示经 feedback 使用 Notification |
| 原生产目录 diff | `git diff --exit-code -- apps/desktop crates Cargo.toml Cargo.lock` 为 0；旧入口与内核源码没有改动 |
| `cargo run --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | Windows 原生应用构建并启动成功；修改字体后重新构建运行成功 |
| 原生窗口和实际通知 | computer-use 截图核对默认窗口项目信息/技术栈；真实点击复制按钮显示带成功图标的 Notification，系统剪贴板只作固定公开地址相等比对，结果通过 |
| 字体复查 | 首次原生截图发现默认字体产生衬线正文；在统一 theme 边界设置 Windows 基准字体 Microsoft YaHei UI 后复查为无衬线。字体修改后重新执行 test（1/1）、clippy、fmt 均通过；不据此宣称完整用户字体支持 |
| 窗口退出 | 使用窗口 Alt+F4 关闭，窗口消失且 `cargo run` 进程退出码 0；不是靠强制结束进程得出结论 |
| 截图证据 | 本机忽略目录 `.tmp/gpui-migration-r001/native-about-notification.png`；仅包含本预览界面，未将截图或编译产物提交 |

未执行旧 `pnpm build` 和根 workspace 的全量测试：本轮没有 React/Tauri 契约或共享内核变更；新 GPUI workspace 独立完成上述检查。未验证其他平台、DPI/IME、自定义主题或终端/画布探针，不将其计入已完成。

### R002 — 2026-11-27：关于页资料、弹窗和交互复现

- 对照 `AboutSettings.tsx`、`CopyContactField.tsx`、GlobalModal 和旧主题样式，补齐两位开发者卡片、原始头像、固定个人仓库入口、联系/支持弹窗；均留在 about 插件目录内，宿主没有增加页面业务。
- `build.rs` 将 13 个原 locale 的 about 段编入只读目录，保持逐字段中文回退；现有完整 about 段只有中英文。`assets.rs` 编入两张原头像和四张原二维码，不另存一套资源，不依赖运行目录。
- 联系字段左对齐、copy 光标、tooltip、绿色复制状态、1.2 秒复位和重复复制重新计时；每次弹窗独立持有字段与任务，关闭后释放。复制经过单一 host 实现，读回相等才给成功 Notification，不记录剪贴板或联系资料。
- 支持弹窗保持双列方形图片和原 `object-cover` 语义；按旧 520px 弹窗、24px 横向内边距、16px 列间距计算最大图片边长 228px。窄窗口随可用空间收缩，不新增二维码放大功能。
- 对齐分区边线、项目底部链接、代码/外链图标、主次文字和留白；预览语言、主题、项目地址复制工具单独放在页面底部。技术栈改为原生预览的四项信息，旧 Tauri/React/Vite 三项不冒充原生依赖。
- 复制字段错误反馈新增 Notification（旧实现失败静默返回），不使用 Alert；错误文案目前为英文，失败路径与本地化仍需后续验收。
- 原生截图发现 Kit 默认图标包不含 Monitor/Database/CodeXml，根因是完整图标枚举与默认资源子集不同；使用官方 `icon_assets!` 按需嵌入本页图标，保留默认包供 Kit 内部使用，并增加资源加载回归断言。

#### 实际验证

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 5/5 通过：真实 Host/页面控件、13 个 locale 源的字段回退与嵌入资源、两位开发者链接/四字段复制/联系和支持弹窗/焦点恢复、窄窗菜单语言和浅深色切换、重复复制和重新打开状态。测试平台不会启动外部浏览器 |
| 计时边界 | 测试时钟：复制 700ms 后再复制，600ms 后仍为已复制，再过 610ms 复位；重新打开为初始态。没有依赖真实 sleep 或只检查实现变量 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口人工复查 | 重新编译启动，核对开发者资料/原头像/图标、中文布局、联系字段左对齐；两位开发者支持弹窗的原二维码实际显示通过。点击右上角关闭、Escape 和遮罩关闭，触发按钮焦点轮廓恢复 |
| 原生联系复制 | 真实点击邮箱字段后立即用系统剪贴板和原 locale 作相等比对，通过；不把实际字段内容写入记录。早先延迟读取曾不匹配，不能据此算通过，改为连续执行点击/比对后得到上述结果 |
| 原生文本选择 | 拖选项目描述后 Ctrl+C，系统剪贴板与原中文描述相等，通过；不据此宣称所有文本节点和键盘组合均验收完成 |
| 原生主题和语言 | 实际点击底部 Light / Dark 切至深色，再从语言菜单选择 en；开发者资料、操作按钮、项目链接和描述换为原英文，滚动后可继续操作。技术栈说明沿用旧页静态中文；窄窗堆叠本轮只以控件测试验证，边框拖动没有成功改变原生窗口宽度，不计作人工通过 |
| 正常退出 | 最终重新编译版本通过窗口 Alt+F4 退出，`cargo run` 返回 0；未强制结束进程 |
| 外链验证限制 | 控件回调验证三个固定目标；真实项目点击曾打开目标仓库标题的浏览器窗口。随后 Computer Use 因无法验证浏览器 URL 是否允许而停止，未重试绕过，最终地址验收仍未完成 |
| 文档与边界检查 | Markdown 相对链接、diff 空白检查、无 Alert 实例检查通过；`git diff --exit-code -- apps/desktop crates Cargo.toml Cargo.lock` 为 0，旧前端/后端/内核和根依赖未修改 |
| 截图证据 | 本机忽略目录 `.tmp/gpui-migration-r002/about-wide-light.png`、`about-wide-dark-en.png`；保存本预览窗口截图用于后续比对，不提交截图、联系信息快照或构建产物 |

编译中发现的扩展 trait 缺失已按 Kit 源码补导入；资源测试首次误用 `x.svg` 而实际 Dialog 使用 `Close`（`close.svg`），按调用方修正断言。以上最终检查通过后才记录为预览已验证。

当前仍未替换原应用入口、模型/生产配置/数据库/PTY/画布。没有 React/Tauri 契约和共享 Rust 内核改动，因此未运行旧 `pnpm build` 和根 workspace 全量测试。按钮中心缩放展开、时长/缓动、关闭过渡、Tab/Enter/完整 hover 状态、自定义主题/字体/透明度、DPI/IME、其他操作系统仍未完整验收。

## 下一批准确入口

先完成关于页 A09 的交互/动效对比与 A04 外链最终地址验收，再接生产语言/主题适配；达到整页准入前保留旧设置页默认入口。终端 T01 和画布 C01 先做隔离探针；通过前不切换旧显示区。每次提交都更新本文件实际结果，不把计划勾成完成。
