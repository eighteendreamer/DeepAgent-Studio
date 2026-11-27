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
| P1-H03 | 默认浅色主题基础 | `theme/themePresets.ts` | `src/theme.rs` | 预览已验证（基础） | Windows 无衬线基准通过；用户主题/字体选择/透明度、深色、DPI 均未迁移 | 旧应用 |
| A01 | 关于：名称、版本、项目描述 | `settings/AboutSettings.tsx` | `src/plugins/about/view.rs`、`build.rs` | 预览已验证 | 默认窗口中文展示通过；文字选择、其他语言和窄窗口尚未验收 | 旧页面 |
| A02 | 关于：技术栈展示 | 同上 | `src/plugins/about/view.rs` | 预览已验证 | 展示预览栈，不宣称已接入运行时 | 旧页面 |
| A03 | 关于：复制项目地址 | 同上 GitHub 入口；原页没有此独立复制按钮 | `src/plugins/about/view.rs` → `host/actions.rs` | 预览已验证 | 真实点击、系统剪贴板地址比对和 Notification 通过；属于首批交互探针 | 旧页面 |
| A04 | 关于：打开 GitHub 项目 | 同上 `openExternalUrl` | `src/plugins/about/view.rs` → `host/actions.rs` | 实现中（回调已测） | 控件测试验证固定 HTTPS 目标；未在真实浏览器验收最终导航 | 旧页面 |
| A05 | 关于：开发者介绍、头像、仓库 | 同上 `DeveloperBlock` | — | 待迁移 | 两位开发者内容、资源、布局 | 旧页面 |
| A06 | 关于：联系对话框与逐字段复制 | 同上 `ContactDialog` | — | 待迁移 | 打开/关闭、焦点、复制/失败反馈 | 旧页面 |
| A07 | 关于：支持对话框和二维码 | 同上 `SupportDialog` | — | 待迁移 | 图片资源、对话框、缩放和焦点恢复 | 旧页面 |
| A08 | 关于：国际化、窄窗口、深色 | locales、theme、SettingsView | — | 待迁移 | 所有现有语言、响应布局与主题 | 旧页面 |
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

## 下一批准确入口

下一批先补 A04 的真实外链验收，再完成 A05～A08。终端 T01 和画布 C01 先做隔离探针；通过前不切换旧显示区。每次提交都更新本文件实际结果，不把计划勾成完成。
