# GPUI 页面与功能迁移台账

更新：2026-12-28。方案见 [gpui-migration-plan.md](gpui-migration-plan.md)。

## 当前状态：前端迁移已暂停

按用户要求，2026-11-30 暂停于 **远程连接界面**。最后完成的检查点为 **R050：文件右键菜单与可关闭终端标签**，对应代码提交 `752d497c`；此前已完成远程连接认证、SSH 终端、双栏文件操作、多终端布局和端口转发的阶段性接入。各项验证边界仍以 R043～R050 为准，不表示远程界面或整个前端已全部迁移。

后续恢复时从远程连接界面的剩余功能续接：P7 搜索、快捷命令、历史、高亮、广播、批量锁定、录制/回放、ZMODEM、Shell metadata/终端偏好；P5 本地目录终端与实时跟随 cwd；P8 文件预览、辅助面板及完整专项验收。收到用户恢复指令前不继续推进前端迁移。

原 Tauri/React 前端保留，生产入口未切换，桌宠继续暂缓。工作区其他未提交改动不随本次推送自动纳入。

## 已有预览入口的复制反馈（2026-12-28）

- 外部编辑的「复制恢复路径」在原按钮中心切换文字和结果图标，保留按钮尺寸。文件菜单复制名称或路径、终端按 Ctrl+Shift+C 复制选区时，在当前窗口底部显示一条提示。连续复制重新计时，提示不叠加，不显示路径或选区内容。
- 沿用 Arc 动效时钟和减少动态效果偏好。过渡为 265 ms，缓动为 `cubic-bezier(.32,.05,.18,1)`，成功停留 1800 ms。底部提示使用 Kit Toast，由 `feedback` 统一管理，避免叠加通用通知的入场位移。
- GPUI 测试窗口的 4 项回归通过，覆盖双栏文件操作、右键菜单、恢复路径复制与独立计时、终端选区复制与提示到期。使用测试剪贴板、临时目录、本机测试服务和离线终端探针。未验证真实远端、系统剪贴板和原生窗口的逐帧表现。
- 格式检查和当前工作区的独立构建通过。构建和测试期间临时同步了过期的工作区锁文件，并为已编译的 OpenSSL 头文件使用临时英文路径以兼容 MSVC。验证后已还原锁文件并撤销路径映射。直接使用原锁文件运行 `--locked` 仍会因依赖清单不一致而中止。
- 仅调整已有交互，未恢复迁移。生产入口及回退路径均为 Tauri/React。

## P0 独立构建和设置页回归（2026-12-25）

- 同步 GPUI 独立锁文件与共享 AppCore 依赖，在 Windows CI 增加 `cargo check --locked --all-targets --manifest-path apps/desktop-gpui/Cargo.toml`。快捷键生成器按 JSON 数组读取按键，兼容可选的 `tool` 字段和 `mod+]`。
- 配置、钩子和快捷键页面移除失效文案引用，画布名称复用 `chatView.tools.canvas`。编辑模型时保留 `use_full_context`、`catalog_model_id`、`inline_thinking_tags`。资源测试同步当前 DTO，搜索断言使用资源行，避免依赖宿主机是否已安装 Python。
- 本机独立工作区格式、锁定全目标检查及 `cargo build --locked --offline` 通过。GPUI 测试 207 项通过、5 项忽略、0 项失败，覆盖设置页挂载、主题切换和重载、快捷键录入、离线 MCP 删除取消、资源过滤和临时项目导航。
- 验证使用 GPUI 测试窗口，未做原生窗口视觉验收，未执行真实下载、诊断或重装。设置页工作空间工具的实际操作接入仍待迁移。前端迁移继续暂停，生产入口和回退路径仍为 Tauri/React。

## 项目许可证同步（2026-12-21）

GPUI 的 Cargo 清单改为引用仓库根目录的 [MITNC-1.0 许可证](../../LICENSE)。`cargo metadata --no-deps --locked` 已确认许可路径。独立工作区的 `cargo check --locked` 因锁文件需要更新而中止，在变更前的 `c4f12660` 也复现了相同问题。本次未更改依赖、界面或生产入口，未验证 GPUI 原生窗口。迁移仍暂停，Tauri 回退路径不变。

## 快捷键行内录入整改（2026-11-28）

- 设置 → 键盘快捷键：移除录入 Dialog，点击绑定直接使用固定提交 Arc ShortcutRecorder 的紧凑源码适配版（vendor/arc-controls），录入框 28px、键帽 20px；不新增动画。
- 沿用 Bindings.assign 与 save_ui_preferences，冲突绑定按既有规则清除；支持 Escape 取消、Backspace 清除、恢复默认。增加 ShortcutRecorder 键盘上下文，阻止录入触发全局命令，修复受控空值同步。
- 已通过 cargo fmt、GPUI all-targets Clippy（-D warnings）及原生快捷键回归（保存、取消、清除、冲突覆盖、搜索框按键隔离）。
- 尚未进行实际窗口截图视觉验收，不宣称像素级复现；生产入口与旧 Tauri 回退不变。

## MCP 页面布局整改（2026-11-29，实现中）

- 对照旧版 MCPSettings.tsx：列表与新增表单限宽 700px，服务器归入统一卡片，工具仅在 connected 且非空时可展开，工具名与描述在内嵌列表展示。
- 新增服务器保留既有 args 动态数组、env 动态键值对的增删与 AppCore 保存链；收紧字段分组、输入框和 Arc 操作按钮，添加按钮铺满字段区域。传输改分段选择，保留既有 SSE/WS 兼容入口。
- cargo fmt 与本轮 diff whitespace 检查通过。Clippy 曾检出本轮尺寸 API/导入问题，已修正；完整编译仍被并行 resources 模块的 aria_label、Div 返回类型等错误阻塞，未完成回归测试。未执行实际连接探测，未改生产数据。
- 已加入名称旁状态徽章及插件只读提示；工具入口位置及整体视觉仍需验收。用户图片未完成读取/视觉核对，不能宣称 1:1，生产入口不变。
- 最后一次 MCP 原生回归尝试在编译阶段被 shortcuts/view.rs 引用的 arc_controls::ShortcutRecorder 缺失阻塞；测试未运行成功，不将本轮标为验证完成。

## 钩子页面布局整改（2026-11-29，实现中）

- 对照旧版 HooksSettings.tsx：内容限宽700px，编辑区取消外围卡片，使用顶部分隔线；标题与测试第一条/格式化/保存同排，说明置于下方，编辑器高度310px。操作复用紧凑 Arc 按钮，不添加动效。
- 已保存钩子改为紧凑分隔行，移除常驻刷新按钮和冗余页尾解释，加载失败时保留重试；草稿变化清理过期测试反馈，追加保存与删除确认链路不变。
- cargo fmt 通过。原生 hooks_format_append_and_delete_use_real_controls_without_running_commands 回归在编译阶段被 shortcuts/view.rs 的 arc_controls::ShortcutRecorder 导出缺失阻塞，未运行成功；未执行任何钩子命令。截图未视觉验收，不宣称1:1完成，生产入口未变。

## MCP 状态与布局返修（2026-11-29）

- 根因：原生页仅手动读状态缓存，未在进入页面时启动准备或持续更新；缓存缺少启动结果也返回 preparing。现已初始化调用既有 start_preparation，加载后自动查询，preparing 时750ms串行轮询；checking与配置busy隔离，配置变更后自动刷新。未改变共享连接超时。
- 修正页面标题760px与正文700px错位；新增页返回入口置于标题前，使用旧版说明；移除重复状态行、使用实际设置图标，工具入口归服务器信息区。
- cargo fmt及bin Clippy -D warnings通过；原生MCP回归被测试构建的ShortcutRecorder缺失阻塞。截图读取失败，视觉未验收；未测实际服务器连接耗时，不宣称完整1:1或性能问题已全部解决。

## 钩子原版结构返修（2026-11-29）

- 重新核对 HooksSettings.tsx 414–545行：标题说明与编辑/列表统一700px容器，移除公共page标题760px错位；空编辑器恢复原版PreToolUse JSON示例，12px等宽文本，底部恢复动作计数，测试结果改普通小字而非卡片。
- 已保存行改命令/URL/提示词摘要而非展开全部动作，并增加actions与groups计数、中文来源；保存与执行边界不变。
- fmt与bin Clippy -D warnings通过；钩子原生回归仍被测试构建ShortcutRecorder缺失阻塞，未执行钩子命令。视觉未验收，不标记1:1完成。

## 状态口径

- **待迁移**：现有功能仍由 React/Tauri 提供。
- **实现中**：已有部分原生源码，尚不能据此称为迁移完成。
- **预览已验证**：新入口对应功能通过列明的检查；默认入口仍保留旧实现。
- **已切换**：正式入口已转到 GPUI，旧入口可回退。
- **整页完成**：全部功能已切换并通过稳定期；删除旧代码另记。
- **专项调研**：仅完成候选库与边界研究，未迁移生产功能。

当前正式切换页面：**0**。旧前端删除：**0**。GPUI 预览默认进入对话框架，原 Tauri 应用默认入口未改变。仅推进下表明确列出的功能。

## 功能级台账（持续追加，不用页面名称掩盖缺项）

| ID | 页面 / 功能 | 旧入口 | GPUI 位置 | 状态 | 尚未替换 / 验收 | 正式入口 |
| --- | --- | --- | --- | --- | --- | --- |
| P1-H01 | 原生窗口和页面插件插槽 | `App.tsx` | `apps/desktop-gpui/src/main.rs`、`host.rs`、`plugins/registry.rs` | 预览已验证（部分） | Kit 标题栏、常驻导航、设置及六个辅助页面框架；保留实体、跨页草稿/布局状态通过测试，生产业务入口仍未切换 | 旧应用 |
| P1-H02 | 提示反馈 | `components/message.tsx` | `src/feedback.rs` | 预览已验证 | 成功 Notification 实际显示通过；其他反馈类别按后续真实需求扩展 | 旧应用 |
| P1-H03 | 默认浅/深色主题基础 | `theme/themePresets.ts` | `src/theme.rs` | 预览已验证（基础） | R014 已接公共主题、方案/字体/透明侧栏与壁纸；精确主题动效、旧偏好导入和 DPI 仍待完成 | 旧应用 |
| A01 | 关于：名称、版本、项目描述 | `settings/AboutSettings.tsx` | `src/plugins/settings/about/view.rs`、`text.rs`、`build.rs` | 预览已验证（部分） | 中文原生展示、窄窗测试通过；描述/简介使用 Kit 可选择文本，原生拖选项目描述后 Ctrl+C 与旧文案比对通过；不等于整页完成 | 旧页面 |
| A02 | 关于：技术栈展示 | 同上 | `src/plugins/settings/about/view.rs`、`assets.rs` | 预览已验证 | 对齐图标/双列/分区间距，展示原生预览的四项栈；旧页六项含 Tauri/React/Vite，不复制成原生依赖声明；没有接入运行时 | 旧页面 |
| A03 | 关于：复制项目地址 | 同上 GitHub 入口；原页没有此独立复制按钮 | `src/plugins/settings/about/view.rs` → `host/actions.rs` | 预览已验证 | 真实点击、系统剪贴板地址比对和 Notification 通过；属于首批交互探针 | 旧页面 |
| A04 | 关于：打开 GitHub 项目 | 同上 `openExternalUrl` | `src/plugins/settings/about/view.rs` → `host/actions.rs` | 实现中（回调已测） | 控件测试验证固定 HTTPS 目标，底部项目链接恢复；真实点击曾出现目标仓库浏览器标题，最终地址因 Computer Use URL 校验阻止而未验收 | 旧页面 |
| A05 | 关于：开发者介绍、头像、仓库 | 同上 `DeveloperBlock` | `src/plugins/settings/about/developer_card.rs`、`model.rs`、`assets.rs` | 预览已验证（部分） | 两位资料从旧 locale 取值、头像和代码/外链图标原生显示，两个固定仓库目标测试通过；外部导航/完整像素对比仍待验收 | 旧页面 |
| A06 | 关于：联系对话框与逐字段复制 | 同上 `ContactDialog`、`CopyContactField` | `src/plugins/settings/about/contact_dialog.rs`、`contact_field.rs` | 预览已验证（部分） | 两人各四字段复制、1.2 秒状态复位、重复复制重新计时、关闭释放状态、Escape/焦点恢复通过测试；原生复制与系统剪贴板比对通过。新增复制失败 Notification 有实现，系统失败分支尚未注入验收 | 旧页面 |
| A07 | 关于：支持对话框和二维码 | 同上 `SupportDialog` | `src/plugins/settings/about/support_dialog.rs`、`assets.rs` | 预览已验证（部分） | 原始四张二维码嵌入、两人弹窗/图像控件/关闭与焦点测试通过；原生窗口人工核对与剩余差异见 R002；跨 DPI/极小窗口仍待验收 | 旧页面 |
| A08 | 关于：国际化、窄窗口、深色 | locales、theme、SettingsView | `model.rs`、`view.rs`、`theme.rs` | 预览已验证（部分） | 13 个旧 locale 源复用，中英文 about 文案及其他语言中文回退；窄窗卡片堆叠、菜单切英文和浅深色测试通过。生产语言/主题配置读取、其他 DPI/IME/字体未接入 | 旧页面 |
| A09 | 关于：动效、键盘与视觉精确验收 | `GlobalModal`、旧样式 | Kit Dialog / TextView / Button | 实现中 | Kit 中心 FadeSlide 与旧按钮中心缩放不等价，时长/缓动/关闭过渡未对齐；hover/pressed/tooltip、Tab/Enter、DPI 逐项验收尚未全部完成；不能标整页完成 | 旧页面 |
| D01 | 对话：三组可调区域与常驻导航 | App DirectoryFrame、RightSidebarWorkbench、BottomPanelWorkbench | `src/plugins/chat/view.rs`、`host.rs`、`vendor/arc-resizable/` | 预览已验证（部分） | R011 改用 Arc-rs 分栏；R012 三边启动默认收起，按钮/舌片展开，首次尺寸与复位回归通过；8 种组合、宽高恢复、跨页/草稿测试通过，原生左/右/终端拖动已观察到尺寸变化；无跨进程持久化，DPI/长期使用待验收 | 旧应用 |
| D02 | 对话：左侧目录框架 | Sidebar | `src/ui/workspace_directory.rs`、`src/host/workspace_frame.rs` | 实现中 | 标题、项目区、区内收起及新对话按钮；项目/会话数据、项目搜索/菜单仍未迁移；开始页新对话动作见 N01 | 旧应用 |
| D03 | 对话：输入区域框架 | StartView、Composer | `src/plugins/chat/composer.rs` | 实现中 | 多行草稿可编辑并跨页保留；附件、权限、模型、发送、余额、项目/环境选择未接入；没有执行模型请求或权限变更 | 旧应用 |
| D04 | 对话：右区及底区插件插槽 | RightSidebarWorkbench、BottomPanelWorkbench | `src/plugins/chat/workspaces.rs` | 实现中 | 右侧工具条目与底部终端区布局；没有接通插件标签、浏览器、文件、录制、Office、地图、侧聊、PTY 或画布 | 旧工作台 |
| S01 | 左下齿轮菜单 | SidebarSettingsMenu | `src/host/settings_menu.rs` | 预览已验证（部分） | 向上弹出、设置导航、Escape/外部关闭及重新展开通过；登录状态、桌宠切换和退出登录未接入，不能显示已验证登录或执行真实动作；原 MorphingMenu 动效未等价迁移 | 旧应用 |
| S02 | 整体设置页面框架 | SettingsSidebar、SettingsView | `src/plugins/registry.rs`、`src/plugins/settings/`、`src/host/settings_frame.rs` | 预览已验证（框架） | 20 个分类 ID/顺序、滚动、选中项、返回与内容插槽；默认使用统计。分类内容按独立目录逐步接入，已实现功能与未完成项分别见 R013/R014/R015 | 旧应用 |
| S03 | 设置分类栏收起、展开与调宽 | App DirectoryFrame、SettingsSidebar | `src/host.rs`、`settings_frame.rs`、`src/ui/sidebar_layout.rs` | 预览已验证（部分） | R011 共用 Arc-rs 分栏与组件状态；分类、调宽恢复及设置/对话独立性回归通过。原生设置收起记录见 R006，跨进程保存、设置专项原生拖动/DPI 仍待验收 | 旧应用 |
| S04 | 设置独立目录与总路由 | SettingsView、settingsCategories | `src/plugins/settings/<category>/`、`src/plugins/registry.rs` | 预览已验证（结构） | 20 项各自目录提供元数据与挂载入口；唯一总路由派生侧栏，首次访问挂载并保留实体。设置业务接入进度见 R013/R014/R015 和独立核对表；未完成的分类继续保留独立占位，桌宠暂缓 | 旧应用 |
| AP01 | 外观主题与方案管理 | AppearanceThemeSection / ThemeProvider | `src/plugins/settings/appearance/`、`src/theme/` | 预览已验证（功能） | 模式、原 17 套方案、三色、字体、透明侧栏、对比度、方案普通 Dialog 和分享导入/复制；公共主题持久化/重载/失败回退通过。圆形揭示/颜色过渡、代码语法细节及旧偏好导入仍待完成，见 R014 | 旧外观页 |
| AP02 | 全局壁纸 | AppearanceBackgroundSection / themeBackground | `appearance/background.rs`、`src/theme/wallpaper.rs`、公共主题材质 | 预览已验证（部分） | 本地处理、缓存、强度与明暗对比度保护，滑块/alpha/0% 回归；原生合成壁纸跨页和重启通过；真实文件选择器/Explorer 拖放、精确多层材质仍待验收 | 旧外观页 |
| AP03 | 外观其他 UI 选项 | AppearanceThemeSection | `appearance/extras.rs` | 实现中（保留原边界） | 指针/差异选择沿用会话状态，缺原生消费端；减少动效已连接 Kit/Arc，但系统实时变化待接；字号14/12沿用只读 | 旧外观页 |
| N01 | 新对话功能按钮 | App `onNewChat`、StartView | `src/host.rs`、`src/plugins/chat/mod.rs` | 预览已验证（开始页动作） | 导航和公共侧栏两按钮回到开始页并聚焦，沿用未发送草稿保留语义；没有立即创建持久会话，首次发送/模型链路仍未迁移 | 旧应用 |
| N02 | 搜索弹窗 | SearchModal、CommandPalette | `src/features/search/` | 预览已验证（框架） | 输入自动聚焦、Esc/外部/关闭按钮关闭、焦点恢复、重开清空查询；近期会话、正文搜索、缓存/重试、结果导航与快捷键未接入 | 旧应用 |
| N03 | 更多入口菜单 | AppNavigationRail OVERFLOW_NAV | `src/host/more_menu.rs` | 预览已验证（框架） | 右侧弹出插件/自动化/无限画布/远程连接，切换及选中样式；原 SlidingPill/MorphingMenu 精确动效未等价迁移 | 旧应用 |
| F01 | 技能页面 | SkillsView | `src/plugins/skills/`、`src/backend/skills.rs` | 预览已验证（部分，R027） | 已接共享目录、市场搜索/分页、详情抽屉、ZIP 导入、安装审查/确认、卸载与密钥配置；真实公网安装和 AI 审查、跨 DPI/IME 仍待验收，详见 R027 | 旧页面 |
| F02 | 知识库列表与管理 | KnowledgeView、KnowledgeGraph | `src/plugins/knowledge/`、`src/backend/knowledge.rs` | 预览已验证（列表与管理） | R031：默认列表、搜索、详情/编辑抽屉、CRUD、草稿审核和共享开关；图谱按用户决定等待Arc-rs，文本框手动改高未迁移 | 旧页面 |
| F03 | 插件管理 | PluginsViewReal | `src/plugins/extensions/`、`src/backend/plugins.rs` | 预览已验证（管理功能） | R029：真实列表/图标、来源分类与搜索、整页详情、启停/依赖确认、创建、目录/ZIP 扫描安装、个人卸载保留数据；共用 AppCore 及运行时准备。工作台内容、外部插件运行与生产切换仍分开验收 | 旧页面 |
| F04 | 自动化管理 | AutomationView | `src/plugins/automation/`、`src/backend/automation.rs` | 预览已验证（管理功能） | R030：空页/模板/帮助/自定义计划、真实列表/创建/二次删除、原调度器与退出取消适配；聊天入口仅预填，真实模型到点执行及退出稳定性待验收 | 旧页面 |
| F05 | 远程连接页面框架 | RemoteSidebar、RemoteEmptyState | `src/plugins/remote/`、`src/ui/sidebar_layout.rs` | 预览已验证（框架） | 对齐返回主窗口、选择连接和原空状态；共用侧栏布局，收起/展开/调宽恢复，返回进入前页面；选择弹窗仅框架，创建/导入、SSH 配置/信任/连接、终端/传输均未接入 | 旧页面 |
| C00 | 无限画布独立窗口入口 | `openStudioCanvasWindow` | `src/host/detached_window.rs`、`src/plugins/canvas/` | 预览已验证（窗口框架） | 独立窗口、已有窗口复用和关闭后重开；内容仅待迁移状态，不代表节点、平移缩放或画布内核已实现 | 旧画布 |
| T01 | 终端：VT 仿真和显示 | `plugins/TerminalPlugin.tsx`（xterm） | — | 专项调研 | alacritty_terminal、gpui-terminal、bezel-terminal 候选；尚无原生终端 | xterm |
| T00 | 终端：可调分栏面板外壳 | BottomPanelWorkbench | `src/plugins/chat/view.rs`、`vendor/arc-resizable/` | 预览已验证（面板） | 与左右栏使用同一 Arc 组件的纵向实现；拖高、阻尼回弹、收起/按钮恢复、双击/键盘和弹簧测试通过，原生拖动/收起/恢复/复位已验证；VT/PTY、终端内容和会话均未迁移 | 旧终端 |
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
| 开始 / 聊天 | StartView、ChatView、Composer、chat-timeline | 对话布局框架实现中（D01～D04）；真实项目/环境、附件/发送、消息/工具/审批/取消/replay 待迁移 |
| 技能 / 插件 | SkillsView、PluginsViewReal | 技能发现、详情、市场和安装链见 R027（F01）；插件管理、详情、扫描安装/创建/启停、生命周期读取见 R029（F03），工作台与外部运行仍待验收 |
| 自动化 / 知识库 | AutomationView、KnowledgeView、KnowledgeGraph | 自动化管理与共享调度器见R030（F04），主聊天创建发送仍待完善；知识库列表、抽屉/审核与共享服务见R031（F02），图谱等待Arc-rs组件 |
| 远程 / 文件 / Git | remote、FilesPlugin、FilePreviewPlugin、git | 远程页面框架已加入（F05）；SSH 信任、连接、传输、预览、diff 等待迁移 |
| 设置：基础 | General、Personalize、Appearance、Shortcuts、About | General、Personalize 内容与服务接入见 R013；Appearance 见 R014；Shortcuts 本批内容与消费端缺项见 R015；About 缺项保留 |
| 设置：运行与开发 | Models、Env、MCP、Hooks、Config、Computer、Browser、RuntimeResource、Git、Worktree | Config、Models、Browser、Git 已有内容及服务接入，Computer/Worktree 对齐原版现有行为；Env、MCP、Hooks、RuntimeResource 本批接入与验收见 R015 |
| 设置：其他 | Usage、Archive、Connections、Pet、ProjectMapDebug | Usage、Archive 已接原服务；ProjectMapDebug 偏好已写但消费面板未迁移；Connections 本批接入及真实网络验收缺项见 R015；Pet 按用户要求暂缓 |
| 工作台插件 | Browser、Recording、SideChat、ProjectMap、FilePreview | 全部待迁移，页面与插件内容分别验收 |
| 无限画布 | CanvasApp、workflow | 独立窗口框架见 C00，显示内核仍在专项调研，生产区域未替换 |
| 终端工作台 | TerminalPlugin、TerminalWorkspace | 仅专项调研，生产区域未替换 |
| 系统壳与窗口 | 标题栏、侧栏、导航、引导、启动屏、Pet、Canvas 窗口 | 原生预览加入 Kit 标题栏和常驻导航；生产导航/引导/启动屏/Pet/多窗口等仍待迁移 |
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

### R003 — 2026-11-27：按参考图搭对话页框架

- 用户调整顺序：先搭对话页框架。依据本轮两张截图：常驻最左图标导航，左侧工作区全高，右侧工作区位于对话右边，底部跨对话与右区；收起全部区域时对话占满导航右侧。没有把截图中的会话、项目名或模型配置写成生产数据。
- 核查 [Kit Resizable 官方文档](https://gpui-kit.com/component/resizable/) 和锁定 0.11.0 发布源码。官网部分示例仍有旧参数签名，实际采用 `h_resizable(id)` / `v_resizable(id)`、`.with_state(&state)`、`.visible(bool)`、`.fixed()` 和 `.size_range()`，以源码和编译为准。
- 本地组合设计：三个独立 Kit 状态分别处理左/右/底部；显隐始终保留 slot，不自行维护第二套尺寸或拖动引擎。初始尺寸左 280px、右 360px、底 240px；范围分别 200～420、240～560、140～480px。当前小窗口并排能力受这些最小尺寸约束，不承诺移动端 overlay 或自动折叠。
- `plugins/chat/` 独立页面目录：`view.rs` 只编排本页框架，`directory.rs`、`composer.rs`、`workspaces.rs` 是子区域。Host 只负责 Kit TitleBar、常驻导航、按插件贡献调用左区切换和保留页面实体，未加入聊天或终端业务。
- 原生预览默认进入 Chat；底部设置图标可进入既有 About，再返回保留草稿和区域状态。原 Tauri 启动入口不变，旧目录和核心 crate 不改。
- 输入使用 Kit Textarea，可编辑草稿；附件、权限、模型、发送、会话列表和右区工具均未接业务，入口禁用。底部只建立终端插槽，**不是终端渲染或 PTY 迁移**。
- 原生验收发现标题栏按钮点击被 Windows caption 拖窗命中区截走。对照 Kit TitleBar 与 GPUI Windows hit-test，给交互工具条加 `.occlude()` 隔离拖窗命中，保留其余标题栏拖窗区；重新编译后原生收起/恢复左区通过，没有手写标题栏或修改上游库。

#### 实际验证

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 8/8 通过，包括原 About 5 项回归、新 Chat 3 项：8 种显隐组合与几何空间回收；三个实际分隔条 pointer 拖动及收起/跨页/恢复尺寸；中文多行草稿跨布局和插件切换保留、发送禁用 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口布局 | 重新编译启动后左/右/底区实际展示；确认左区全高、底部不占左区、右区仅占底部以上；原生独立收起右区、底区、左区后，对话区回收空间，常驻导航保留 |
| 原生标题栏左区切换 | 修复 caption 命中后，真实点击标题栏按钮收起并再次展开，恢复 280px 左区，通过；区内收起按钮同样通过 |
| 原生草稿与插件切换 | 点击输入区后写入本地中文示例草稿；设置图标进入 About，再点击首页返回 Chat，草稿和已展开区域保留；未点击发送，不等价于中文输入法完整验收 |
| 退出检查 | 两次启动后 Alt+F4 均关闭窗口、`cargo run` 返回 0，但均输出 AccessKit Windows 无效窗口句柄 panic；堆栈为 UIA `BoundingRectangle` → `accesskit_windows 0.34.0 util.rs:380` 的 `ClientToScreen(...).unwrap()`，表明窗口销毁后仍有坐标查询。不能记作无异常正常退出，后续需修复或验证上游释放时序；未禁用无障碍或改全局系统设置规避 |
| 原生拖动限制 | 自动拖动左/右分隔条未观察到尺寸变化，尚不能区分工具输入与实机库行为，未修改上游或绕开 Kit 自写拖动。控件测试已验证三条 native pointer dispatch 路径及尺寸恢复，但不替代 Windows 人工拖动验收，D01 保留此缺项 |
| 本地截图 | `.tmp/gpui-migration-r003/chat-expanded.png`、`chat-collapsed.png` 仅本机忽略目录，用于与用户两图核对，不提交截图或构建产物 |
| 文档与边界检查 | README/方案/台账相对链接、无 Alert 实例检查通过；旧 `apps/desktop`、`crates`、根 Cargo 文件 diff 为 0 |

未运行旧 `pnpm build` 和根 workspace 测试：本批只改独立 GPUI workspace 和文档，未变更 React/Tauri 契约、配置、数据库、共享内核或权限。未完成真实聊天、插件业务、终端/画布、跨进程布局保存、窄窗 overlay、DPI/IME 和完整键盘/动效验收，不标整页完成。

### R004 — 2026-11-27：输入区域收窄约一成

- 按用户最新标注图，将输入框和下方项目栏共用容器从可用宽度的 100% 改为 90%，最大宽度从 920px 调整为 828px；保持水平居中，面板展开与收起时均约缩小 10%。
- 仅修改 `src/plugins/chat/composer.rs` 的两处宽度值；不增加新的 UI 状态或依赖。
- `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check`、独立 workspace `cargo test --locked --offline -j 2`（8/8）、`cargo clippy --all-targets --locked --offline -j 2 -- -D warnings` 通过，以上 test/clippy 均使用同一 manifest path。
- 已重新构建并用原生窗口核对三面板展开及全部收起时，输入框与项目栏均同步收窄、水平居中；全部收起时最大宽度为 828px。既有拖动/退出问题见 R003，本批未将其计为修复。

### R005 — 2026-11-27：左下菜单与设置页面框架

- 按用户两图将齿轮从“直接进入 About”改为“先弹出菜单，再点设置”；使用 [Kit Menu](https://gpui-kit.com/component/menu/) 的 DropdownMenu / PopupMenu，源码核实 `Anchor::BottomLeft`、条目回调和禁用行为，不使用 Alert。
- 菜单包含登录状态说明、分隔线、设置、关闭桌宠、退出登录的图标/条目。原生预览不读取生产登录/桌宠状态，显示“API 密钥登录状态未接入”，后两项禁用；没有伪报“已登录”或新增退出/宠物后端。
- 设置分类 ID/顺序对照当前 `SettingsSidebar.tsx` 与 `settingsCategories.ts`，共 20 项，默认使用统计。Host 只负责路由和框架，内容通过原有 PagePlugin 挂载，复用 About 实体，其他分类显示明确占位说明，不把分类框架算作完整业务迁移。
- About 从窗口宽度减固定导航宽度改为观察所属内容区的实际宽度，下一帧收敛布局，避免新增分类栏后文本/卡片溢出；没有让 About 引用其他页面或复制实现。
- 两项 Host 回归覆盖菜单在齿轮上方、点击不提前导航、设置默认分类/20 项导航/返回，以及异步等待 Escape/外部关闭和重新打开；原 About/Chat 回归改走真实“菜单 → 设置 → 关于”入口。测试断言用户可见分类标题，不依赖 Kit 未提供的 selected/disabled 快照字段。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 10/10 通过，含现有 8 项与新增 2 项 Host 测试；原生指针拖动/退出缺项仍见 R003 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 点击齿轮向上弹出菜单；点设置后 Chat 隐藏、20 分类及默认使用统计出现；点关于显示已有资料/弹窗入口且居中，返回回到 Chat；Escape 关闭菜单通过 |
| 本地证据 | `.tmp/gpui-migration-r005/settings-menu.png`、`settings-frame.png`；本机忽略目录，不提交截图或构建产物 |

本批没有 React/Tauri 契约、共享内核或依赖版本变更，未运行旧 `pnpm build` 和根 workspace 全量测试。设置业务内容、菜单真实账号/桌宠动作、菜单精确变形动效、生产语言和配置持久化均未迁移，不标整页完成。

### R006 — 2026-11-27：设置分类栏支持收起与展开

- 对照用户的设置页展开/收起两图，复用现有 Kit `h_resizable`、`ResizableState`、`.visible()`、`.fixed()` 和 `.size_range()`，不另写折叠或拖动引擎。初始分类栏 220px，范围 200～420px。
- 原标题栏仅能调用页面插件的 `toggle_directory`，设置框架没有该插件回调，因此按钮被禁用。先添加回归测试，在旧实现复现“点击后分类栏仍存在”的失败，再由 Host 按当前框架路由切换对应侧栏；设置与对话各自持有显隐和 Kit 尺寸状态。
- 收起仅隐藏 Resizable slot，不切换分类、不重建已挂载内容；最左导航和标题栏按钮仍在，内容区回收栏宽。展开恢复分类和调整过的宽度，离开设置也不改变对话侧栏状态。
- `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check`、`cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2`、`cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` 通过。
- `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2`：11/11 通过。新增真实控件回归验证收起/展开、分类保留、内容空间回收、常驻导航、分隔条拖动与栏宽恢复，以及设置/对话显隐状态独立。跨页再次打开菜单前等待上一菜单的异步释放，不用真实 sleep。
- 原生重建启动后，在“外观”分类实际点击标题栏按钮，分类栏收起、内容区扩展、标题仍为外观；再次点击恢复分类栏与外观选中态。截图 `.tmp/gpui-migration-r006/settings-expanded.png`、`settings-collapsed.png` 在本机忽略目录，不提交产物。
- 未改 React/Tauri 契约、依赖版本、共享内核或生产配置，未运行旧 `pnpm build` / 根 workspace 全量测试。既有实机拖动和 AccessKit 退出异常见 R003；本批不宣称修复这些问题，也不包含外观设置内容迁移。

### R007 — 2026-11-27：每项设置独立目录，通过总路由切换

- 按用户要求将 20 项设置分别放入 `src/plugins/settings/<category>/`。About 原有 8 个文件整体迁入 `settings/about/`；其余 19 项各自提供 `mod.rs` 插件入口，后续视图、状态、交互和测试应放入该分类目录。
- 本地设计沿用现有 `PagePlugin` 挂载契约，新增唯一总路由 `src/plugins/registry.rs`，同时生成设置导航。移除重复的 `host/settings_categories.rs`；Host 只查找、首次挂载和保留页面实体，`settings_frame.rs` 只负责导航、Resizable、收纳与内容插槽。
- 19 项尚未迁移的业务继续显示“此分类正在逐步迁移”，共用 `settings/pending.rs` 无业务空状态组件；每次分类挂载创建自己的实体，不将真实设置业务集中到公共组件。目录和路由就绪不等于设置业务迁移完成。
- 新增总路由 ID 唯一性/20 分类顺序测试，以及依次点击 20 项、核对对应内容、返回使用统计的真实控件测试。第一次用小窗口反复滚动时点击浏览器未命中；调整为高窗口使全部路由按钮可见，隔离路由验证，原有 About 小窗口滚动测试继续保留。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 13/13 通过，包含原 11 项与新增 2 项 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 重建运行后由齿轮菜单进入默认使用统计，切换常规、关于；关于内容正常显示，标题栏收起/展开设置栏后仍保留关于分类与内容 |
| 本地证据 | `.tmp/gpui-migration-r007/general-route.png`、`about-route.png`、`about-collapsed.png`，忽略目录，不提交产物 |

同步 README、执行方案与目录规则。未修改旧 React/Tauri、依赖版本、共享内核、配置或数据；未运行旧 `pnpm build` / 根 workspace 全量测试。本轮不验证退出稳定性或实机分隔条拖动，既有缺项继续保留。

### R008 — 2026-11-27：导航功能与六个独立页面框架

- 本轮用户明确选择“先搭各页面框架，再由我逐页带你补内容”。范围限定为入口类型、各页面独立目录、基础控件与布局，不接入业务数据。没有修改参考图背景中的 Git 设置内容。
- 对照 `AppNavigationRail.tsx`：技能、知识库为直接页面；更多菜单右侧弹出插件、自动化、无限画布、远程连接。六页各有 `mod.rs` / `view.rs`，由唯一总路由挂载，未将多个页面业务写到宿主或公共组件。
- 对照 `App.tsx::onNewChat` 与 `StartView` 草稿逻辑：新对话是返回开始界面的动作，不立即创建数据库会话；导航和项目侧栏两入口共用 Host 动作，聚焦原输入实体并保留未发送草稿，发送仍禁用。
- 搜索采用 Kit 普通 Dialog，单独放在 `features/search/`，不占页面路由；每次打开新建查询状态，首次渲染只聚焦一次。回归复现关闭后焦点未回到按钮，按现有开发者弹窗的 caller-owned FocusHandle 模式修复触发焦点，未改 Kit 或使用 Alert。
- 把原对话目录组件移为 `ui/workspace_directory.rs`，公共 Kit Resizable 外壳在 `host/workspace_frame.rs`；对话、技能、知识库、插件、自动化共享唯一侧栏显隐/尺寸状态，设置和远程各自独立。原 8 种组合、真实控件拖动、尺寸/草稿保留测试继续通过。
- 原 `openStudioCanvasWindow` 打开独立窗口，因此沿用该行为：注册表提供画布页，宿主负责单窗口复用/激活、关闭后重建；画布目录仅有框架占位，没有把静态矩形或文字当作画布引擎。
- 技能页签、知识库图谱/列表模式和输入字段保留本进程状态；所有未接入的安装、管理、调度等动作禁用，显示明确的数据未接入状态，没有伪造生产列表。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 18/18 通过；新增 5 项覆盖跨页状态/公共目录、两个新对话动作、搜索弹窗生命周期与焦点、更多菜单路由/远程收纳、画布窗口复用及重开 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 技能、知识库、插件、自动化、远程入口均点击验证；搜索弹窗覆盖知识库并自动聚焦，Esc 关闭后知识库保留；新对话从插件回到开始界面；画布打开第二个原生窗口，主窗口仍保持远程页 |
| 本地证据 | `.tmp/gpui-migration-r008/skills.png`、`search-dialog.png`、`more-menu.png`、`remote.png`、`canvas-window.png`；本机忽略目录，不提交产物 |

未改依赖版本、React/Tauri、生产配置、数据库、权限或内核；未运行旧 `pnpm build` / 根 workspace 全量测试。本轮不做后端会话搜索、SSH、安装、调度或画布引擎；精确动效、跨 DPI、实机分隔条拖动和已知 AccessKit 退出问题仍保留，正式切换/删除旧前端数量仍为 0。

### R009 — 2026-11-27：按原版调整远程连接框架，复用可收纳侧栏

- 核对用户截图、`RemoteSidebar.tsx`、`RemoteEmptyState.tsx` 和中文 locale，恢复左侧“返回主窗口”“选择连接”（Server 图标与右侧箭头），中央为浅色 Server 图标、“未选择连接”和原引导文案。移除旧框架孤立的标题/禁用管理按钮/列表说明。
- 新增无业务的 `ui/sidebar_layout.rs`，设置、公共项目目录和远程三处复用同一个 Kit Resizable 组合；各自继续持有独立状态实体与原始尺寸参数。远程初始 240px、范围 200～420px，收起仅隐藏 slot，内容回收空间，展开恢复调宽值，最左导航常驻。
- 远程目录内拆分 `sidebar.rs`、`empty_state.rs`、`connection_dialog.rs`，页面仍由本目录 `view.rs` 组合。选择连接按旧版行为打开普通 Kit Dialog 框架；暂无连接数据，创建/导入按钮禁用，不创建 SSH 连接或读取凭据。
- 返回通过 typed `ReturnFromRemote` action 交给 Host，回到进入远程前的注册页面，复用保留实体；页面不引用其他页面。这里只记录远程的进入来源，没有扩展为全局前进/后退历史功能。
- 新增远程真实控件回归，先在旧框架复现缺少 `remote-back`；覆盖文案、选择弹窗/焦点恢复、真实控件分隔条调宽/收起恢复、内容空间、常驻导航、返回技能页及页签保留。GPUI typed action 由 deferred 队列分发，回归等待目标页出现后断言，不用 sleep 或改为同步派发。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 19/19 通过，新增 1 项远程回归；原设置/对话侧栏、拖动、草稿、跨页状态测试继续通过 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| `cargo run --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 重建启动成功，原生窗口逐项确认新远程结构、收起/展开、选择弹窗、Esc 关闭/焦点恢复、返回原开始界面 |
| 本地证据 | `.tmp/gpui-migration-r009/remote-expanded.png`、`remote-collapsed.png`、`connection-dialog.png`，忽略目录，不提交产物 |

README 与 F05 已同步。未改原 React/Tauri、依赖、数据库、权限或 SSH 运行链；未运行旧 `pnpm build` / 根 workspace 全量测试。连接管理业务、跨进程状态、精确动效/DPI、原生自动拖动与既有 AccessKit 退出缺项继续保留；没有把远程整页标为迁移完成。

### R010 — 2026-11-27：固定左侧“新对话”按钮

- 对照用户两张截图，将对话左侧目录拆成固定头部和独立滚动内容：`directory-header` 包含 DeepAgent 标题及整行“新对话”按钮，`directory-project-scroll` 单独承载项目/会话区域。按钮不随会话列表滚动，保留原左上位置。
- 由于 Kit Button 默认把内部 label 行居中，按钮改为整行可点击、内部内容显式左对齐：SquarePen 图标与“新对话”文字位于同一左侧起点，仍复用 GPUI Kit Button 和现有 Host 新对话动作。
- 保持项目目录、技能、知识库、插件、自动化共用该侧栏；设置和远程连接继续使用各自侧栏，未把页面业务塞进公共目录组件。
- 新增真实控件回归：滚动项目区域后固定头部/按钮 bounds 不变，按钮文字左对齐，点击仍调用新对话动作。加入 crate recursion limit 仅为 Kit 测试宏展开，不改变运行时协议。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` | 20/20 通过，新增固定按钮/滚动隔离回归 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 重建后确认标题下方“新对话”图标与文字左对齐，项目/会话区域从其下方开始；按钮仍位于滚动区外 |

未改 React/Tauri、会话数据、持久化或发送链路；按钮仍只负责回到开始页并聚焦未发送草稿。正式入口和旧前端保留不变。

### R011 — 2026-11-27：左右分栏与底部终端统一采用 Arc-rs Resizable panels

- 用户指定 [Arc-rs](https://github.com/eighteendreamer/Arc-rs)，并明确底部终端也使用 Resizable panels。核实并锁定提交 `ef516f09ab6a0d0b60285feb7a48fbff74786e52`；其 workspace 与本预览同用 GPUI Kit `=0.11.0`，MIT 许可证允许组件分发，尚无稳定发布版依赖约定，因此显式锁定 Git rev。
- 上游 [组件源码](https://github.com/eighteendreamer/Arc-rs/blob/ef516f09ab6a0d0b60285feb7a48fbff74786e52/crates/arc-ui/src/disclosure/resizable_panels.rs) 仅有横向、固定演示高度和内部状态，没有纵向、外部 state 或按钮控制 API。把该 MIT 组件提取到 `vendor/arc-resizable`，保留 LICENSE/原作者归属与来源，按 geometry/panel/state/view 分文件；依赖原仓库同一提交的 arc-motion/arc-tokens，未复制整套 UI 库或引用机器专属临时路径。
- 本地适配补齐纵向、填满容器、外部保留状态、像素尺寸和控制收纳；左右、设置、远程及底部终端共享一份分栏实现。Host/Chat/Remote 的重复显隐 bool 已移除，按钮、拖动和键盘只修改组件唯一状态。终端仍是底部跨对话/右区的独立面板，不引入 PTY 或第二套运行链。
- 保留 Arc 动效：1px 线 / 13px 命中范围，4×32px 握柄悬停/聚焦伸展；拖动 1:1 跟随，边界 44px 渐近阻尼，松手弹回；到阈值收起，内容在最小尺寸内裁剪淡出，18×40px 恢复舌片；smooth/snappy 弹簧、双击复位、16px/Shift 64px、Enter、Home/End。纵向交换坐标和握柄方向，上下键控制终端。减少动画偏好直接到目标状态。
- 修正集成边界：嵌套滚动内容会覆盖上游透明子区域，改为实际 13px 事件范围、负边距保持 1px 布局贡献，并延后绘制握柄；使用平台双击次数，避免连续键盘/点击被时间特判误认为双击；拖动时用原 `SpringOptions::with_travel(false)` 同步弹簧位置，松手连续回弹；仅当前分隔条焦点处理按键，不拦截输入框 Enter/方向键。像素侧栏在容器缩小时按约束适配，恢复避免挤掉相邻内容。
- 添加 4 项专项控件测试：三边拖动收起/舌片恢复及舌片在容器内、终端键盘/复位/输入框隔离、右栏和终端弹簧中间帧/中途反向连续、悬停握柄伸展与终端边界阻尼/松手回弹；保留上游两项数学回归。

| 检查 | 结果与边界 |
| --- | --- |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过，包含组件适配源码 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --workspace --locked --offline -j 2` | 应用 24/24、组件 2/2，通过；包含原 20 项及新增 4 项 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --workspace --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 初次左拖未见变化，重新聚焦后复核：左栏约 +55px、右区约 +45px、终端约 +60px；终端拖到底收起，底部箭头舌片恢复刚才高度，双击恢复默认 240px，握柄可见。取代此前“三条原生拖动未观察到尺寸变化”的当前缺项，历史记录保留 |
| 动画证据 | 控件时钟推进后断言中间宽/高、反向连续性、握柄中间尺寸、超过最大高度但低于 44px 阻尼上限及最终回弹；原生截帧验证终态，不把截图当作完整动画曲线证明 |
| 本地截图 | `.tmp/gpui-migration-r011/three-panels-resized.png`、`terminal-collapsed-tab.png`、`terminal-restored.png`，本机忽略目录 |

README、规则和执行方案已更新。仅独立 GPUI workspace 增加 Arc 依赖；旧 React/Tauri、共享内核、生产配置和数据未改，未运行旧 `pnpm build` / 根 Rust workspace 全量测试。VT/PTY/终端业务、跨进程布局保存、跨 DPI、长时稳定性和历史 AccessKit 退出问题仍待验收，正式切换页面与旧前端删除仍为 0。

### R012 — 2026-11-27：对话三边分栏启动默认收起

- 按用户要求，公共项目目录、对话右侧工作区、底部终端启用 Arc 组件的 `default_collapsed`。最左导航与展开按钮常驻，边缘恢复舌片保留；主动展开后切换页面不会重新收起。设置分类栏、远程连接栏保留各自默认展开与独立状态。
- 修正组件在默认收起场景下的尺寸初始化：首次展开读取配置的 280px / 360px / 240px；双击复位回到默认收起，隐藏面板不占内容空间，并保留下次展开的配置尺寸。继续共用组件唯一状态，没有引入额外显隐开关或页面专属动画。
- 新增启动默认收起、三个恢复舌片、首次展开尺寸、跨页保留回归；原拖动/组合/动画测试显式展开后验证。终端复位回归改为断言默认收起、空间回收和重新展开 240px，并重新聚焦分隔条后检查键盘操作，保留输入框按键隔离验证。

| 检查 | 结果与边界 |
| --- | --- |
| 修改前回归 | 新增启动测试先失败于 `chat-directory must start collapsed`，修改后通过 |
| `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` | 通过 |
| `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --workspace --locked --offline -j 2` | 应用 25/25、组件 2/2，通过 |
| `cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --workspace --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生窗口 | 重建启动确认左/右/终端全部收起、导航常驻；右上按钮展开终端，右侧和左侧舌片分别展开对应区域，内容正常回收/分配空间 |
| 本地截图 | `.tmp/gpui-migration-r012/default-collapsed.png`、`terminal-opened.png`、`panels-opened.png`，本机忽略目录 |

本轮仅改独立 GPUI 预览的初始布局及相关组件恢复逻辑。README 同步；没有修改原 React/Tauri、生产配置/数据或终端业务，未运行旧 `pnpm build` / 根 Rust workspace 全量测试。跨进程布局、跨 DPI 和历史退出问题仍未验收；正式切换页面与旧前端删除仍为 0。

### R013 — 2026-11-28：移除恢复舌片，多类设置逐页接入（全量迁移未完成）

本轮授权范围为原设置的全部内容与接口，用户随后明确**桌宠先不处理**。保留旧 Tauri/React，未切换生产入口；不是 20 分类整页交付。

#### 组件与公共边界

- `vendor/arc-resizable/src/view.rs` 删除所有左/右/底部 `restore-*` 舌片与 chevron 绘制。默认收起、按钮恢复、拖动、阻尼、弹簧、双击复位和分隔条键盘交互保留，继续只有一份组件状态。
- `src/backend.rs` 直接持有原 SettingsService、ArchiveService、CostService、TrustService、SessionStateService、HarnessModelService 和 ChatService；共用原 Database、DocumentStore、SqliteSecretStore / KeychainStore。磁盘/网络工作离开 GPUI 事件线程，失败不覆盖已保存值，允许重新加载。
- `src/backend/approvals.rs` 只展示原 AppCore 的 ApprovalRequestDto，普通 Kit Dialog 回答 single_call；不另建审批中心。窗口或接收端失效时未消费的审批拒绝，搜索测试取消调用原 request_cancel。
- `PagePlugin.on_activate` 仅供保留实体回到页面时刷新；统计、归档重新进入时读取当前原服务数据，导航仍来自唯一总路由。
- 原本属于 localStorage / React state 的 UI 偏好单列至原 DocumentStore 的 `native_ui_preferences_v1`；运行时设置只调用 SettingsService。**尚未导入原 WebView localStorage，也不代表尚未迁移的聊天/Git/项目地图消费者已应用这些偏好。**
- 浏览器域名校验从原 Tauri 壳移到 `BrowserSettings::normalize_domains` / `SettingsService::set_browser_settings`，原 Tauri command 复用校验并保留禁用/重新验证 WebView 的副作用。没有改 command 的 TypeScript 类型或 DTO。原生设置变更对另一进程已打开的旧 WebView 的即时通知尚未实现。
- `KnowledgeService::attach_personalization` 开放为明确的公共绑定边界，重置复用已有删除及 reset watermark 实现；没有新增记忆存储。

#### 分类与功能级状态

| 分类 / 独立目录 | 已写内容与后端 | 已验证 / 尚未完成 |
| --- | --- | --- |
| 使用统计 `settings/usage` | 原 CostService 账本；7/30/90/今年、模型过滤、汇总与缓存/成本、两年热力图、色阶悬停/锁定、日期选择及键盘、日详情、Kit LineChart、模型统计 | 数据算法/闰年/缺日/未定价、非零账本过滤及热力图键盘选择回归通过；原生空数据已显示。原版双列布局、表格精确视觉、波浪入场及 tooltip spring 未完全复现 |
| 常规 `settings/general` | 工作模式、3 权限预设显隐、allow/ask/deny、4 执行防护、信任撤销、输出风格、打开目标、shell、环境/语言/跟进/审阅/建议、弹窗/听写/通知区块 | 原服务开关及本地偏好真实控件回归通过；状态处理与区块渲染分文件。全局语言切换、通知/聊天消费端未迁移；原版未接动作的导入/听写按钮保留文案并禁用说明 |
| 配置 `settings/config` | 沙箱、tool-search/阈值、4 引擎开关/拖动/上下键排序、状态灯/tooltip/测试时间、SearXNG 地址、AnySearch masked key 保存/清除/官网、策略/排序、技能目录/预算/AI 复审/模型、依赖区块 | 原配置持久化、排序/预算控件回归通过。联网测试接原 ChatService/Kernel/审批/取消及持久状态；未用真实 API key 或公网服务验收；原生页面的审批弹窗/取消端到端路径仍待隔离验收。原版 approval/dependencies 仅 UI 状态，未伪装成运行时策略；原版未接打开配置/诊断/重装操作仍无动作 |
| 模型 `settings/models` | 原 HarnessModelService；供应商列表/状态/增改删/普通确认/协议/余额类型/官网/密钥/图标上传；拉取/搜索/虚拟模型列表/激活；模型显示名/容量/协议继承/思考能力/档位 wire/default/format 编辑 | 1500 行隔离注册表验证虚拟渲染、编辑保存、非法输出容量拒绝、激活及供应商编辑通过；未向真实模型服务请求，图片上传与精确原生视觉仍待验收 |
| 个性化 `settings/personalize` | 欢迎名称、自定义指令、记忆开关、跳过工具对话、普通 Dialog 重置；原 SettingsService / KnowledgeService | 保存、标准化、失败值保留和重置 watermark 回归通过；真实控件 Enter 保存/导航回读、32 UTF-16 单位输入约束已接入，切换记忆开关不覆盖未保存指令草稿的回归通过。欢迎前缀/300px 文本区和保存按钮位置恢复；精确文案与全局欢迎语消费仍需核对 |
| Git `settings/git` | 分支前缀、push 确认、批量暂存、自定义指令；独立 model，前缀按原规则标准化 | 保存、重载和前缀控件回归通过；原 WebView localStorage 导入与尚未迁移的 native Git 消费端未完成，不能声称 Git 业务已全面应用 |
| 浏览器 `settings/browser` | 启用/截图/approval、域名黑白名单增删；原服务及统一域名校验 | 失败不覆盖、规范化、真实控件增删通过；approval 下拉的精确展示与跨进程旧 WebView 失效通知仍待对齐 |
| 归档 `settings/archive` | 原 ArchiveService 列表/刷新/恢复/软删除/全部删除、当地时区时间、重进页刷新 | 非空隔离会话的控件恢复、单个软删除、回收后恢复、全部软删除通过；验证归档/回收状态继续阻止运行准入。未操作用户归档；真实窗口非空列表的精确视觉仍待验收 |
| 工作树 `settings/worktree` | 原版刷新入口和空状态 | 原版没有工作树管理接口或刷新业务；本轮不伪造数据与管理成功 |
| 电脑操控 `settings/computer` | 原 Chrome 未连接状态、安装普通 Dialog、原内容与特性 | 原版安装按钮只关闭弹窗，没有实际扩展安装接口；本轮未安装浏览器扩展，不能声称已支持电脑操控 |
| 项目地图调试 `settings/project_map_debug` | 复现 Debug 入口显示开关、保存/重载；隐藏入口同时清 enabled，公共偏好归 `features/project_map` | 状态规则回归通过；原生项目地图面板尚未迁移，尚无实际消费端；旧 localStorage 未导入 |
| 关于 `settings/about` | 保留已有实现 | 既有缺项继续保留；未因本轮改成整页完成 |
| 外观 / 快捷键 / 资源 / MCP / Hooks / SSH 连接 / 环境 | 已完成源码及服务契约盘点，入口和目录保留 | **尚未完成业务迁移**，下一批继续逐项实施，不以通用 JSON 编辑器替代内容 |
| 桌宠 `settings/pet` | 原目录与旧入口保留 | **按用户要求暂缓迁移**，本轮不改其窗口、资源与后端 |

完整原版入口与子组件清单见 [gpui-settings-migration-checklist.md](gpui-settings-migration-checklist.md)。

#### 验证记录

- 先前基线：应用 34/34、组件 2/2 通过；最终应用 **41/41**、组件 **2/2** 通过。真实控件测试覆盖个性化、Git、浏览器、常规、配置、归档、非零统计和 1500 行模型注册表；使用内存数据库 / 临时根 / MemorySecretStore。
- 新增常规与配置测试先暴露真实问题：测试显示设备将超高窗口限制为 1080px，长页面测试需真实滚动；排序手柄补显式焦点绑定与点击聚焦。修复后相关 5/5 控件测试通过，没有绕过事件处理直接改状态。
- 配置排序进一步改为按 engine id 保留元素与 FocusHandle；连续两次上下键排序后焦点仍跟随同一引擎，回归通过。个性化补 welcome Enter / 32 单位约束及未保存指令草稿保护；保存按钮恢复右侧自然宽度。
- 原 Tauri `workspace_browser::tests` 3/3 已通过。旧 `pnpm exec tsc --noEmit` 已通过；完整 `pnpm build` 被既有 plugin logos 库存 9 与预期 10 不匹配阻塞，未修改无关库存；单独 `pnpm exec vite build` **通过（4m17s）**，保留既有 externalized module / chunk size 提示。
- 根 `cargo test --workspace --offline` 最初缺 aws-lc-rs 1.19.0 缓存；locked 在线补齐后 `-j 2` 因 Windows mmap 页面文件不足（1455）失败。再用 locked/offline `-j 1` 越过 CLI 编译后，停在已有 `subagent_resume_tests.rs:449` 的 TrackedSubagent 初始化缺少 view 字段（E0063）。该测试文件未改，未把全量测试写成通过。已另行验证本轮相关 AppCore 集成测试，见下表。
- 首次 clippy 发现 Copy 类型多余 clone 和测试默认值字段重赋值，已修正；GPUI workspace `--all-targets ... -- -D warnings` 通过，最终收尾检查通过。共享变更三个文件的显式 rustfmt --check 通过，未对无关 path crates 执行全量格式化。
- 历史 LNK4098 / AccessKit 退出、跨 DPI、长期运行和全局语言/主题缺项保留。正式入口切换仍为 0，旧前端删除仍为 0。

#### 原生窗口验收

使用 `.tmp/gpui-migration-r013/user-data` 隔离根重建启动。确认默认三边收起无恢复舌片，配置页四引擎与状态/地址/策略区域可滚动显示，模型两供应商与嵌入图标、配置弹窗和 Esc 关闭可用，模型页分类栏收起后回收空间；最终个性化欢迎前缀、300px 指令编辑区及右侧自然宽度保存按钮已显示。原生布局、控件测试与正式入口切换分开记录。

本机证据：`.tmp/gpui-migration-r013/no-restore-tabs.png`、`config-search.png`、`provider-editor.png`、`models-sidebar-collapsed.png`、`personalize-final.png`；截图位于忽略目录，未提交产物，未输入真实凭据或自动调用公网模型、SSH、PTY、安装器。

依赖沿用当前锁定图：image 0.25.10、base64 0.22.1 用于供应商本地图片校验/编码，读取包元数据确认 MIT OR Apache-2.0。超过 1MB/非四种格式/解码失败拒绝；配置和 API key 不进入图片资源。图表继续使用已有 Kit，无新增 Plotters/GPU 绘制框架。

#### 最终验证收尾

| 检查 | 实际结果 |
| --- | --- |
| GPUI scoped `cargo fmt ... -- --check` / 共享三个文件显式 `rustfmt --check` / staged diff check | 通过 |
| GPUI `cargo test ... --workspace --locked --offline -j 2` | 应用 41/41、Arc 组件 2/2 通过 |
| GPUI `cargo clippy ... --workspace --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| 原生隔离窗口 | 重建启动及以上页面/弹窗/收纳检查通过；最终预览保留在个性化页 |
| AppCore 模型集成 | 复用本轮根 workspace 构建、晚于共享源码变更生成的 `harness_model_service-50afcedccced907c.exe`，直接执行 27/27 通过；随后停止重复的默认 feature 构建以释放构建锁 |
| `cargo test -p deepagent-app-core --features web --test web_search_status --locked --offline -j 2` | 1/1 通过（真实执行，非 0 项）；loopback 服务验证成功/失败状态跨重开持久化及配置变更后的过期结果拒绝，无公网模型请求 |
| 原 Tauri 浏览器专项 / 旧 TypeScript | 原先本轮已跑 3/3 及 `tsc --noEmit` 通过，共享桥接源码未再改动 |
| 旧前端 `pnpm exec vite build` | 通过，4m17s；完整 pnpm build 仍被原有插件图标 9/10 断言阻塞 |
| 根 workspace 全量测试 | 未通过：第一次 Windows 1455；单并发重试停在原有 subagent_resume_tests.rs:449 缺少 view 字段，未修改该无关测试 |

本批只作已验证的迁移检查点提交；没有宣称七类未完成设置、桌宠、终端/画布、生产入口或全量稳定性已经交付。

## 下一批准确入口

用户已授权逐页迁移全部设置（桌宠暂缓），继续快捷键、资源、MCP、Hooks、SSH 连接与环境的真实内容和原后端，并补 R014 外观缺项；同时补 R013 已写分类的视觉、动效和消费端缺口。F01～F05/N02/C00 保留各自边界，不另造运行链。关于页 A04/A09、实机分隔条拖动等已有缺项保留。终端 T01 和画布 C01 仍先做隔离探针，通过前不切换旧显示区。每次提交记录实测，不把计划勾成完成。


## R014 · 外观设置与公共主题层（2026-11-28）

本批只推进外观设置及它需要的公共主题消费；保留 React/Tauri，桌宠继续暂缓。原生设置通过已有 `backend::Services` / `DocumentStore` 保存到 `native_ui_preferences_v1/appearance`，没有另建数据库或运行链。以下功能属于预览检查点，正式入口切换仍为 0。

| 功能 | 本批实现 | 未完成 / 差异 |
| --- | --- | --- |
| 路由与目录 | appearance 独立目录；view、theme_section、presets、preview、background、dialogs、extras 分文件；总路由挂载；复用 Arc 分类栏收纳 | 不更改其他设置分类的业务 |
| 明暗模式 | 浅色 / 深色 / 系统，观察系统 appearance；同一公共主题状态更新导航、标题栏、页面、Kit 控件和独立窗口配色 | 原 480ms 圆形揭示、180ms 颜色渐变尚未复现；不能称为完整动效等价 |
| 配色 | 构建期提取原 17 套方案，菜单带三色卡及勾选；三项 Kit ColorPicker；低于 4.5:1 显示普通文字提示；对比度投影到派生 token | 代码预览保留五行、行号和强调区；精确语法配色仍待对齐；翻页原无动作，明确禁用 |
| 方案管理 | 保存、重命名、删除与两种明暗独立状态；普通 Kit Dialog；成功 Notification；删除当前方案回退 Codex | 没有 Alert/AlertDialog 或系统阻塞 prompt；旧 WebView localStorage 尚未自动导入 |
| 主题分享 | 复用 `deepagent-theme:v1:` 格式；导入只追加、重名加序号、错误不覆盖当前方案；复制后读回检查及 1.5 秒反馈 | fixtures 由实际执行原 TypeScript 分享/字体/色彩/壁纸函数生成，生产程序不依赖 Node |
| 字体与透明侧栏 | 原 UI 六项 / 代码五项；注册原内置字体；保留 useTheme.ts 的“方案覆盖优先，否则共享偏好”边界；透明开关作用原生背景 | Windows 使用 Kit Blurred，原版为 Tauri Mica，材质并非逐像素等价；系统字体选择在 Windows 验证，其他平台待验收 |
| 壁纸 | 本地选择、拖入、预览、更换、移除、强度实时预览/手势结束保存；PNG/JPEG/WebP，10MB 文件、1MB dataURL、2560/1920/1280 缩放上限；解码限额、EXIF 方向、透明 alpha；单连续背景层；画布独立窗口禁用 | 复用 image 0.25.10 的无损 WebP 编码，原浏览器是 WebP quality .82，因此部分高熵图片可能更早触发体积拒绝；文件选择器和真实 Explorer 拖入尚未实机验收 |
| 壁纸可读性 | 原 64×64 取样与 4.5 对比度保护，caption/card/popover/code 分别按原 0/48/62/76% 最小底色；0% 恢复不透明内容；主输入区、卡片及所有既有普通 Dialog 通过公共材质适配 | 原 CSS 嵌套 inset 18%、小浮层 backdrop blur、外观背景/主题组合卡片的精确层次仍待逐像素对齐 |
| 其余选项 | 保留指针、减少动效、14/12 px 只读字号、颜色或 +/- 差异标记的全部内容；减少动效已连接 GPUI / Arc 的 reduce_motion | 指针和差异标记与旧版一样为会话内选择，未伪造显示消费；减少动效“系统”取进入页面时偏好，系统偏好实时变化尚未接入 |
| 持久化与响应 | 后台加载/校验/保存，串行写入合并后续颜色编辑；滑块不逐帧写盘；失败恢复最后保存值；图片按最新强度在后台合并渲染并缓存，dataURL 用 Arc 共享，渲染不反复解码 | 重启保存已验证；跨进程同时修改及旧 WebView 广播失效通知尚未迁移 |

### 验证

- `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 已通过。
- 首轮 GPUI 应用 46/46，增加 Dialog、壁纸拖动/键盘、字体覆盖边界后 49/49；最终格式、clippy、回归与原生记录见下方收尾表。
- 跨端 fixture 测试先暴露思源黑体 CSS family 别名不一致，已修正。比较类型化 Palette，允许 JSON 整数与浮点数表达同一 contrast 值，不改变协议。
- 回归包含旧分享字符串往返、两明暗隔离、无效导入不覆盖、方案删除回退、壁纸限制/alpha/BGRA、原函数对比度、实际模式按钮/滑块/键盘/导入弹窗/复制反馈、共享 DocumentStore 重载。保存失败覆盖校验失败和隔离 SQLite 写入失败后回退/重试。
- 实机首轮发现壁纸下主输入区缺少底色，已按原 `themeBackground.css` 修正公共材质，普通 Dialog 显式设置可读底色，避免继承透明窗口根。
- 使用 `.tmp/gpui-migration-r014/user-data`，仅合成图片和验收方案；没有读取真实凭据或启动模型、SSH、PTY、安装器。真实窗口检查了明暗、色卡菜单、颜色编辑、保存方案 Dialog/Notification、滚动与分类栏收纳、最终壁纸拖动至0%及恢复60%（数据库读回60%），并重启读取已保存主题。壁纸 fixture 通过隔离数据库预置，不触碰用户图片。
- 本轮仅修改 GPUI 原生入口和迁移文档，未修改共享后端协议或旧前端类型；未重跑旧 Tauri/Vite/根 workspace，R013 中既有的根测试和插件图标库存失败继续保留，不能当作已修复。

### 依赖依据

- 沿用锁定 Kit 0.11.0、image 0.25.10 和 base64；本批不引入额外 UI/渲染框架。
- 仅构建时新增 [woff2-patched 0.4.0](https://docs.rs/woff2-patched/0.4.0/woff2_patched/)（Apache-2.0）和 [ttf-parser 0.25.1](https://docs.rs/ttf-parser/0.25.1/ttf_parser/)（MIT OR Apache-2.0）。已核对锁定源码与 Cargo 元数据；全部原有 WOFF2 资源转换成功，使用真实 OpenType family 注册，不安装系统字体。转换器对少见 WOFF2 transform 的支持范围限制仍以其上游说明为准。
- Windows Kit 的 `set_background_appearance`、系统 appearance 观察、字体注册、Slider Change/Release 和 ColorPicker Change 均从锁定依赖源码核对。

剩余分类仍为 Shortcuts、Resources、MCP、Hooks、Connections、Env；桌宠暂缓。终端/画布的显示内核和业务仍未迁移，不把外观主题接入写成这些区域已完成。


### R014 最终收尾

| 检查 | 实际结果 |
| --- | --- |
| scoped `cargo fmt ... -- --check` | 通过 |
| GPUI workspace `cargo test ... --workspace --locked --offline -j 2` | 应用 **49/49**、Arc **2/2** 通过；最终含材质/0% 与 SQLite 写入失败回退回归 |
| GPUI workspace `cargo clippy ... --all-targets ... -- -D warnings` | 通过 |
| 最终隔离原生重建 | 通过；保留既有 LNK4098 链接提示，没有修改链接器全局选项 |
| 原生壁纸/主题 | 重启恢复自定义方案；连续背景与主输入区半透明底色、设置跨页、方案菜单/颜色/普通 Dialog 已检查；证据在忽略目录 `.tmp/gpui-migration-r014/` |
| 未执行 | 未对真实用户数据、旧前端/根 workspace、真实 Explorer 拖放、跨 DPI、长期运行或 OS 透明效果逐像素对比验收；不以代码/控件测试替代这些结果 |

正式切换仍为 0，旧目录未删除；桌宠维持暂缓。未完成类别与具体缺项继续保留在本台账与核对表。


## R015：其余六类设置的内容与服务接入（2026-11-28）

本批继续迁移 Shortcuts、Resources、MCP、Hooks、Connections、Env。每个分类独立目录，页面路由仍只在 `plugins/registry.rs` 注册；Host 仅增加公共快捷键分发。原 Tauri/React 目录和正式入口保留，正式切换仍为 **0**；桌宠暂缓，终端显示内核和无限画布业务不纳入本批完成数。

### 已写入的功能与原服务边界

| 分类 | 本批内容 | 存储 / 原服务 | 尚未完成或保留边界 |
| --- | --- | --- | --- |
| Shortcuts | 从原 TS 定义构建完整命令列表；搜索、录入、冲突解除、清除/恢复默认、保存、失败重试；公共 Host 消费同一绑定 | 既有 DocumentStore 的原生 UI 偏好；不增加快捷键数据库 | 原生目前可执行 6 项：新对话、侧栏、设置、快捷键页、快捷键帮助、会话搜索入口；其余原命令保留展示并标明缺少原生消费端。旧 localStorage 导入、原录入动效仍未完成 |
| Resources | 原分组/图标、搜索、四种筛选、计数与总大小、存储位置、刷新、迁移、下载确认/进度/取消/重试、定位与卸载确认 | 同一 RuntimeService / RuntimeBroker / 下载器 / 安装台账 / 取消状态；不改系统 PATH | 真实下载、安装器、OS 文件定位和长时间/提交阶段交互尚需专门验收；不以列表能显示认定这些已验证 |
| MCP | 用户/插件列表与来源、只读与冲突说明、开关、添加/编辑/删除、传输方式、动态参数/环境变量、连接测试、状态刷新、工具展开 | 原 McpService 与原配置；编辑保留 cwd、headers、response_limit_bytes 等未在原表单展示的字段 | 首次打开仅加载声明，显式刷新才探测服务器；工具发现/真实服务器生命周期未进行联网验收。编辑名称沿用原版按名称 upsert 的契约 |
| Hooks | 仅新增草稿、JSON 校验/计数/格式化、按事件追加、用户分组删除、插件只读、错误与刷新、第一条 command 测试入口 | SettingsService::hooks_json / set_hooks_json；测试经过原 test_hook_action 生产注册和 dispatch 链 | 测试展示生产调度 outcome/detail/duration；原旧测试接口的完整 stdout/stderr 视图、内置钩子计数及精确卡片展示仍待补齐。验收不执行草稿命令 |
| Connections | 已保存连接列表、新建/编辑/删除普通 Dialog；8 类认证、认证链排序与删除、身份/证书文件选择、默认身份检查、Agent 检查与选择、代理/跳板、主机策略/known_hosts、时序、Agent/X11/旧算法选项；SSH config 预览与应用 | 原 SshService / Rust DTO；共享 SqliteSshConfigStore，原密钥名、加密服务、legacy 导入与 opaque factor ID 保留 | 原生表单、导入和信任页面分项验收；新建/编辑中的 known_hosts 即时预览、完整原展示细节与真实网络交互仍有缺项；未把远程工作台的文件/PTY/传输写成已迁移 |
| Connections：确认与信任 | begin/respond/cancel 原协议；主机指纹确认、仅本次/保存、私钥/键盘交互响应、有效期、同一次已接受 transport 的 echo 测试；信任来源/known_hosts 整份报告、明确确认、撤销、轮换、审计、提交收据 | 原 route-bound trust store / challenge registry / host audit；不新建审批链或自动接受未知密钥 | 真实 SSH/Agent/主机轮换/X11 测试未运行；仍需真实网络与窗口稳定性验收 |
| Env | 原 8 个示例项目列表→详情→编辑，名称、启动/清理脚本、默认/macOS/Linux/Windows 切换及返回 | 仅页面内状态，与原演示边界一致 | 原 Add project / Add action / Save 没有后端 handler，明确说明并禁用；没有新增脚本执行或伪保存 |

### 公共实现调整

- 将 Tauri 内的 `SqliteSshConfigStore` 移到 AppCore 的 `secret_store/ssh.rs`，两端复用。保留 `ssh_connection_configs` 逻辑密钥名和旧 JSON 导入：加密写入成功后才删除旧文件；UI 不回读密码/私钥正文。
- 将原资源复制迁移 helper 下沉到 `runtime_service/migration.rs`，两端调用同一实现；保留源与已存在目标，拒绝链接/reparse entries 和重叠目录，不另建资源安装逻辑。
- 新增 `PluginService::configured_projection` 只读管理接口。复用现有启用、依赖过滤、manifest loader 和 `project_candidates`；只读声明不准备 runtime.zip、不建立 MCP 连接、不发布 ready tools。设置页使用它显示用户/插件配置，运行请求仍使用原 ready generation，不绕过执行权限边界。
- 普通 Kit 0.11 Dialog 不自动生成确认按钮；本批确认弹窗显式使用统一 footer 和原 Confirm/Cancel action。SSH 编辑表单由 Kit Dialog 统一滚动，保存/取消固定在 footer，避免嵌套滚动区阻断高级字段。未引入 Alert/AlertDialog。
- 按原表单保留代理端点、跳板身份和认证因素的凭据清理交互；切换身份时不会把旧界面口令/证书带入新位置，清除后重新输入的口令可以正确提交。Agent 检查期间锁定选择，避免异步结果混入另一个提供程序。
- 仅增加既有 `deepagent-ssh` 的直接 path 依赖，启用 AppCore 已有 runtimes feature。UI 仍为锁定 GPUI Kit 0.11.0，分栏保持 Arc 适配；没有新建运行时、PTY、事件库、工具注册或取消机制。

### 最终验证与边界

| 检查 | 实际结果 |
| --- | --- |
| scoped `cargo fmt -- --check` 与两个新增 AppCore 文件的 rustfmt 检查 | 通过；没有对根 workspace 运行全量格式化 |
| GPUI workspace `cargo clippy --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| GPUI workspace `cargo test --workspace --locked --offline -j 2` | 应用 **62/62**、Arc **2/2** 通过；最终包含资源搜索可见宽度/真实输入筛选与凭据变更回归 |
| GPUI `cargo build --locked --offline -j 2` | 通过；保留既有 LNK4098 提示，没有修改全局链接器设置 |
| 原 Tauri `cargo test --lib --locked --offline -j 2 ssh_trust_tests` | **11/11** 通过；验证共享适配器的加密重开、只返回凭据存在信息、认证链/代理/跳板/证书/时序、known_hosts 与审计 DTO 兼容 |
| 根 AppCore 定向测试与根 `cargo test --workspace --locked --offline -j 2` | 已尝试；仍在既有 `subagent_runner/subagent_resume_tests.rs:449` 因 `TrackedSubagent` 初始化缺少 `view` 而编译失败，不能记作通过；未修改无关测试夹具及原有重复 path 警告 |
| 原生 Windows 窗口 | 六类页面入口/内容已检查；实测 Ctrl+, 进入设置、快捷键录入与 Escape 取消、MCP 列表/编辑、钩子空草稿的禁用状态、环境列表→详情→编辑与 Windows 平台切换；SSH 高级表单可以滚动到时序/Agent 区域，保存/取消保持固定 |
| 最终资源搜索窗口 | 已确认搜索框可见；真实输入 `Python` 后仅显示 Python 行。原图标、分组、统计和隔离存储位置可见；没有点击下载或安装 |

回归包含：原命令定义构建、绑定冲突/清除/保存重读和输入控件不抢快捷键；MCP 禁用配置的 CRUD/隐藏字段保留/错误不覆盖/插件只读保护；钩子追加、删除、无效与陈旧草稿不覆盖、普通 Dialog 真正确认；资源迁移不覆盖且保留源；SSH 内存 SecretStore 配置 CRUD、opaque factor ID 保留、旧 JSON 在秘密写入失败时保留、表单保存/重开/高级滚动、代理/认证因素更换身份后清理口令与证书，以及清除后重新录入口令。

首次验证暴露并已修正三个边界：设置页误读插件 ready snapshot 导致漏显示（改为只读配置投影）；SSH 弹窗嵌套滚动使高级字段无法到达（改为 Kit Dialog 单一滚动与固定 footer）；资源搜索在横向 flex 中被压成零宽度（补显式宽度/换行约束及实际输入回归）。所有修正均在上述最终回归范围内。

原生操作使用 `.tmp/gpui-migration-r015/user-data`；控件/服务测试使用独立临时库与 MemorySecretStore。没有连接真实模型、SSH、PTY，没有检查真实私钥/Agent，没有执行脚本草稿或资源安装器。运行日志位于忽略目录 `.tmp/gpui-r015-*.log`，窗口截图在本次对话的原生验收记录中。最后的隔离预览保留在资源搜索页供查看，不改变正式入口。

**仍未解决的稳定性问题**：Windows 自动化关闭预览时再次出现既有 AccessKit `HRESULT 0x80070578`（无效窗口句柄）异常，详见 `.tmp/gpui-r015-final-window.log`。不据本批功能检查宣称退出稳定性、无自动化时的关闭行为、跨 DPI/IME、长期运行、真实网络与安装器已经通过验收。旧前端 pnpm/Vite 未重跑：本批没有修改 TypeScript/React 或 Tauri command/事件 DTO，原 Tauri Rust 兼容性由上述 11 项测试验证。

本批状态为**六类内容已接入、列明功能通过预览验证，仍有表中缺项**；没有任何页面记为正式切换或整页完成。桌宠继续暂缓，终端显示内核、无限画布与远程工作台业务仍按独立条目推进。


## R016：使用统计页按旧版布局优化（2026-11-28）

本批只调整 `settings/usage/`，依据旧版 `UsageSettings.tsx`、`UsageSettings.css`、`UsageTrendChart.tsx`、`activity-heatmap.tsx` 及用户提供的两张旧版截图。保留 CostService 的同一用量账本、日期范围、时区、模型过滤和既有设置插件路由；未修改其他设置页、Tauri/React 目录或正式入口，正式切换仍为 **0**。

### 本批已写入

| 区域 | 对齐旧版的布局 / 交互 |
| --- | --- |
| 页面与筛选 | 移除该页原有 760px 居中窄列限制；按内容插槽宽度铺开，40px 外边距；标题/说明、分段时间筛选、右侧模型下拉、日期与时区分层排列。选中时间段使用抬高底色；图标使用 Kit 真实图标 |
| 统计与年度卡片 | 当前范围累计用量在左，活跃天数、日均消耗、缓存命中率、预估成本横排在右；空间不足时换行。年度标题/说明和年份下拉位于热力图上方，底部保留年度汇总与说明 |
| 热力图 | 恢复旧版五档灰绿色、4px 格间距；按内容区宽度放大格子，最小画布 650px，窄区内横向滚动。保留日期点击、禁用未来日期、单一 Tab 停靠点、箭头跨日/跨周和 Enter 选择、图例悬停预览/点击固定/再次取消；日期提示与底部读数包含星期 |
| 下方分栏 | 正常宽度为左 240px 日期详情卡 + 右侧弹性趋势/模型卡、间隔 20px；内容宽度 ≤740px 时左侧 210px、间隔 16px；≤480px 时改为纵排。复用原设置外壳及 Arc 侧栏，不增加第二套收纳状态 |
| 日期详情 | 使用淡色底和紧凑的键值行；保留输入、输出、其中缓存命中、命中率、未命中、缓存写入和 USD 成本；无记录日仍有说明 |
| 趋势 | Kit AreaChart 绘制线性折线、淡色面积、悬停提示与其原生出现效果；横向实线网格、右侧五档数值刻度、下方日期刻度；今年按月，其余按日，右上角显示范围总量 |
| 模型明细 | 以 Kit Table 呈现八列，不再用斜线拼接数值；按范围用量降序，数值右对齐；公共横向滚动保持表头与内容列对齐，数据行单独纵向滚动、表头保持可见，包含空范围提示 |
| 数字格式 | 按旧 `formatTokens`/`formatUsd` 恢复 k/M、去尾 .0、999500 → 1M、美元小额精度、≈/≥ 与未定价提示；日均先四舍五入。显示缩写不改变账本或用于回归的精确读数 |

实现拆分为同一分类目录内的 `view.rs`（状态、加载、筛选和布局组合）、`calendar.rs`（日历交互）、`presentation.rs`（统计、详情与模型表）、`trend.rs`（趋势图）、`format.rs`（显示格式）；没有把多个设置页面放进一个文件。公共 `settings/controls.rs` 最终没有内容改动。

组件签名已核对本地锁定的 GPUI Kit / gpui-component 0.11.0 源码：Button、DropdownMenu、Table、AreaChart。UIArc 的具体组件源码本批未取得（网页请求 403，检索服务 503）；本批 Rust 视觉实现依据本仓库旧版，不新增依赖。右侧趋势刻度与基于实际插槽宽度的布局探针属于**本地设计**：Kit 当前 AreaChart 只有纵轴显示开关/内外位置，没有左右切换接口，因此由本页提供共用明确数值域的右轴与日期标签，Kit 继续负责曲线、网格和交互，不修改或复制第三方图表内核。

### 验证与保留边界

- 修改前在既有真实账本控件回归中增加分栏断言，确认旧实现缺少左右布局；修改后保留非零账本、模型筛选、日历点击/键盘回归，增加 640px / 1440px 窗口响应式布局、热力图宽度及右侧数值轴位置检查。
- 格式边界回归覆盖 999 / 1000 / 999499 / 999500、百万缩写、小额美元、闰日星期、零数据和大峰值的图表数值域。

| 检查 | 实际结果 |
| --- | --- |
| scoped `cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml -p deepagent-desktop-gpui -p arc-resizable -- --check` | 通过；未对根 workspace 全量格式化 |
| GPUI workspace `cargo clippy --all-targets --locked --offline -j 2 -- -D warnings` | 通过 |
| GPUI workspace `cargo test --workspace --locked --offline -j 2` | 应用 **63/63**、Arc **2/2** 通过；含宽窄窗口、右轴位置、非零账本、筛选和日历键盘回归 |
| GPUI `cargo build --locked --offline -j 2` | 通过；保留既有 LNK4098 提示，未改变链接器设置 |
| 最后的日历 k/M 文案对齐 | Clippy、**4/4** 使用统计定向回归、重建通过；最终原生窗口已确认选中日期和详情同时显示 30.4M，保留精确账本读数 |
| 原生 Windows 窗口 | 独立预览中已检查标题/筛选层次、横排统计、绿色热力图、年份下拉切换至上一年并选择 12/31、切回本年、非零日期点击与详情联动、下方左右布局、趋势右侧五档刻度、模型表横向滚动到 USD 列、纵向滚动后表头保持可见；侧栏收起后热力图随可用宽度扩展 |
| 未执行 | 根 Rust workspace / 原 Tauri、pnpm/Vite 未重跑：本批仅原生展示层，无 command、DTO、持久化或共享服务变更。原生窗口拖拽未成功调整尺寸，窄宽响应式由真实 GPUI 控件测试的 640px / 1440px 窗口覆盖；本轮没有完成原生深色、跨 DPI/IME、触屏、长期运行与退出稳定性验收 |

- 原生检查使用 `.tmp/gpui-migration-r016/user-data` 独立库，预置 12 个合成模型 / 108 条用量记录；正式用户账本、密钥、SSH、PTY 和模型接口均不作为验证输入。日志在 `.tmp/gpui-r016-*.log`。
- **未完成的精确动效**：旧热力图按列/行延迟的 350ms 入场波纹、旧共享 tooltip 的弹簧跟随尚未复刻；现在使用 Kit 标准提示。图例键盘聚焦预览与逐像素/DPI/高对比度验收仍需补齐；不得据此将整页标记为完整复现或正式替换。
- 桌宠继续暂缓；终端显示内核、无限画布及其他设置页的精确 UI 不在本批范围。

交付预览保留在使用统计页，使用上述隔离合成账本。未将合成数据写入正式数据目录。


## R017：设置页公共性能瓶颈与统计渲染优化（2026-11-28）

用户反馈统计页及其他设置响应慢。本轮以同机内存账本 365 天 × 12 个模型、4380 条记录复现，并保留优化前/中间/最终测量。完整方法、CPU 时间表和限制见 [设置页性能调查](gpui-settings-performance.md)。

- 公共 SettingsFrame 将已保留的页面实体接到 GPUI `.cached` 子树边界；重新激活仍从原服务刷新，并通知目标页加载状态。未变化时复用；真实通知、主题、几何尺寸和子控件变动继续失效，没有通过停止刷新保持旧数据。
- 使用统计新增同目录 `projection.rs`：账本 revision / 日期范围 / 年份 / 模型键控制单份不可变投影；模型累计改为单遍聚合。日期选择、悬停、滚动、尺寸变化复用聚合，保持原 CostService 与计数规则。
- 年度格子改用 Kit 自带 Base Button，去掉完整按钮中无用的空内容层与变体处理；仍是原生按钮，保留绿色、选中/悬停/焦点边框、原 Tooltip、日期点击、单一 Tab 停靠点、方向键和 Enter，以及未来日期禁用。
- 独立 Cargo workspace 仅优化本应用 UI、GPUI/Arc 包；不改后端开发配置、旧 Tauri/React、数据契约、权限和正式入口。保持现有动效设置，不以关闭动画测量真实窗口。首次优化构建较慢。
- 增加默认关闭的 CPU 内容帧诊断，以及手动运行的 ignored 性能基准；没有持久化遥测或用户内容日志。

同脚本较快一轮 CPU p50：统计强制帧 **107.54 → 15.36ms**，未变化帧 **106.58 → 3.73ms**；图例悬停多帧 **220.00 → 31.86ms**，时间段点击多帧 **435.88 → 65.74ms**。最后平面布局一轮受运行波动，统计强制帧 **37.30ms**、未变化帧 **8.28ms**、悬停 **76.13ms**、点击 **154.67ms**，常规/关于/外观/配置强制帧 **5.28–14.05ms**；完整报告保留各轮实际结果，不只选取最快样本。测试助手会强制刷新并记录观察数据，这些数字不等于 GPU FPS、真实完整输入延迟或每次点击的一帧。

最终 Clippy `-D warnings` 通过；GPUI workspace 应用 **65/65**、Arc **2/2** 通过，1 项性能基准默认 ignored、已单独运行通过。新增回归检查未变化页面不重渲染、页面通知可正确失效、筛选只重建一次投影，以及单遍累计/缓存输入/未定价成本的语义一致性；原全部设置、日历键盘、模型过滤、宽窄布局、主题及 Arc 动画回归仍通过。

原生构建通过（保留既有 LNK4098），隔离库 4380 条合成记录验收：范围切换、日期点击/Tooltip、箭头加 Enter、详情更新及侧栏动画/宽度适配正常。年度格子使用平面坐标，减少嵌套 Flex；侧栏收纳场景 27 帧内容 CPU p50 **6.822ms**、p95 **37.828ms**、max **40.602ms**，仍有动态布局慢帧，未宣称持续满帧。用户表示本轮差不多后停止继续调优，撤回尚未完成的应用 opt-level=3 实验，保留应用 1 / UI 依赖 2 的已验证配置；预览已关闭，不继续后台测量。最终配置的 65 项应用 / 2 项 Arc 回归及构建此前已经通过；尝试收尾重跑时碰到另一进程 `cargo run` 的构建锁，已停止本轮等待，不影响用户正在运行的构建。未把本次未执行的重跑记为通过。R016 的精确热力图入场/共享提示框弹簧动效仍未补齐，正式切换仍为 **0**；桌宠、终端显示内核与无限画布业务不在本轮范围。


## R018：模型统计表铺满与滚轮方向修复（2026-11-28）

范围仅 `settings/usage/` 的模型明细。用户截图指出宽卡片右侧留白，普通上下滚轮却触发横向位移。

- 根因：原表内容宽度被固定为列宽总和 **850px**；宽卡片没有把多余空间分配给列。外层仅 `overflow_x_scroll`，而锁定 GPUI `gpui-pre 0.3.14/elements/div.rs::paint_scroll_listener` 默认会将 y delta 映射到唯一可滚动的 x 轴，内层纵向滚动还可能继续冒泡。
- 修复：模型表移入同目录 `model_table.rs`，继续使用 Kit Table。内容 `w_full + min_w(850)`，表头与数据行按同一列宽比例展开，保留每列最小宽度；宽卡片填满，窄卡片按需横向滚动。
- 两个原生 ScrollHandle 通过窗口 keyed state 保留，横/纵两层分别 `restrict_scroll_to_axis`，阻止轴向自动转换。可滚动的数据行消费纵向事件，避免同时推动外层页面；没有纵向溢出时允许页面继续滚动。横向事件只移动共享横向容器，固定表头与行保持列对齐，不改变纵向位置。
- Windows 已在 `gpui-pre-windows 0.3.14/events.rs::handle_mouse_wheel_msg` 将 Shift+纵向滚轮转换为 x delta；本页保留这一系统行为及原生横向设备输入，没有手写鼠标滚轮协议或修改 GPUI 依赖。
- 新增独立 Kit 控件回归：宽窗口填满、窄窗口普通滚轮纵向且 x 不变、原生 Shift 事件横向且 y 不变、表头/行横向一致及纵向表头固定。

独立验证 Clippy `-D warnings` 已通过；GPUI workspace 应用 **67/67**、Arc **2/2** 通过（1 项性能基准仍为 ignored）。新增两项控件测试覆盖宽表格、普通纵向滚动、Shift 横向、宽屏无溢出时不推动页面及固定表头/列同步。隔离原生程序构建通过（保留既有 LNK4098）。40 个合成模型的原生窗口检查通过：最大化时八列填满趋势卡片；恢复较窄窗口后出现横向溢出，普通上下滚轮仍只推动数据行（首行 fixture-model-06 → fixture-model-11），表头/趋势/页面位置不变；横向滚轮移至成本列，首行与纵向位置保持不变。物理 Shift+滚轮的 Windows 映射依据锁定平台源码；对应修饰键事件由控件回归验证，原生自动化分别验证纵向与横向输入，不将它描述成物理按键手测。

验证数据位于 `.tmp/gpui-migration-r018/user-data`，仅有 40 条合成用量；日志为 `.tmp/gpui-r018-isolated-clippy.log`、`gpui-r018-workspace-tests-final.log`、`gpui-r018-build-final.log` 与 `gpui-r018-native.log`。独立验证程序使用不同二进制名称与窗口标题，已关闭；没有关闭用户运行的原桌面窗口。scoped fmt 与 diff 检查通过。当前工作区有并行常规设置改动，最初整体 Clippy 在其 `general/sections.rs`、`general/view.rs`、`controls.rs` 的编译错误处中断。本轮不覆盖这些文件；使用忽略目录 `.tmp/gpui-r018-checkout` 的独立应用源码副本验证，只叠加本轮 usage 修改，其余应用源码取已提交基线；path 依赖仍指向当前原核心 crate。未删除旧前端、未改后端/权限/数据契约，正式切换仍为 **0**。

## R019：移除使用统计页额外的刷新按钮（2026-11-28）

用户指出底部整行“刷新”不属于旧版设计。该按钮原本只是再次调用现有 CostService 加载方法，并无独立业务；旧 React `UsageSettings.tsx` 没有这个入口。已从 `usage/view.rs` 移除按钮及其布局节点，保留计数说明和正常底部留白。首次挂载和重新进入分类仍调用原有自动加载；仅加载失败时在错误信息旁显示“重试”，加载中禁用，成功后随错误信息一并消失。未增加新接口、定时器或第二套数据状态。

既有非零账本控件回归增加正常页面不存在刷新/重试入口的检查；其他设置页面、后端和原前端不在本轮修改范围，正式切换仍为 **0**。

验证：新断言在旧实现上实际失败于 `usage-reload` 仍存在；叠加修复后的 GPUI workspace 应用 **67/67**、Arc **2/2** 通过，1 项性能基准保持 ignored。scoped fmt、diff 检查及原生构建通过（保留既有 LNK4098 提示）。沿用 R018 独立源码副本，仅同步本轮 `usage/view.rs` 与既有控件回归，避免混入并行常规设置修改；复制文件保留旧修改时间曾导致 Cargo 复用旧测试二进制，刷新副本时间戳后已确认重新编译并通过，最终结果取 `gpui-r019-tests-final.log`。原生窗口使用 R018 的 40 个合成模型隔离账本，进入页自动读出 48k Token，滚到底后确认统计说明下没有刷新按钮及其整行布局。日志位于忽略目录 `.tmp/gpui-r019-*.log`；未重跑原 Tauri/pnpm、真实接口及加载失败的原生操作，失败重试路径沿用既有加载方法。本轮无共享接口、存储或权限变更。

## R020：外观设置细节对齐（2026-11-28）

依据用户两张旧版截图及原 `AppearanceThemeSection.tsx`、`AppearanceBackgroundSection.tsx`、`themeFonts.ts`、`themeBackground.ts`。范围为原生外观分类及其唯一主题 Controller；保留旧 Tauri/React，未改共享服务、模型、权限或正式入口。

| 区域 | 本轮实现 |
| --- | --- |
| 页面 | 700px 居中内容列、背景图卡/主题卡/其他选项三段；去掉常驻说明小字、重新加载及无动作预览翻页；加载错误仍显示错误和重试，低对比度警告与删除确认保留 |
| 内置方案 | 延续构建时提取的原 17 套方案，明暗模式各自过滤；选择入口展示色块，弹出列表保留选中态；导入/复制和编辑后保存保留，自定义方案的重命名/删除收进方案菜单 |
| 字体 | 延续原 UI 6 项、代码 5 项（均含系统），字体文件随应用嵌入并以真实 OpenType family 注册；下拉框固定 200px，选择后由统一主题更新，保留明暗方案字体覆盖规则 |
| 背景图 | 同一卡片完成选择、拖入、预览、图片内替换/删除；预览显示原图，不跟强度消失。背景层继续使用原有强度算法：s/100 透明度与 RGB 亮度同步，0 恢复原主题，100 原图。原图预览缓存由后台解码时一次生成，拖动不重新解码图片 |
| 其他选项 | 指针、减少动效、差异标记不再只是页面局部变量，写入原 `appearance` 文档；UI/代码字号可用 Kit NumberInput 编辑，范围 10–24，Enter/失焦保存，接入 Kit 根字号和等宽字号。没有新增保存按钮 |
| 减少动效 | 使用锁定 Base `set_reduce_motion_preference(System/Reduce/Allow)`，覆盖与恢复系统跟随有明确所有权；窗口激活时重读系统设置，保留现有 Arc 动效消费链 |

新增字号范围与底部偏好持久化属于**本地设计**：旧前端字号为只读，指针/差异/减少动效选项只存组件内存，不能照搬为已经生效的业务。新字段使用同一主题文档的 serde 默认值，旧文档仍可加载；主题分享 v1、schema v2 与现有颜色/字体/背景格式不变。指针已接入本轮调整的外观按钮/开关，尚未覆盖其他页面及全部 Kit 内部控件；差异标记已保存，真实聊天差异视图尚未迁移，因此不宣称其消费端完成。固定像素布局保持既有尺寸，字号影响 Kit 基础排版和代码预览。

锁定源码依据：Kit 0.11.0 ColorPicker、NumberInput、PopupMenu、Button、Slider，Base 0.11.0 减少动效 API，Root 使用 Theme.font_size 设置 rem。没有新增依赖或复制上游控件内核。颜色触发器直接显示已保存的十六进制文本，避免 Kit ColorSelect 内部 HSL→hex 截断造成显示值偏差；仍由 Kit ColorPicker 处理实际选色。精确语法配色、主题圆形揭示与跨 DPI/IME 的既有缺项继续保留，正式切换仍为 **0**。

验证沿用 R018 独立源码副本，本轮只同步外观分类、图标、主题 Controller/模型/预览缓存与相关回归，其余应用源码为已提交基线，核心 path 依赖仍指向当前仓库；未混入并行修改的常规设置、公共 controls 和 theme/tokens。首次新增控件回归在超高测试窗中点击屏外入口失败，改为真实滚动到目标后检查；失败上传的等待改为检查带名称的替换按钮恢复，避免把未暴露的 disabled 属性当成功依据。GPUI workspace 应用 **71/71**、Arc **2/2** 通过，1 项性能基准 ignored，见 `.tmp/gpui-r020-tests-verified.log`。Clippy `-D warnings` 与 scoped fmt/diff 检查通过。回归覆盖方案/字体菜单实际选择、字体全局生效、底部设置输入/保存/重读、减少动效开启/关闭、旧文档兼容、上传取消/替换/失败保留/删除及原有强度/对比度键盘和拖动。

独立原生构建通过（保留既有 LNK4098），使用 `.tmp/gpui-migration-r020/user-data` 合成账本与合成渐变图片。已检查 700px 居中布局、图片内操作、0% 原图预览仍可见、50%/100% 背景层明暗/透明度变化、Home 回到 0% 恢复主题、浅色内置列表/色块及 Absolutely 切换、UI 字体完整菜单及 Inter 即时应用、底部五项展示与无常驻重新加载。最后下拉箭头/底色和精确 hex 文案调整后，Clippy 与 **8/8** 外观定向回归通过（`.tmp/gpui-r020-clippy-final.log`、`gpui-r020-appearance-final.log`）。自动化关闭独立窗口再次出现既有 AccessKit `0x80070578` 无效句柄异常，见 `.tmp/gpui-r020-native.log`，退出稳定性未通过；未操作用户原有窗口、真实凭据或网络接口。原 Tauri/pnpm、跨 DPI/IME、物理拖入文件和 OS 设置实时更改未重测。

最终重建与原生复验也已通过显示检查：主题和字体下拉入口均有底色及箭头，强调色与代码预览一致显示 `#7C3AED`；重启后保留先前选择的 Absolutely / Inter / 0% 强度与原图预览。最终构建日志 `.tmp/gpui-r020-build-final.log`，窗口日志 `.tmp/gpui-r020-native-final.log`。独立窗口已关闭，最终关闭时仍复现上述 AccessKit 异常，未将退出稳定性记为通过。

## R021：外观页使用 Arc-rs 源码控件（2026-11-28）

用户要求截图中的按钮/选择/选色使用 Arc-rs，保留上游样式与动效，背景图强度明确使用滑块。查证上游仓库 HEAD 并锁定 `994c81e01037181f8cf0800544b71c3219541d23`：`arc-ui` 已包含所需组件，依赖 GPUI Kit `=0.11.0`，许可 MIT。直接通过 Cargo Git/rev 接入源码，没有假定 crates.io 已发布 SDK。现有分栏适配的动画/token 依赖同步该提交，Cargo.lock 只保留一份 Arc 动画/token 来源，分栏实现仍保留原双轴适配。

| 页面功能 | 具体接入 |
| --- | --- |
| 保存方案/导入/复制/图片操作/重试/设置弹窗按钮 | 真正的 `arc_ui::Button`，使用原变体、尺寸、按压缩放、标签宽度/内容动效；复制仍读回剪贴板验证，保留 1.5 秒反馈与原业务链 |
| 主题方案、UI/代码字体 | `MorphSelect`，隐藏重复标签，保留变形弹层、悬停滑动高亮、选中标签飞入/收起及键盘操作；方案入口旁保留当前色块，自定义重命名/删除仍打开普通 Dialog |
| 三色编辑 | Arc `ColorPicker` 原始色块/展开选色面板与饱和度/亮度/色相交互，移除旧页 ColorPickerState 和订阅；选色直接应用/保存原主题 |
| 背景强度/对比度 | Arc `Slider`，保留轨道/滑块、点按弹簧、拖动跟随、边界阻尼、松手落点、数值气泡和数字滚动；change 接旧 preview，commit 接旧 commit_preview，删除旧 SliderState 与订阅 |
| 主题模式/减少动效/差异标记、半透明/指针开关 | 使用上游 SegmentedControl/Switch 的滑动选中块、开关弹簧/按压拉伸；设置数据仍归原主题 Controller |

`src/theme/arc.rs` 将同一主题语义色单向投影到 ArcTheme，不另存主题、不另造动画。上游组件源码不修改；字号输入仍为既有 Kit NumberInput，设置确认仍为普通 Dialog，通知不使用 Alert。上游 ColorPicker 可返回透明色而旧主题协议仅保存不透明六位 RGB，本地桥接按当前背景合成，保持旧协议兼容并补边界测试。控件映射、来源、许可、精确适配与保留限制见 [Arc 接入记录](gpui-arc-controls.md)。Arc 控件采用上游鼠标样式，指针偏好仍只是保存值；真实差异消费端、跨 DPI/IME、退出稳定性继续保留缺项。正式切换仍为 **0**。

scoped fmt 与 Clippy `-D warnings` 通过。独立验证 GPUI workspace 应用 **73/73**、Arc 分栏 **2/2** 通过，1 项性能基准保持 ignored；在真实 Arc 控件上重跑菜单选择、键盘改色与语义色同步、颜色协议、滑块拖动/键盘/保存重读、字号、图片与全部原有分栏回归。使用 R018 独立源码副本同步本轮文件与新 Cargo 依赖，保留当前核心 path 依赖，未混入并行常规设置/公共 controls/theme tokens 改动。日志 `.tmp/gpui-r021-fetch.log`、`gpui-r021-clippy-final.log`、`gpui-r021-tests.log`。

原生构建通过（既有 LNK4098 提示保留），日志 `.tmp/gpui-r021-build.log`。隔离预览继续使用 R020 的合成渐变图片/账本，已实际检查：Arc 圆角按钮与色块、主题模式分段块、背景强度滑块真实拖至 52% 后透明度/亮度同步、Home 归零及数值气泡、MorphSelect 主题展开/选中/收起并切回 Codex、字体菜单展开/Escape、ColorPicker 色相修改为 `#6C33FF` 后主题/预览实时更新、Done 收起以及底部 Arc 开关/分段/对比度布局。窗口保留在外观页供查看，未读写正式用户数据；未重跑原 Tauri/pnpm、实际网络、DPI/IME、帧率基准或退出稳定性。

本批观察到的**上游显示边界**：MorphSelect 当前只向下展开，接近窗口底部时菜单可能被视口裁切，需要滚动页面；紧凑触发器的部分中文（如“系统”“自定义”）会出现省略。交互可用，不据此宣称逐像素/所有窗口位置均验收完成；此轮保留上游源码，未通过空格补宽、隐藏其他文字或另写弹层动画掩盖这些边界。原生记录见本次窗口截图及 `.tmp/gpui-r021-native.log`。

## R022：以原 Tauri 交互纠正外观页（2026-11-28）

用户指出 R021 直接套用 Arc 展示页的胶囊外形、内联选色展开和小上传按钮不符合旧版复现，同时反馈普通点击/输入会闪动。重新核对原 `AppearanceThemeSection.tsx`、`AppearanceBackgroundSection.tsx`、`shadcn/arc/color-picker.module.css`、`color-picker.tsx`、`arc/file-dropzone/file-dropzone.tsx` 与锁定 Arc 源码。

| 功能 | 本轮调整 |
| --- | --- |
| 三处选色 | 32px 圆角矩形入口、22px 色块与 hex；触发器始终保留在行内，面板进入浮层，末端对齐并翻转/限制到视口；点击外部、Escape、Done 关闭；保留 Arc 二维选色、色相/透明度拖动与键盘、格式/对比度/色样，恢复可编辑颜色字段与 Enter/失焦提交 |
| 按钮/下拉/行高 | `vendor/arc-controls` 从同一提交仅提取实际使用的四种源码控件，局部改为 28/32px 紧凑按钮、6px 圆角、32px 普通 Select、紧凑分段；保留 Arc 按压/标签/选择动效。主题和字体入口用普通 Select，固定足够宽度，列表可滚动并避开窗口边缘；外观页设置行采用较紧凑垂直留白 |
| 背景图片 | 完整 208px 区域是上传命中面，支持拖入；有图时铺满显示，点击图片打开普通大图 Dialog，图内替换/删除使用紧凑图标按钮；强度仍为 Arc Slider，维持透明度/亮度联动 |
| 图片导入 | 去掉输入文件 10 MB 与持久化 data URL 1 MB 配额和反复尝试压缩后报错；沿用 PNG/JPEG/WebP、方向校正、实际解码资源边界，最长边只对超大图下采样到 2560px，不再把小图放大；解码好的预览先提交到 Controller，随后异步写入，失败恢复原值与原图 |
| 点击/保存闪动 | 不因后台保存把整页控件切成禁用；无变化编辑不写盘；保存回执仅 revision 改变时不重新投影主题，窗口材质仅实际改变时调用 Windows composition；同模式不重载 Kit 默认主题；壁纸只在图变化时解码，不再每次调整字号/对比度都解码 |

`vendor/arc-controls` 保留 MIT 来源、锁定 rev、适配 README；颜色解析/转换、动画/token 与其余控件仍复用原固定源码，不引入第二套主题存储。主题状态/保存/失败恢复仍归原 Controller / DocumentStore。没有修改旧 React/Tauri、桌宠、权限或运行链。

回归先复现旧入口高度、无变化保存的 busy/禁用周期、普通细节图片被编码配额拒绝；完整首轮又发现 thumbnail 会将 1024×768 小图放大成 2560×1920，现已通过“不放大小图”回归。独立 GPUI 验证副本（R018 路径，仅同步本轮源代码和清单）应用 **79/79**、分栏 **2/2** 通过，1 性能基准 ignored。新增检查覆盖三个弹层打开/关闭时行位置不变、视口边界、颜色输入保存且弹层保持、整个上传面离中心位置点击、无变化不保存、图片先预览与保存失败回滚、细节图片解码尺寸。日志 `.tmp/gpui-r022-before.log`、`gpui-r022-tests-final.log`。

原生首轮使用 `.tmp/gpui-migration-r022/user-data` 隔离数据：已实际导入 12,589,062 字节的合成 PNG、铺满预览、点击进入大图 Dialog、Escape 关闭、选色输入 `#7C3AED` 并 Enter 更新主题/代码预览且面板保持、普通主题菜单翻转到上方。输入/提交/关闭过程中未观察到整页重置。首轮又发现壁纸下浮层透底与内部色板宽度未铺满，已改为实色浮层、同宽色板和按淡入进度更快衰减的阴影；这些最终调整后外观 **15/15** 回归、Clippy `-D warnings`、独立源码副本 scoped fmt 再次通过（`gpui-r022-appearance-final.log`、`gpui-r022-clippy-final.log`）。当前主目录整包 fmt 检查受并行配置页未格式化文件影响，本轮没有格式化或提交这些文件。

最终原生构建通过（保留既有 LNK4098 提示，`gpui-r022-build-final.log`）。重新打开隔离窗口后，12.6 MB 合成图片与 `#7C3AED` 已持久化恢复；选色面板实色底色已遮住背后文字，色板/色相/透明度条铺满同一内宽，靠近窗口底部自动向上放置，点击外部关闭后设置行位置保留。滚动检查三个 32px 色值入口与两个固定宽字体下拉均为紧凑圆角矩形，系统字体名称完整显示。最终窗口保留供查看（标题沿用独立验证副本的 R018 标识，实际源码为本轮 R022），日志 `gpui-r022-native-final.log`。没有进行高速录像/所有显卡帧级无闪烁证明，也未重测真实生产数据、物理文件拖入、跨 DPI/IME、Tauri/pnpm 或退出稳定性。

## R023：主题方案保存、预览导入与固定按钮（2026-11-28）

按用户确认的设计实现。浅/深色方案行固定显示“保存为方案”“导入”“复制主题”三个 Arc 紧凑按钮，采用 28px 高、6px 圆角、细边框、图标和文字，间距 8px；保存入口不再按自定义状态插入/移除。资源集中嵌入 Save/Copy 图标。

- `appearance/save_dialog.rs`：独立 420px 普通 Dialog、自动聚焦名称、建议不重名的浅/深色默认名、三色色块与类型预览、空名称/60 UTF-16 单位/不允许字符/重名的行内校验；取消与保存两个操作。成功写盘后关闭并选中新方案，失败保持输入供重试。
- `appearance/import_dialog.rs`：独立 480px 普通 Dialog、多行分享内容输入；使用原 `ThemeState::import` 在临时快照上解析出名称、明暗模式、色块和小型代码预览，粘贴不更改全局主题。确认按钮明确为“导入并应用”，通过同一次 Controller 保存导入方案、选中方案并切换到其明暗模式；输入错误保留在行内，后台保存失败恢复旧主题并保留输入。
- `scheme_form.rs`、`scheme_preview.rs`：只共享按钮/错误展示、保存回执等待和只读方案预览。原 `dialogs.rs` 路由到两个独立模块，保留重命名/删除管理功能；没有第二条存储链路或 Alert。
- `ThemeState::effective_palette`：保存和复制分享内容均固化当前实际 UI/代码字体与透明侧栏值，继续包含原配色和对比度；壁纸、背景强度、字号及其他全局偏好仍独立。保存检查同名；导入沿用旧版重名编号并确保编号后的名称仍在 60 单位以内。原分享 v1 协议、原只导入模型接口均兼容，新增组合方法供 UI 确认使用。

先补真实回归并运行，旧实现 **4/4 失败**，分别复现入口未常驻、保存未固化实际字体/透明设置、导入缺少本地预览及失败重试入口问题。新增测试还覆盖长名称重名编号。验证日志 `.tmp/gpui-r023-before.log`。首轮完整回归应用 **84/84**、分栏 **2/2** 通过，1 项性能基准保持 ignored；Clippy `--workspace --all-targets -- -D warnings`、scoped fmt 与原生构建通过（保留既有 LNK4098 提示），日志 `.tmp/gpui-r023-tests-final.log`、`gpui-r023-clippy-final.log`、`gpui-r023-build.log`。

原生首轮用 `.tmp/gpui-migration-r023/user-data` 独立数据：检查三个常驻图标文字按钮、保存名称/明暗/色块、保存成功选中“原生验收方案”、导入原跨端测试分享内容后的本地预览、确认才应用 `#AABBCC` / 浅色模式 / 字体及复制成功通知。同时发现构造输入时的 focus 被 `WindowState::open_dialog` 的容器焦点覆盖；按现有搜索弹窗的做法，改为弹窗首次构建内容时只聚焦一次。两个回归移除人工点击输入框的步骤，在修正前均实际失败，见 `.tmp/gpui-r023-focus-before.log`；修正后完整回归再次 **84/84 + 2/2** 通过，1 项基准 ignored，Clippy `-D warnings` 通过，日志 `.tmp/gpui-r023-tests-focus-final.log`、`gpui-r023-clippy-focus-final.log`。本轮继续沿用 R018 独立源码副本，11 个本轮源码文件均已核对与主目录一致，其他应用代码保留基线，核心 path 依赖指向当前仓库；未混入或格式化并行的其他设置页改动。正式切换仍为 **0**，旧前端保留，其他页面及桌宠不在本轮范围。

最终原生构建通过（既有 LNK4098 保留），见 `.tmp/gpui-r023-build-focus-final.log`。独立窗口重启后恢复导入方案、浅色模式、`#AABBCC` 与字体；保存弹窗未点击输入框即可 Ctrl+A / 输入，重复“原生验收方案”显示行内重名错误并禁用保存；导入弹窗未点击文本区即可输入，错误内容保留且显示解析错误，取消后全局主题保持。窗口保留在外观页，标题沿用 R018 验证标识，实际源码为 R023，运行日志 `.tmp/gpui-r023-native-final.log`。scoped fmt 与 diff 检查通过。原生验收采用 computer-use 技能；未访问正式数据或凭据，未重跑旧 Tauri/pnpm、真实网络、跨 DPI/IME 或退出稳定性。

仍保留的原有缺项：浏览器 EyeDropper、精确圆形主题揭示/浏览器滤镜、全局指针策略、差异视图消费端、跨 DPI/IME 与退出稳定性。本轮不宣称整个产品逐像素复现完成，正式切换仍为 **0**。

## R024：主题方案弹窗居中（2026-11-28）

按用户截图纠正保存/导入弹窗的位置。两者继续使用现有 Kit 普通 Dialog，显式启用 `.centered()`，由组件根据实时内容高度在窗口内水平、垂直居中；未使用固定坐标或另建遮罩。此前未启用该选项，继承 Kit 默认的视口高度十分之一顶部偏移。导入预览出现及行内错误导致高度变化时仍由同一组件布局，原焦点、取消、保存回执、Arc 按钮动效与数据链保持。

回归对真实 Dialog 表面测量，覆盖保存、导入初始及导入预览展开后的中心点与视口中心（2px 容差）。完整 GPUI workspace 应用 **84/84**、分栏 **2/2** 通过，1 项性能基准 ignored；改用组件内实际 `surface` 身份作测量后，方案定向 **5/5** 再次通过，Clippy `--workspace --all-targets -- -D warnings`、scoped fmt 与 diff 检查通过。原生构建通过（保留既有 LNK4098 提示）。沿用 R018 隔离源码副本，仅同步本轮三个源码文件，其他应用代码保留基线；日志 `.tmp/gpui-r024-tests.log`、`gpui-r024-dialog-tests.log`、`gpui-r024-clippy-final.log`、`gpui-r024-build.log`。

使用 computer-use 技能在 `.tmp/gpui-migration-r023/user-data` 合成数据窗口验收：导入初始弹窗及粘贴后变高的预览弹窗、保存弹窗均水平/垂直居中，自动聚焦、取消关闭正常；未确认导入或保存，未写正式配置。窗口保留为保存弹窗供查看，标题沿用 R018，实际源码为 R024，日志 `.tmp/gpui-r024-native.log`。未重测旧 Tauri/pnpm、真实网络、跨 DPI/IME 或退出稳定性。范围仅两个弹窗、既有方案测试与本记录，正式切换仍为 **0**。

## R025：去掉保存方案输入框的聚焦外圈（2026-11-29）

用户截图箭头指向方案名称输入框外侧的灰蓝色光圈。查证锁定 Kit 0.11.0 `Input` 默认 `focus_bordered = true`，聚焦时调用 `focus_ring_style`；保存弹窗此前沿用了默认值。本轮仅对该输入框显式设置 `.focus_bordered(false)`，保留正常细边框、自动聚焦、编辑、名称校验及居中 Dialog，未修改全局主题或弹窗阴影。正式切换仍为 **0**。

验证：方案定向 **5/5** 回归、all-targets Clippy `-D warnings`、单文件 rustfmt 与 diff 检查通过；隔离原生构建通过（既有 LNK4098 保留）。沿用 R018 源码副本及 `.tmp/gpui-migration-r023/user-data` 合成数据，使用 computer-use 技能确认保存弹窗打开时输入框已聚焦而无外圈，Ctrl+A 可选中名称，弹窗仍居中；未保存方案或改正式配置。日志 `.tmp/gpui-r025-tests.log`、`gpui-r025-clippy.log`、`gpui-r025-build.log`、`gpui-r025-native.log`。本轮未重跑全部 workspace 测试、旧 Tauri/pnpm、跨 DPI/IME 或退出稳定性。


## R026：按旧版复现按需资源页面（2026-11-29）

依据用户两张截图及原 `RuntimeResourceSettings.tsx`：本轮只调整原生 `settings/resources/` 页面及其测试，不改原 Tauri/React 或共享 RuntimeService。页面继续独立注册，新增 `layout.rs` 管顶部展示，`actions.rs` 管资源行操作，列表、传输和状态仍各自分开。

- 900px 居中内容列，标题右侧放迁移/刷新；概况卡分列显示安装数量、资源大小、下载数量，右侧展示存储位置；筛选左、搜索右，分组标题与资源卡保持紧凑留白。
- 每行复用原产品图标，36px 图标底块、名称与独立状态徽标、版本/大小副行；行末保留一个动作区。下载中不再增加独立进度条，不撑高资源行。
- 点击下载直接调用原 `RuntimeService::install`，进度回调通过既有 `backend::stream` 回到 UI。按钮原位显示百分比，未知长度显示省略号；点击进度仍可取消，取消中/不可中断安装阶段禁用。100% 字节进度不会提前标记已安装，只有服务安装成功回执才切换状态。
- 已安装行显示“定位文件”和省略号菜单；定位使用原生 `open_with_system` 打开 RuntimeService 返回的安装目录，更多菜单提供卸载并打开普通居中 Dialog。系统/兼容目录资源沿用只读边界，不展示卸载入口。失败显示红色状态及“重试”，未安装筛选排除正在下载项，保持原版分类语义。
- 保留原目录迁移、刷新、取消/清理、错误通知与后台工作边界，不新增下载器、存储或安装协议，不使用 Alert。

验证：完整 GPUI workspace 应用 **88/88**、分栏 **2/2** 通过，1 项基准 ignored，all-targets Clippy `-D warnings` 通过；覆盖资源布局、筛选/搜索、未知进度、37%/100% 不撑高、安装回执后两入口、失败重试及更多菜单。卸载回归在测试数据库对应临时资源目录中放入合成 Whisper 占位文件，通过真实菜单/确认按钮调用原 RuntimeService 删除该文件并恢复下载入口；未进行真实网络下载。首轮三个新增测试分别因可访问名称与可见标签不同、关闭动画未结束而失败，修正断言及等待后通过。原生首轮进一步发现选中筛选项错误使用透明主题背景作为文字色、白色 input token 令按钮边框过淡，已在本页面内改用不透明 viewport 文字色及显式边框；随后资源定向 **5/5** 与 Clippy 再次通过，原生构建通过（既有 LNK4098 保留）。日志 `.tmp/gpui-r026-tests-final.log`、`gpui-r026-resource-final.log`、`gpui-r026-clippy-final.log`、`gpui-r026-build-final.log`。scoped rustfmt/diff 检查通过。

原生验收用 `.tmp/gpui-migration-r026/user-data` 隔离数据与合成 Whisper 占位模型，未执行模型推理或安装器。已检查 900px 内容列、原产品图标与分组、资源统计/路径、搜索右对齐、选中筛选文字、下载按钮边框、已安装徽标、更多菜单及居中卸载弹窗/取消保留。首轮定位仍沿用 `reveal_path`，点击未观察到 Explorer 窗口；核对服务返回目录及锁定 Windows 平台源码后，改为 `open_with_system` 直接打开安装目录，不执行资源二进制。最终定位复验已通过：点击“定位文件”后实际出现 `models - 文件资源管理器`，路径为隔离数据的 `user-data/files/runtimes/speech/models`，可见合成 `ggml-base.bin`。最终 all-targets Clippy 与原生构建通过，日志 `.tmp/gpui-r026-clippy-location.log`、`gpui-r026-build-location.log`、`gpui-r026-native-location.log`。仅此目录打开回调在上一轮 5/5 定向回归之后调整，其最终行为由原生窗口验证。采用 computer-use 技能验证，窗口标题沿用 R018 标识。正式切换仍为 **0**；真实联网下载、安装器运行、长时下载、跨 DPI/IME 与退出稳定性未验收，旧 Tauri/React 保留。


本轮验证沿用 R018 隔离源码副本，七个资源页源文件与主目录核对一致，其余应用源码保留基线，核心 path 依赖仍指向当前仓库；未将并行的常规设置/快捷键/主题 token 等改动混入本轮提交。原生窗口保留在资源页。原生进度/安装完成状态通过合成进度和服务回执的真实 GPUI 回归验证，未以测试占位文件宣称实际模型下载完成。

## R027：按旧版复现技能页与共享服务接入（2026-11-29）

先阅读旧版 `SkillsView.tsx`、`SkillsView.module.css`、`SkillDetailSheet`、`MarketSkillCard`、安装弹窗、密钥浮层和正文加载 hook，再实现独立 `plugins/skills/`。按职责拆分 toolbar、installed、market、detail、install、provider；公共项目侧栏继续复用宿主，不改旧 Tauri/React。

- 布局：标题/工具栏/已安装区限宽 1024px；已安装双列、市场三列（1152px），900px/720px/460px 容器断点；恢复原页签、紧凑搜索、刷新/ZIP 图标、来源徽章、单行摘要、彩色图标、悬停卸载、市场星数/日期与已安装标记。
- 正文：点击才调用共享 `SkillsService.activate`，有加载/失败重试/空正文状态；展示触发词与可选中的 Kit Markdown。请求按代次失效，关闭时保留离场内容。右侧 560px 抽屉在窄页铺满，独立滚动、不挤压原列表、无遮罩/阴影。
- 抽屉：锁定 Arc-rs `994c81e0` 的本地交互适配，复用 ArcPresence、smooth/snappy spring 及上游拖动/甩动关闭函数；界面由旧版布局提供。支持 Escape、外部点击、拖动关闭和焦点恢复；仅打开时聚焦，避免每帧抢焦点。零宽定位锚点避免收起后透明容器阻挡点击。
- 数据：`backend/skills.rs` 使用同一 `Arc<Mutex<SkillsService>>` 并交给现有 ChatService；发现内置/用户/marketplace/活动工作区与插件投影。刷新、安装和卸载复用现有 registry、ledger 和对话技能状态重置，不新建 store 或运行链。活动项目变更会重建同一注册表中的工作区投影。
- 市场：复用 SkillsMpClientHandle，300ms 搜索防抖、每页24条、stars 排序、加载更多、错误/重试及过期请求保护。密钥使用旧 `skillsmp_api_key` 存储名，只向界面返回来源；支持保存、测试连接、清除和原官网链接。密钥草稿在浮层关闭/成功保存后清理。
- 安装：市场保持下载 → 静态扫描 → 按已有设置自动 AI 审查/深入复审 → 明确安装确认。流式 token 和结论来自原 `ai_security_review`；审查中不能安装，风险与失败原因保留。临时包由弹窗的 RAII 句柄持有，取消/过期异步结果自动清理，安装复用 `install_from_temp`。ZIP 沿用文件选择后直接导入的旧交互，解压预算沿用 Tauri 的10000条/512MB，并拒绝越界路径与符号链接。
- 验证：完整隔离 GPUI workspace **97项通过、1项性能基准 ignored**，分栏 **2/2**；包括共享目录/正文、内置卸载保护、工作区切换、ZIP边界/清理、密钥存储、分页防重复/过期结果、窄页、搜索、抽屉和安装确认。原生窗口实测12个打包内置技能、搜索过滤、详情加载/独立滚动、Escape/拖动关闭与焦点恢复；隔离数据未启用额外插件技能，因此不伪造截图中的13条。

验证沿用 `.tmp/gpui-r018-checkout` 隔离源码，仅同步本轮相关文件；核心 path 依赖仍指向当前仓库。验证副本的应用 dev/test profile 优化级别改为0以缩短迭代，Kit/Arc 渲染依赖继续保留原优化；正式源码 Cargo profile 未改。此前一次 opt-level=1 原生构建通过，最终构建与窗口验收使用隔离 opt-level=0，不据此给出性能基准结论。最后原生联网验收使用隔离数据与 MemorySecretStore，避免读取正式 OS 凭据；生产源码仍使用既有 SqliteSecretStore/KeychainStore。未进行真实第三方技能安装、真实 AI 模型调用、正式密钥写入或旧 Tauri 构建，不据此宣称整页生产切换完成。正式切换仍为 **0**。

原生联网验收：隔离 MemorySecretStore 使用原客户端的内置来源，真实 SkillsMP 请求成功显示 skill-creator、clawhub、openclaw-update 等卡片；市场设置浮层正确显示“正在使用内置密钥”，不展示密钥内容。实际点击加载更多后追加了下一页；观察到服务的 total 小于实际返回条数，因此按钮只显示真实“已加载 N 项”，不继续渲染不可信的 N/total；已把总数低报场景加入回归。补齐图标资源、旧版像素字号/行高、摘要三行截断、圆形安装按钮和密钥字段边框。

验证日志：`.tmp/gpui-r027-tests-final.log`、`gpui-r027-skills-final.log`、`gpui-r027-isolated-clippy.log`、`gpui-r027-build-final.log`；原生窗口标题为“DeepAgent Studio · R027 验证”，合成数据位于 `.tmp/gpui-migration-r027/user-data`。最终 scoped rustfmt 与 diff whitespace 检查通过。原生构建仍有既有 LNK4098 提示。主工作区整包 Clippy 尝试被并行修改的 `settings/mcp/editor.rs` 两处和 `settings/controls.rs` 一处缺失 FocusableExt 导入阻塞（日志 `gpui-r027-clippy-final.log`）；未把这些未完成改动纳入本轮提交。隔离副本 all-targets Clippy 验证本轮代码，不能据此宣称当前混有并行改动的整个工作区已经通过检查。

最终补验：全 workspace 应用97项通过、1项性能基准 ignored，分栏2项通过；最终技能/图标定向9项通过（含总数低报、安装确认与取消边界），all-targets Clippy -D warnings通过，原生构建通过。最终窗口再次确认了完整图标、单行摘要、市场圆形安装按钮与真实卡片，保留在技能市场供查看。AI审查仅复制报告快照，取消弹窗不会因模型响应占用临时下载目录。全部验证均未写入正式数据；上文列出的主工作区并行编译阻塞仍保留。

## R028：Arc Git 源迁移到已发布 Rust SDK（2026-11-29）

依据 crates.io API 与下载的 `arc-gpui/arc-ui/arc-motion/arc-tokens 0.1.0` 发布源码（MIT，gpui-kit 精确依赖0.11.0）。主入口包的 `src/lib.rs` 明确导出 `ui`、`motion`、`tokens`；`flow` 默认特性另引入 `arc-flow` / `arc-flow-core`，本轮没有画布接入需求，因此关闭。

- 应用和 `vendor/arc-controls` 改用 `arc-gpui = { version = "=0.1.0", default-features = false }`，全部现有 Arc 调用通过主入口模块导入；分栏适配只依赖已发布的 `arc-motion = "=0.1.0"` / `arc-tokens = "=0.1.0"`。没有将未使用的 flow 包引入运行依赖。
- Cargo.lock 改为 registry 来源与发布包校验和；`cargo metadata --locked --offline` 核验每个 Arc 运行包只有一份，没有 Arc Git 源、重复 motion/tokens 或 flow 特性。版本锁定避免0.1补丁更新无意改变样式。
- `vendor/arc-controls` 与 `vendor/arc-resizable` 继续作为产品样式/双轴布局适配层，复用发布 SDK 的组件、颜色计算、弹簧与 presence；不回退为展示页布局，不重建交互状态。原始 MIT 许可和历史源码依据保留。应用初始化保留主题单向投影与原有 overlay 注册，不重复调用 facade 的整套初始化。
- SDK 新增紧凑默认尺寸（如上游 Switch轨道36×20，原42×24），本地紧凑按钮/Select/分栏像素布局不重新实现；以回归和原生窗口检查确认兼容。旧前端、正式数据、权限与运行时接口均未迁移或删除。
- 工作区已有未提交的设置与快捷键适配源码，其 Arc 导入同步更新以便当前工作区编译；提交仅包含本轮依赖、导入和文档差异，不包含其他业务改动及预先存在的未跟踪文件。

验证结果：

- 主工作区 `cargo check`、`cargo fmt --all -- --check`、最终 `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` 通过。`cargo metadata --locked --offline` 确认所有已使用 Arc 包均来自 registry，MIT 许可，只有一份 motion/tokens；没有 Arc Git 或 flow 包。
- 主工作区完整测试：应用95项通过、2项失败、1项 ignored；适配层快捷键4项、分栏2项通过。失败是已有未提交修改涉及的 `r015_tests`：MCP仍查询已不存在的 `mcp-reload`，钩子测试在界面条件等待5秒后超时；本轮未扩展修改这些页面或声称该工作区全绿。日志 `.tmp/arc-sdk-tests.log`。
- 使用上一轮已通过的 R027 隔离应用基线，仅切换本轮 SDK 依赖与导入（核心 path 依赖继续指向当前仓库）：应用97项通过、1项性能基准 ignored，分栏2项通过；workspace all-targets Clippy、原生构建通过。日志 `.tmp/arc-sdk-preview-clippy.log`、`arc-sdk-preview-tests.log`、`arc-sdk-preview-build.log`。构建保留已有 LNK4098 提示。验证副本应用 dev/test 优化级别为0，Kit/Arc仍为既有优化；主目录 Cargo profile未改，不据此发布性能结论。
- 用 computer-use 技能在标题“DeepAgent Studio · R028 SDK 验证”的独立窗口实测：底部终端分栏默认收起、按钮展开、纵向拖动从约240px调大；外观选色浮层可开关且不挤动页面，主题方案下拉保持原交互；对比度滑块由45拖到63并更新主题预览，半透明侧栏开关关闭后材料同步；技能列表真实正文抽屉可打开并向右拖动关闭。分栏只有显示框架，未启动PTY或冒充终端内核完成。
- 隔离数据 `.tmp/gpui-migration-r028/user-data`，验证副本使用MemorySecretStore避免读取正式凭据；未改正式主题、技能或数据库。源码许可与产品布局适配保留，未启用画布、新服务或权限边界。窗口保留在技能页供查看。跨DPI/IME、退出稳定性及真实业务外部调用不属于本轮依赖源迁移验收。

正式切换仍为0。


## R029：复现旧版插件管理与共享服务接入（2026-11-29）

先读 `PluginsViewReal.tsx` 的列表、详情、来源/搜索、创建/扫描/依赖确认弹窗，以及旧 Tauri 插件命令、PluginService/PluginStorage、ChatService 的准备入口和 MCP/技能投影。页面业务留在 `plugins/extensions/`，按 list、detail、detail_sections、actions、create、install、presentation 拆分；公共项目侧栏继续复用宿主，旧 Tauri/React 保留。

- 列表：1120px 容器、32px 内边距、768px 以下单列；真实图标、名称、状态、摘要、来源与前三项能力；32px 紧凑 Arc 操作按钮。复用已发布 SDK 的本地紧凑按钮适配；Kit Switch 用已核实的 36×20 轨道和原版绿色，避免修改全局主题。搜索匹配 ID/名称/说明/开发者/分类/关键词/能力，分类按旧顺序；“已启用 / 已安装”保持旧版独立于筛选的规则，未知分类只进入 Other 一次。
- 详情是940px整页，点击后才读数据，返回保留列表滚动/搜索/来源；48px真实图标、启停/移除、长说明、六项数量、完整信息、Output Styles 原文预览、依赖和按严重性排序的诊断。异步请求归属详情实体，返回后旧结果不会覆盖新选择；刷新失败移除过期操作对象。返回按钮按原版左对齐。
- 创建用普通居中 Kit Dialog：名称、说明、目录、分类，调用原 create_plugin，写既有安装账本并进入新插件详情。启停直接调用原 set_enabled；有已启用依赖时先确认。内置/工作区/会话条目只禁用，个人插件卸载先确认，调用 uninstall(false) 保留数据。
- 目录/ZIP 先经原 scan_plugin 显示 Manifest、文件数量/字节、来源、组件概览、风险和错误；阻断错误禁止安装，高风险需“继续安装”。确认时重扫并核对报告，内容/策略变化要求重新扫描；安装仍由原安全目录和账本逻辑处理。ZIP 临时目录由弹窗所有，取消或过期异步结果自动清理。抽取原技能 ZIP 解压为共享 archive 模块，沿用路径/符号链接/10000文件/512MB实际解压预算，技能行为保持不变。
- 后端初始化复用 prepare_builtin_plugins/官方资源定位，将资源种子放入原托管目录；PluginService 改为共享 Arc，交给同一 ChatService/McpService，复用 start_plugin_preparation 的观察、准备、取消和技能发布。页面仅轮询原子变化通知、变化后后台读摘要，渲染不扫描磁盘，不新增 watcher/runtime/store；原生管理写操作串行以免并发覆盖状态。所有提示沿用 Notification/普通 Dialog，未引入 Alert。

验证：

- 主工作区 `cargo check --locked --offline`、all-targets Clippy（-D warnings）通过；插件 UI 5/5、插件适配服务4/4通过，后端覆盖共享技能发布/禁用移除、托管内置资源、工作区切换、受保护卸载、创建/启停/保留数据、ZIP清理、阻断/变化/高风险确认。首轮带 plugins 筛选的广泛回归60通过、2失败，仍为已有 MCP测试找不到 mcp-reload 和钩子等待超时，未修改这些页面。
- 沿用已通过的 R028 隔离应用基线，仅复制本轮页面和共享适配文件，核心 path 依赖继续指向当前仓库；最终应用106通过、1项性能基准ignored。包含真实控件两列/窄屏、筛选、开关不进详情、详情返回及过期请求、Output Styles、居中创建、依赖确认取消、卸载和阻断安装。最终 all-targets Clippy及原生构建通过，保留既有 LNK4098 链接提示。验证副本应用 dev/test opt-level=0，Kit/Arc 保持原优化，不据此宣称性能基准。
- computer-use 在独立“DeepAgent Studio · R029 插件验证”窗口验收：9个真实内置插件及图标，整页 Browser 详情与数量/信息，启用/禁用和状态反馈，创建弹窗居中/聚焦/Escape，以及公共项目侧栏展开。最终布局检查覆盖返回左对齐、原版卡片行高和36×20开关。隔离数据 `.tmp/gpui-migration-r029/user-data`，副本使用 MemorySecretStore；仅启用无外部进程的 Browser 宿主插件，未读取正式凭据或启动插件子进程/PTY。
- 日志 `.tmp/gpui-plugins-{check,clippy,tests,final-ui-tests,final-backend-tests}.log`、`gpui-plugins-preview-{tests-final,clippy-final,build}.log`。未改共享 AppCore 公共契约和旧前端，未重跑根 Rust workspace、Tauri/Vite；跨DPI/IME、退出稳定性、真实外部插件/MCP连接、发行包资源和原生工作台能力仍待验收。管理页启用状态不等于 Browser/Terminal/Office 工作台内容已迁移。

正式切换仍为0，桌宠继续暂缓。


## R030：自动化管理功能与原调度链接入（2026-11-29）

先读旧 `AutomationView.tsx` 全部交互、`api.ts` 的三项计划接口与聊天事件、`App.tsx` 事件消费方、中文文案、Tauri命令与 `cron_lifecycle`、共享 ChatService/CronService 和 schedule store。用户补充“功能支持即可，晚点会完善”，本轮完成管理功能，聊天发送继续随主聊天迁移，不擅自新增另一套聊天弹窗或执行器。

- 自动化独立目录按 view（状态/异步）、layout（布局）、model（原模板/文案/时间）、templates（模板/帮助弹窗）、custom（新建表单）拆分。复用公共项目侧栏与总路由。中央标题说明、80px黑色时钟、三个快捷模板；右上查看模板与聊天创建下拉；任务列表672px限宽。原中文文案、模板cron与提示词直接对照旧版，未加入原版没有的编辑/立即执行等按钮。
- 点击模板直接调用原接口创建重复任务；模板弹窗列出运行时间与创建按钮；自定义计划包含执行内容、五字段cron、重复开关与7天到期提示，空值禁用、4000 UTF-16上限不截断emoji。失败保留表单供重试，创建成功关闭并刷新。任务展示cron/重复或仅一次/真实下次时间；删除沿用原版第二次点击确认，不加新的确认弹窗。无常驻刷新按钮，仅加载失败显示重试。修复长错误信息挤走重试入口的问题。
- 后端只调用 ChatService.list_scheduled_tasks / create_scheduled_task / delete_scheduled_task，沿用同一个 CronService、原文件路径、读写校验和跨进程文件锁。ChatService与CronService使用同一启动工作目录，保持Tauri边界，活动项目仍由原ProjectService处理。原生统计页与ChatService共用同一个CostService，定时运行沿用原预算检查和费用记录；没有新增任务存储、DTO、协议、审批或取消实现。
- 原生宿主生命周期适配属于本地设计：复用旧Tauri同步退出等待的11秒预算，调用原 run_tick_loop / CancellationToken；因锁定GPUI退出future仅等待200ms，on_app_quit在返回future前同步等待原内核drain。失败保留失败结果，重复退出不冒充成功；Drop至少发送取消。测试默认不启动调度器，只有空任务的专门生命周期测试启动并退出。
- “通过聊天创建”使用typed ComposeAutomation宿主动作，回主聊天并预填原版提示词；菜单portal先恢复页面焦点再派发，避免导航动作丢失。**主聊天发送未迁移，此入口不自动发模型请求，不能视为聊天创建闭环。** 不新增AI调用弹窗。旧版自动发送行为作为后续缺项记录。
- 自动化按钮使用紧凑Arc/Kit组件，普通居中Dialog，错误沿用Notification，无Alert。创建中采用原版文字/禁用状态，不添加圆形加载提示。自动化表单/按钮及插件页输入框/开关/卡片关闭额外焦点光晕；无鼠标蓝圈绘制代码。实际截图仍可能出现随鼠标、在空白区域也出现的光斑，其系统/验收工具来源未定位，不能把关闭控件焦点框描述为消除所有系统指针效果。

验证：

- 主工作区cargo check、all-targets Clippy（-D warnings）、fmt检查通过；最终automation筛选9/9通过：模板与空布局、模板弹窗、真实下拉/自定义校验和重试、二次删除、损坏文件重试、4000 UTF-16/取消重开默认值、宿主预填、共享存储和生命周期。实际schedule读写在临时根，未触发模型或命令。最终文字颜色/焦点样式收尾由编译与实际窗口验证，不重复广泛测试。
- R029隔离基线只复制本轮相关源码，AppCore等path依赖指向当前仓库；完整应用115通过、1项性能基准ignored。包括原插件5项与管理后端4项回归。副本使用MemorySecretStore，应用dev/test opt-level=0，Kit/Arc仍沿用原优化；不据此发布性能结论。all-targets Clippy和原生构建通过，保留已有LNK4098链接提示。
- computer-use在“DeepAgent Studio · R030 自动化验证”窗口核对中央空页、时钟和原入口、模板时间/居中弹窗、创建菜单、自定义字段/默认值/禁用按钮/Escape，以及插件页无额外焦点框。初轮实际窗口发现主创建按钮继承了透明背景色导致白字不可见，改为旧版明确的白色文字，最终窗口已确认按钮文字/图标可见、聊天提示词预填和插件表单无额外焦点框。隔离数据与启动工作目录均为 `.tmp/gpui-migration-r030/user-data`，所有插件禁用，无既有计划，未操作生产任务或凭据。
- 真实窗口Alt-F4关闭后再次复现既有 `accesskit_windows` HRESULT 0x80070578无效窗口句柄panic；**退出稳定性未通过**。空调度器取消/重复退出测试通过不等于实际窗口退出稳定。真实模型到点执行、长时调度、跨DPI/IME、发布包和完整聊天创建仍未验收。旧Tauri/React保留，未运行其构建或根Rust workspace测试，因为没有修改共享服务实现/旧桥接契约。
- 日志 `.tmp/gpui-automation-{check,clippy,fmt,final-tests}.log`、`gpui-automation-preview-{tests,all-tests-final,clippy,build-final,stderr}.log`。迁移功能记录与旧端回退边界保留；其余并行设置/共享内核改动不包含在本轮提交。

正式切换仍为0，桌宠继续暂缓。

## R031：知识库列表、抽屉与原知识服务迁移（2026-11-29）

用户最新决定：图谱先不实现，等待 Arc-rs 图谱 UI 组件发布后接入；本轮默认显示列表，图谱入口禁用。原 Tauri/React 保留，桌宠不在范围内。

- 先核对旧 KnowledgeView.tsx / CSS、KnowledgeGraph 与 scene/data、中文文案、api.ts、全部 kb_* commands、KnowledgeService 及 ChatService 的知识注入/项目绑定。详细映射及最初 gpui_interop 兼容调研见 `gpui-knowledge-migration.md`；没有新增渲染依赖或静态假图谱。
- 独立知识库目录包含 view（状态/异步）、layout（工具栏/列表）、model（类型/搜索/标签）、detail（右侧详情）、editor（新建/编辑）、dialogs（草稿/删除/设置）、tests。沿用公共项目侧栏和总路由。工具栏显示标题/数量、搜索、图谱/列表、草稿数、重扫、设置和新建；列表限宽1024px，按宽度一至三列，六类图标/颜色、标题与单行摘要、选中态均对照原版。
- 搜索即时匹配标题、正文和标签，大小写不敏感，支持清空与无结果态。列表筛选只保留引用，摘要仅读取前160个字符作显示截断，不为每张卡复制整篇正文；完整原文仍用于搜索、详情和保存。
- 复用紧凑 Arc Drawer 的弹簧/拖动交互：宽屏480px、窄屏全宽，详情显示类型/作用域/标签与可选择的原样正文，独立纵向滚动。新建/编辑提供标题、六类类型、作用域、逗号标签、多行正文和固定底部取消/保存；空标题或正文禁用保存，保存中阻止重复提交/关闭，失败保留输入；取消编辑回详情，新建取消关闭。保存/取消后恢复详情焦点，修复输入框销毁后 Esc 失效。
- 工具栏草稿 Dialog 支持真实采纳/丢弃，删除走居中普通 Dialog 二次确认。自动注入/自动沉淀使用原知识服务开关，沿用原进程内配置语义。为 Arc Drawer 增加可选 outside-interaction 回调与面板遮挡命中：知识页只在正文区域处理外部点击，打开草稿/设置浮层时保留未保存表单，保留默认调用方的关闭语义。页面重新激活时也不覆盖未提交的编辑器。
- 原生 Services 只创建一个 KnowledgeService，与 ChatService 共用；reset_memories 也复用该实例。后端适配通过 backend::run 执行读取/重扫/写盘，保留原项目/全局 Markdown vault、索引、草稿、title+scope upsert 及元数据；没有第二套存储或检索链。编辑器绑定打开时的项目 handle，后续项目切换不会将内容写入别处。
- 按钮、输入和开关关闭本页额外焦点光晕；提示采用既有 Notification，不使用 Alert。真实截图仍观察到鼠标位置的蓝色光晕；此前在页面未挂载时也出现，来源尚未定位。本轮未新增相应绘制，也未更改系统指针设置。

### 验证

- 当前工作区：`cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` 通过；`cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline --all-targets -j 2 -- -D warnings` 通过。
- 当前工作区：`cargo test --manifest-path apps/desktop-gpui/Cargo.toml --config 'profile.test.package.deepagent-desktop-gpui.opt-level=0' --locked --offline -j 2 plugins::knowledge:: -- --test-threads=1`，8/8通过。只在命令内关闭应用测试优化以缩短编译；没有改动项目构建配置。覆盖真实vault保存/重开、编辑取消/焦点、标题/正文/标签搜索、三列与窄窗、类型/作用域选择、删除确认、草稿采纳/丢弃、共享开关与刷新、项目绑定和工具栏浮层保留表单。
- 隔离基线 `.tmp/gpui-r018-checkout/apps/desktop-gpui` 完整测试：123通过、1个原有性能基准忽略；包含技能、插件、自动化、Host路由与分栏回归。当前工作区只跑本轮相关8项，整套测试在隔离基线执行，不包含其他未提交设置改动。
- 隔离debug构建通过；链接器仍有原有LNK4098运行库提示。测试日志 `.tmp/gpui-knowledge-tests-final.log`、`.tmp/gpui-knowledge-preview-all-tests-final.log`，检查/构建日志 `.tmp/gpui-knowledge-{clippy,fmt}-final.log`、`.tmp/gpui-knowledge-preview-build-final.log`。
- 使用 computer-use 在“DeepAgent Studio · R031 知识库验证”原生窗口核对六类真实文件条目、默认三列列表与禁用图谱、详情/编辑抽屉、原样正文及纵向滚动、新建默认值、输入边框/正文顶部排版、设置浮层保留抽屉、Esc先关闭浮层、取消返回列表。最终窗口留在列表。隔离路径 `.tmp/gpui-migration-r031/user-data`，仅合成知识与原有禁用插件测试数据库，使用MemorySecretStore；未访问生产vault、凭据或发起模型请求。

### 保留项

- 3D 图谱、节点选中/旋转/缩放/聚合/分页按用户决定等待 Arc-rs 组件；当前全部知识可通过列表管理。
- 正文编辑区为192px固定高度、内部滚动，旧浏览器 textarea 的手动拖拽改高尚未迁移；超大知识库虚拟化/性能基准与多DPI专项验收未执行。
- 真实模型的自动注入/会话后捕获没有在验收中发起请求；本轮验证服务共享与开关调用，不声称端到端模型运行已完成。原生框架退出稳定性仍沿用R030的待验收结论。

## R032：修复正常运行误用隔离基线控件产物（2026-11-29）

- 用户在 `apps/desktop-gpui` 执行 `cargo run` 报 `E0433: cannot find ShortcutRecorder in arc_controls`。当前源码已经有该组件及导出；未改快捷键业务或替换控件。
- 实际复现：`cargo check --locked --offline -j 2` 通过，`cargo build --locked --offline -j 2 -vv` 失败。构建显示本地 `arc-controls` 为 Fresh，应用实际链接 `7b6bc0eeaf4f239b` 的rlib，而对应dep-info未包含 `shortcut_recorder.rs`。此前旧基线控件库与正常工作区共用了target，导致运行构建误用不含组件的旧产物；仅检查成功不能代表实际运行构建成功。
- 先用 `cargo clean -p arc-controls --dry-run` 核对范围，再从正常应用目录执行 `cargo clean -p arc-controls --offline`，仅清理该包104个编译文件（55MiB）。没有删除源码、Cargo.lock、registry缓存或其他项目产物。重编后同一产物的dep-info已经包含 `shortcut_recorder.rs`。
- 补充本目录AGENTS和README：源码快照/隔离验收必须显式使用自己的 `--target-dir`，不能复用正常工作区target；不再靠触碰源码时间戳或改依赖版本绕过缓存。现有本地验收快照也配置了独立默认target，记录明确的独立构建调用方式。最终交付必须验证当前工作区实际build。
- 验证：在用户正常目录 `apps/desktop-gpui` 的 `cargo build --locked --offline -j 2` 通过（默认开发profile，未改优化配置）；再次原命令构建也通过。保留已有链接器LNK4098提示；`git diff --check`通过。`cargo metadata --no-deps --format-version 1 --offline`已确认隔离快照默认target是其自身目录。
- 日志 `.tmp/gpui-shortcut-repro.log`、`.tmp/gpui-shortcut-build-repro.log`、`.tmp/gpui-shortcut-build-fixed.log`。本轮为构建环境/验收流程修复，没有改产品Rust行为，不额外重复UI测试；未启动正式数据环境的应用或访问凭据。

## R033：关于页移除额外预览工具并对齐旧版（2026-11-29）

- 先读旧 `AboutSettings.tsx`、`CopyContactField.tsx`、原中文文案，以及原生关于页/Host动作/弹窗与测试。旧页没有独立的复制仓库、语言菜单或主题切换工具栏；项目链接打开外部浏览器，联系弹窗提供四项联系方式复制，项目支持展示对应开发者的两张二维码，不需要新后端接口。
- 删除底部“点击复制 / zh / Light / Dark”与分隔线，清理仅由这些预览按钮使用的菜单代码、CopyText分派分支；主题预览toggle及snapshot改为测试专用，正式外观设置仍使用原Controller。没有移除联系弹窗内的复制。
- 保留700px居中内容与窄窗单列：标题/项目说明/技术栈/开发者/项目链接顺序沿用旧版；显示原“桌面端”版本文案，技术栈继续如实显示GPUI Kit/Rust而非旧Tauri/React。开发者头像48px，简介/仓库/操作区域间距对照旧版，底部80px留白；关于页补齐现有workspace背景/foreground，避免透明内容透出桌面材质；仓库链接改为Kit文本按钮的灰色样式，无常驻蓝色下划线，联系/支持继续使用Kit按钮和居中普通Dialog。
- 更新已有关于页回归：断言三个额外入口不存在、仓库链接仍打开原URL；保留两位开发者联系复制、二维码、重复复制计时、关闭/焦点恢复，窄窗单列和深浅主题通过测试环境切换验证。没有增加业务接口、修改原Tauri或全局主题设置。
- 验证：最终关于页/Host路由相关6项测试通过（正常工作区，命令内仅将应用测试优化设为0）；包含旧预览入口不存在、项目URL、原locale/资源、两位开发者复制/二维码/模态焦点、重复复制计时、窄窗深浅主题和全部设置路由挂载。最终Clippy全目标与fmt检查通过，git diff --check通过。首轮完整工作区测试另有既存hooks超时和mcp-reload元素缺失，均处于本轮未修改的设置文件；本轮不宣称完整工作区全绿。日志 `.tmp/gpui-about-{regression,clippy,fmt,build}-final.log`。
- 原生验收：使用computer-use检查独立测试数据窗口的居中内容、版本、灰色仓库链接、48px头像、两个操作按钮、底部无预览工具栏，以及联系/支持普通Dialog与Esc关闭。最终链接产物已复核：关于页背景正常、不再透出桌面模糊，底部无额外预览按钮。未在真实系统执行复制联系人、打开浏览器或付款，链接/剪贴板断言使用GPUI测试平台。
- 原native进程仍在使用根目录`target/debug/deepagent-desktop-gpui.exe`，正常build在链接完成后的目标文件覆盖步骤报拒绝访问。未终止用户窗口；使用同次编译已链接的独立产物进行隔离原生验收。用户关闭旧窗口再运行`cargo run`后可使用新版。

## R034：浏览器设置复现旧版布局与交互（2026-11-29）

- 先核对旧 `BrowserSettings.tsx`、`ToggleSwitch.tsx`、中文文案、`api.ts`、Tauri `workspace_browser.rs` 与共享 `SettingsService`。页面继续独立放在 `settings/browser/`，拆为状态/异步读写、布局、域名卡片与回归测试；不修改旧 React/Tauri、公共配置协议或存储。
- 对齐原版700px居中内容、标题、20px卡片间距及底部80px留白。第一张卡片分隔三行，提供启用浏览器、允许截图与192px审批下拉；随后是阻止域名和允许域名卡片。开关使用Kit组件并跟随原版文字色，审批和按钮使用紧凑Arc组件；保留组件键盘语义，关闭本页输入/开关额外焦点光晕，没有新增蓝圈或常驻刷新按钮。仅首次读取失败提供重试，错误行内显示，不使用Alert。
- 沿用原服务后台读取/保存；开关、审批及域名增删立即持久化，保存期间阻止重复写入。域名支持Enter或添加按钮提交；空白禁用、成功清空对应输入、失败保留草稿和原保存值。规范化、排序去重、拒绝URL/端口/通配符仍由原共享服务统一处理，不在UI另写规则。
- 保留项：本轮仅浏览器设置页；原生浏览器标签/WebView工作台尚未迁移，旧Tauri保存后对活动WebView重新校验与隐藏/导航、跨进程设置变化通知的效果未在新版验证，不能据此宣称整个浏览器能力已完成。

验证结果：

- 正常工作区相关4项测试通过，覆盖真实控件开关/审批选项保存、三卡片与间距、440px窄窗、Enter/按钮提交、非法输入保留、域名规范化去重、两列表隔离、移除和实际存储重读。命令仅临时设置应用测试opt-level=0，不修改Cargo profiles；原有Kit/Arc优化配置保留。
- 最终fmt检查、all-targets Clippy（-D warnings）通过。未修改跨层契约，未运行根workspace和旧Tauri/Vite构建；没有重复宣称其他未提交设置改动的完整测试全绿。日志 `.tmp/gpui-browser-{tests,clippy,build}-final.log`、`.tmp/gpui-browser-fmt.log`。
- 使用computer-use在独立测试数据原生窗口核对三张卡片、审批下拉两项、紧凑输入/按钮、无额外刷新按钮及开关颜色。测试数据与启动工作目录为 `.tmp/gpui-browser-r034/user-data`，最终颜色复核使用其独立备份 `final-user-data`，仅使用此前禁用插件的测试数据库；没有读取生产配置或触发模型/PTY/浏览器联网。原生窗口未执行域名删除，增删与持久化由上述真实控件/存储测试覆盖。
- 当前工作区以命令内dev应用opt-level=0编译、链接正常程序（未改项目配置），但用户已有原native窗口占用根 `target/debug/deepagent-desktop-gpui.exe`，Cargo覆盖该文件时报拒绝访问；未终止用户窗口。原生验收使用同次构建的独立已链接产物。关闭旧窗口再运行 `cargo run` 即可更新运行文件。仅使用当前工作区自身target，没有与源码快照共享构建缓存。

正式切换仍为0；旧前端保留，桌宠继续暂缓。

## R035：环境变量页复现与真实项目环境配置（2026-11-29）

先核对旧 `EnvSettings.tsx`、Tabs/Breadcrumb/Textarea、中文文案、项目接口、ProjectService 与 DocumentStore。旧环境页没有保存接口，项目/路径是演示数据；用户本轮明确选择补齐真实项目、环境保存及自定义操作。旧Tauri/React保留，未引入新依赖。

- 新版继续独立目录与总路由，拆分列表、详情、编辑、脚本、自定义操作、文件夹选择、状态与布局。700px内容居中，32px页面内边距，原标题/说明、浅灰项目行、项目卡片、名称300px、脚本区、操作区与右侧保存按钮沿用原顺序与留白；修正Kit按钮自带内容居中造成的项目名错位。
- 按用户标注直接使用已发布 `arc_gpui::ui::{Breadcrumb,Tabs,Textarea}`；两个脚本区各自管理默认/macOS/Linux/Windows四份草稿，切换不串值。Tabs使用SDK选择动效、键盘导航和窄宽溢出处理；变量入口保留原提示。紧凑Arc操作按钮与Kit输入复用已有组件，不引入Alert、圆形加载提示或额外刷新工具栏。原“了解更多”只有空链接，补为普通居中说明Dialog。
- 项目列表读取原 `ext.projects` 共享ProjectService，所有行和加号进入对应项目；真实文件夹选择复用原 `add_project`，同步知识库/插件项目上下文。添加沿用原服务“成为活动项目”的语义，不新增项目注册表。进入设置列表重新读取，编辑过程中不覆盖草稿；空列表、加载失败与重试均支持。
- **本地设计**：原版缺少环境配置能力，因此在原ProjectService下新增环境定义接口，继续使用原数据库DocumentStore，collection为 `project_environments`，项目路径为键；schema版本1、递增revision及既有CAS写入防止多窗口覆盖。配置包含名称、两组四平台脚本、带稳定ID的自定义操作名称/脚本，不新增数据库表或另一套配置服务。空名称、重复操作、空操作脚本、NUL、未知版本/损坏文档与超过1MiB的配置拒绝保存，不静默重置；上限64项操作，名称最多100字符。
- 创建/编辑可保存，未改动时禁用保存；成功回详情，显示环境名称和操作数量，重开读真实保存值。自定义操作行内新增/编辑/移除，点击页面保存统一提交；操作增删改在点击保存前不会改动数据库。失败保留全部草稿并显示Notification及行内原因，长页滚动到底时也能看到失败反馈。保存比较借用现有文本，避免每帧克隆整套脚本。

验证：

- 当前GPUI工作区环境页与资源/Host入口回归6/6通过：真实项目绑定、创建/保存/重开、四平台与两组脚本隔离、自定义操作增删改、过期版本保留草稿、440px窄窗、真实文件夹选择和取消。最终左对齐、居中帮助弹窗与页面入口另复核1/1通过。AppCore独立集成测试3/3通过，覆盖真实文件数据库重开、项目隔离、脚本不会执行、配置校验、陈旧写入、损坏/未来版本保护。日志 `.tmp/gpui-env-tests-round3.log`、`gpui-env-layout-test-final.log`、`gpui-env-help-test-final.log`、`gpui-env-core-integration-final.log`。
- GPUI all-targets Clippy（-D warnings）、fmt检查与正常工作区实际程序编译/链接通过，保留既有LNK4098提示。命令内仅将GPUI应用dev/test优化设为0、AppCore集成测试debug信息设为0以控制编译资源，未改Cargo profiles；各工作区继续使用自己的target。日志 `.tmp/gpui-env-clippy-check.log`、`gpui-env-clippy-complete.log`、`gpui-env-fmt-delivery.log`、`gpui-env-build-delivery.log`、`gpui-env-build-complete.log`。
- 根 `cargo test --workspace --locked --offline -j 2` 已尝试但未通过：既有 `subagent_resume_tests.rs:449` 初始化TrackedSubagent缺少view字段，并遇到rustc内存不足。AppCore lib单元测试也被同一既有字段错误阻塞；通过独立集成测试验证本轮接口。额外根AppCore Clippy依赖检查耗时较长，停止该追加检查；不将其描述为通过。没有修改上述无关测试或其他已存在的设置/SSH改动，未运行旧Tauri/Vite构建。
- computer-use在 `.tmp/gpui-env-r035/user-data` 独立数据窗口检查真实列表、详情、Arc面包屑/四平台脚本、长页滚动、操作输入和保存反馈。通过实际窗口新增“构建”操作并保存，SQLite重读确认revision=1、操作脚本原样保存；没有执行脚本、模型、PTY或操作正式项目/凭据。原生移除操作未执行，由控件与存储回归覆盖。最终程序已核对项目左对齐与帮助入口；帮助Dialog的居中位置由最终控件测试复核。

保留项：启动/清理/自定义脚本的执行、工作树变量注入、textarea拖拽改高、多DPI/IME及退出稳定性未在本轮接入或专项验收。配置按原项目路径绑定，项目重绑定目录后的定义迁移尚未实现；原Tauri环境页仍为旧演示实现。正式切换仍为0，桌宠继续暂缓。

### 2026-12-14 环境配置兼容性复核

Tauri 环境页接入了同一套 ProjectService。GPUI 编辑和保存时保留操作图标与平台，旧记录默认使用工具图标和所有平台。GPUI 尚无这两个字段的编辑控件，也未接入脚本执行。桌面入口仍为 Tauri，GPUI 迁移与回退方式不变。

两个桌面端通过 ProjectService 读取项目根目录的 `environment.toml`。没有文件时可以读取未迁移的旧数据库配置，用户主动保存后才写入文件。GPUI 测试已改用真实临时项目目录。Tauri 的「设置 → 环境 → 添加项目」复用新建项目表单的原生文件夹选择器，选定现有目录后先确认信任，再加入侧栏。「+」负责编辑环境，已保存的子项打开只读详情。GPUI 尚未同步这套交互。

AppCore 环境集成测试 6 项通过。Tauri 编译检查、Windows 目录选择及信任弹窗、隔离窗口读写与冲突检测均已验证。GPUI 环境测试在编译模型编辑器时受阻，`model_editor.rs:179` 初始化 `HarnessModelInput` 缺少三个字段，未完成 GPUI 窗口验收。

## R036：按旧版复现 Git 设置与手动保存交互（2026-11-29）

用户文字沿用“环境变量”，本轮图片和四项标注实际为Git设置；按图片目标执行。先读取旧 `GitSettings.tsx`、`gitSettings.ts`、SettingsView外层宽度及GitBranchChip/GitPushPanel/GitProjectsPanel等消费方，核对原生GitPreferences和已有native_ui_preferences_v1存储。旧版页面使用localStorage，没有Tauri设置command；原生继续沿用现有Services偏好接口，不新建后端接口或存储。

- Git分类仍为独立目录与总路由，布局拆到layout.rs，状态/异步在view.rs，字段契约与前缀规范化仍在model.rs。700px居中内容对齐旧SettingsView外壳，原标题说明、单张圆角卡片、四项内容、前三行分隔线、220px前缀输入、120px提交说明和右侧保存区按原版排布。窄窗允许输入行换行；内容滚动时保存区留在可见范围，宽/高足够时仍接在表单之后。
- 按图使用Kit Input/Textarea/Button和已发布Arc Switch。两个开关使用原蓝色/灰色；保存使用Kit主题主按钮，保留悬停/点击状态与本地紧凑矩形风格。原生验收发现Arc默认主按钮为黑色后，改用Kit主按钮匹配原图蓝色。没有额外蓝圈、圆形加载提示或常驻重新加载按钮；仅首次读取失败显示重试。
- 四项先编辑、点击保存后才写入，保留原camelCase字段、默认值和前缀trim/补斜杠规则。成功在按钮旁显示绿色“已保存”，继续编辑清除提示；不再用成功toast替代原提示。失败保留草稿、显示行内原因与既有Notification，不使用Alert。
- 后台保存仅提交点击时的快照，按钮防重复提交，输入框和开关继续可编辑；旧请求完成后不会覆盖后续输入或把未保存草稿标为已保存。字段只在加载和确认未继续编辑的保存完成时回填，不在render里重新载入配置、重建表单或应用主题。

验证：

- 正常GPUI工作区相关6项全部通过：原字段/规范化契约、四项实际控件保存与新实体重读、已保存提示清理、保存中继续编辑不丢失、损坏偏好读取重试、SQLite写入失败与重试保留草稿、440×400窗口保存按钮可见，以及设置Host入口。测试使用独立内存数据库和原偏好接口；未进行产品内暂存、提交或上传操作。日志 `.tmp/gpui-git-tests-delivery.log`。
- 当前工作区实际程序build、all-targets Clippy（-D warnings）、rustfmt与diff检查通过；保留既有LNK4098链接提示。仅命令内设置应用dev/test opt-level=0，不改项目profile，不与任何源码快照共享target。日志 `.tmp/gpui-git-build-delivery.log`、`gpui-git-clippy-delivery.log`、`gpui-git-fmt.log`。
- 使用computer-use在 `.tmp/gpui-git-r036/user-data` 独立数据窗口检查四项布局、原蓝色开关/灰色关闭态、前缀输入、提交说明、无重新加载按钮、自然排列的保存区及“已保存”。实际输入qa并保存，SQLite重读确认保存为qa/。最终主按钮颜色另用新构建窗口核对；开关的实际切换和异步保存竞争由控件回归覆盖。未改正式Git偏好、读取正式凭据、创建业务分支或触发产品Git操作。

保留项：旧WebView的deepagent.git.settings.v1尚未自动导入原生偏好；创建分支、批量提交、上传确认与提交说明消费仍属于后续Git工作台迁移，本轮完成设置页展示与持久化，不代表这些执行入口已经迁移。未修改共享AppCore或旧前端契约，本轮不重复根workspace/Tauri/Vite构建；多DPI/IME与退出稳定性未专项验收。旧前端保留，正式切换仍为0。

## R037：恢复 Git 提示组件和 Arc 动效，展平环境项目行（2026-11-29）

- 按用户纠正覆盖R036的两项呈现决定：Git成功反馈统一调用既有 `feedback::success` / Kit Notification，删除按钮旁的绿色“已保存”及其额外状态/输入订阅。失败继续使用原错误提示；异步快照保存、前缀规范化、保存期间继续编辑不被覆盖保持原契约。
- Git保存改回紧凑Arc按钮，沿用已发布SDK的按压弹簧、文字宽度过渡和文字切换动效；共享适配层新增可选Accent样式，直接取现有主题主色和前景色，不改其他按钮默认样式、不额外添加悬停阴影或加载圆圈。开关继续使用SDK原组件。提示进出和自动消失沿用Notification自身行为，没有另造动画状态机。
- 环境列表原来是灰色容器内嵌Kit按钮及独立加号按钮，现合为单个整行Arc交互目标：保留52px行高、浅灰底、文件夹/项目名/右侧加号，去掉内层框。名称、行内留白和加号共用同一选择入口和禁用状态，每行仅一个按钮语义与键盘焦点。共享full-surface适配仅让自定义内容占满可用宽度，并关闭其固有文字宽度伸缩；图片上传等普通居中文字保持原行为。
- 先用新断言复现4项原实现失败，再验证当前正常GPUI工作区12项相关测试全部通过，覆盖统一提示、真实存储重读、保存中编辑保护、失败重试、窄窗、项目行尺寸/语义/留白/加号/Enter和Space、脚本平台与操作CRUD及原Host入口。最终 `cargo check`、all-targets Clippy（`-D warnings`）、fmt和实际程序build通过；保留既有LNK4098链接提示。仅命令内将应用dev/test优化设为0，未修改profile或与源码快照共享target。日志 `.tmp/gpui-r037-{before,tests-final,check,clippy,fmt,build}.log`。
- computer-use在 `.tmp/gpui-fix-r037/user-data` 独立测试数据库窗口核对蓝色紧凑保存按钮、右上角成功Notification及自动消失、无行内成功文字、无内层项目按钮框、整行留白进入Rust项目和右侧加号进入前端项目；数据库来自先前禁用插件的测试数据备份，没有改正式偏好或执行脚本/Git操作。窗口检查没有做逐帧录屏或帧率量化，动效沿用Arc/Kit既有实现；多DPI/IME、真实执行入口仍按R035/R036保留。
- 本轮未修改后端契约、旧React/Tauri或其他未提交设置内容，未重复根workspace和旧前端构建。旧前端保留，正式切换仍为0，桌宠继续暂缓。

## R038：连接设置按旧版复现并使用 Arc SDK 组件（2026-11-29）

先读取旧 ConnectionsSettings、SshConnectionDialog、SshAuthenticationFields、SshConfigImport、SshHostTrustField/Manager/Audit/Rotation、Proxy/Jump/Timing/Advanced、中文文案与Tauri command，核对原生 backend/connections 和现有 SshService。继续使用 crates.io arc-gpui 0.1.0，未增加依赖或改动共享SSH协议/凭据存储、旧React/Tauri。

- 连接分类保留独立目录与注册入口，列表布局拆至layout.rs：700px居中、原标题/SSH小标题、空状态图标、服务器图标/名称/地址/错误、Arc状态Badge及测试/编辑/删除、主机信任、新建和OpenSSH导入。移除旧原生页额外常驻刷新按钮，读取失败才提供重试；删除沿旧版直接调用原remove服务，不额外增加确认步骤。补充Laptop打包图标。
- 新建/编辑统一460px居中弹窗，名称整行，主机/88px端口同行，用户名/认证方式同行；密码、密钥文件、私钥内容、SSH Agent、自动公钥、多凭据认证六种主入口按旧版顺序，Agent子菜单保留自动/OpenSSH/Pageant、身份下拉与探测，默认密钥发现改为下拉选择，认证因素仍可排序/移除/添加。基础字段直接使用已发布Arc Input/Textarea，按钮和Select沿用紧凑Arc适配，Switch/Checkbox/Accordion/Badge直接来自SDK。保持保存与取消、Enter提交、保存错误保留草稿与Notification反馈，不显示Alert或加载圆圈。
- 高级设置默认折叠，使用Arc Accordion测量高度/弹簧/箭头动效；证书放在高级区，提供known_hosts输入与只读检查、Strict/AcceptNew策略、代理/跳板、四项时序、旧算法、Agent转发/提供方、X11和Agent身份管理。输入/下拉尺寸对齐；高级区滚动，保存/取消固定在底栏。未知身份不自动信任，AcceptNew继续由原服务按用户保存的策略处理。
- **本地呈现适配**：已发布Arc Dialog固定画廊尺寸且每次render抢焦点，无法直接承载这里的受控表单。因此vendor/arc-controls新增紧凑Dialog，复用SDK的ArcPresence、smooth spring和dialog_card_y_offset，应用类别内dialogs.rs仅管理模态内容、忙碌关闭保护、退出保留和焦点恢复；Kit base负责focus trap/窗口锚定。没有第二套SSH运行链或动画物理。编辑/导入透明背景，信任管理有遮罩，不新增弹窗阴影；底栏和滚动体分开。标题为普通紧凑标题，不声称复刻SDK展示页的SwapText标题动效。
- 修复共享Select组合边界：弹窗位于菜单之下；菜单宽度跟随触发器，认证长选项可指定更宽浮层，普通触发高度默认不变。触发器和菜单拥有不同FocusHandle，选择或Esc关闭菜单后还焦点到触发器，退出中的菜单不再吞掉父弹窗Esc；避免“一个Esc把表单也关了”或关闭菜单后失焦。文件选择按钮与输入底边对齐。
- OpenSSH导入提供原生文件选择、默认路径占位、Host别名、可选别名下拉、后台真实解析、有效地址/端口/用户/IdentityFile/ProxyJump预览，再回填新建表单；预览/应用均不保存，最终保存才调用原接口。更换路径会清除旧别名列表，输入变化清除旧预览；原解析器继续限制Include/ProxyCommand等能力，不私自执行命令或读取私钥。
- 测试按钮在行内显示测试中，走原begin_connection、主机密钥/认证挑战、respond与cancel接口；只有需要确认/认证时显示Arc模态，普通成功/失败回列表并用Notification提示。同一次获准transport通过generation校验后执行echo ok，检查退出码；失败不会被简单列表重读覆盖为“未知”。没有为测试创建第二个未获准连接。
- 主机信任620px弹窗按旧版显示算法/状态、指纹、来源、本地日期时间和最近成功认证；撤销先行内确认。轮换、审计分别切换管理内容；进入轮换不自动联网，显式探测后才能核验/确认，支持过期禁用与取消。known_hosts当前目标预览、批量文件预览、核验Checkbox、确认导入/取消、提交回执、刷新保留原服务边界；批量报告每页100条，审计逆序每页10条。导入/撤销/轮换后刷新列表，相关会话失效仍由原服务处理，不因关闭弹窗撤回已提交写入。

验证：

- 当前正常GPUI工作区相关32项通过，覆盖真实控件/存储保存重读、双列与440×500窄窗、固定底栏、初始折叠、认证下拉与Esc顺序/焦点恢复、Enter保存、导入解析和回填不落库、文件选择取消/成功、失败保留/重试/删除、原凭据适配及因素/代理身份变化清理、主机信任导入/撤销及审计、批量报告分页/核验，以及共享Select对应外观页回归。仅TCP拒绝路径使用本机临时关闭端口，未访问外部服务器。日志 .tmp/gpui-connections-validation.log；另有针对性焦点回归日志gpui-connections-focus-test.log。
- 当前工作区all-targets Clippy（-D warnings）通过；格式检查和实际程序构建通过，使用本workspace自己的target，不与源码快照共享。命令内仅设置应用dev/test opt-level=0，未改Cargo profiles；已知LNK4098链接提示保留。日志 .tmp/gpui-connections-{clippy-final2,fmt-verified,build-verified}.log。未修改公共后端契约，因此未重复根workspace和旧Tauri/Vite构建，不宣称其他未提交设置/SSH改动完整测试全绿。
- computer-use使用.tmp/gpui-connections-r038/user-data独立测试数据库核对空列表/按钮、原生居中弹窗、双列、认证菜单、高级区展开和滚动/固定底栏、取消关闭；实际输入独立preview-config和preview别名，调用原解析器得到preview.invalid:2202并回填新建表单，随后取消。最终正常构建另复核Laptop图标、认证长选项完整显示、Esc先关闭菜单再关闭表单，以及文件选择按钮底部对齐。没有在原生窗口保存凭据、调用系统Agent签名、探测真实SSH或改正式信任数据。带记录的连接卡片/信任管理由上述真实控件与存储回归覆盖；动效沿用Arc内核，未做逐帧/帧率量化。

保留项：真实SSH成功登录、主机首次/变更确认与键盘交互认证的远端端到端验收、系统Agent和X11服务、真实密钥轮换/活动Terminal清理、多DPI/IME及退出稳定性没有在本轮实际环境验证。远程文件/终端工作台入口仍是原迁移状态，本轮是设置里的连接管理，不能据此宣称整个远程工作台完成。旧前端保留，正式切换仍为0，桌宠继续暂缓。

## R039：连接页按参考图简化布局与移动添加入口（2026-11-29）

按用户本轮三张图调整连接设置的呈现，继续复用R038表单、OpenSSH导入、主机信任及原SSH服务。旧Tauri/React与其他设置分类不改动，没有新增依赖或连接/凭据接口。

- 空列表改为“来自此电脑的 SSH 连接”小标题、细分隔线、居中的设备图标/“通过 SSH 连接到远程设备”/紧凑“添加”按钮；去掉大卡片边框和阴影。保留低强调的OpenSSH导入入口。
- 复用旧前端Font Awesome Free Solid的faLaptop/faServer原始path/viewBox，作为两份SVG嵌入StudioAssets；空状态和列表不再用近似的Lucide设备图标。附Fonticons来源及CC BY 4.0署名/许可说明，运行无需node_modules。实际窗口发现GPUI Svg需要显式text_color，补齐明暗主题前景色后重新构建验证。
- 有连接时“添加”自动移到小标题右上侧，导入随同移到顶部；删除最后一条后自动恢复空状态居中入口。复用同一按钮/回调构造，没有两套创建逻辑或重复ID。窄窗允许标题操作区换行。
- 列表由多层圆角卡片改为紧凑分隔行：旧版服务器图标、名称、地址、文字状态和错误；保留直接测试按钮，将编辑/主机信任/删除收进右侧省略号操作面板。未将测试伪装成连接开关，不增加加载蓝圈。
- **本地呈现适配**：操作面板采用与已发布Arc Popover相同的Kit base Popover生命周期，入口复用紧凑Arc Button，淡入/位移直接调用arc_gpui 0.1.0的popover::enter_progress；只调整148px宽、6px圆角、无阴影的应用尺寸。外部点击/Esc关闭、Tab导航、Enter激活和焦点恢复由Kit base管理，先关闭面板再打开原Arc编辑/信任弹窗；不另造菜单状态机。与SDK原Popover一致没有退出过渡，不声称复刻DropdownMenu的悬停滑块效果。

验证记录：

- 正常GPUI工作区13项相关回归通过，覆盖空态居中、真实创建保存后入口在标题右侧、删除最后一条恢复空态、紧凑行高度、440px窄窗和菜单边界、菜单Esc/Tab/Enter与焦点恢复、编辑取消、原表单/认证菜单、高级滚动固定底栏、OpenSSH解析/选择、信任预览/核验/导入/撤销/分页、失败草稿重试及原Host入口。继续使用独立测试存储；仅既有拒绝路径测试使用本机临时关闭端口，不访问真实SSH。日志.tmp/gpui-connections-r039-tests-final.log。
- all-targets Clippy（-D warnings）、格式检查与正常工作区实际程序build均通过；记录见.tmp/gpui-connections-r039-{clippy,fmt,build}.log。使用正常workspace独立target，命令内仅降低应用dev/test opt-level=0，未改项目profile；保留既有LNK4098链接提示。不重复无后端/旧前端变更的根workspace或Tauri构建。

- computer-use在.tmp/gpui-connections-r039/user-data独立测试数据库和本轮程序副本检查空状态标题/分隔线/居中说明和按钮、添加打开原Arc居中表单及Esc关闭恢复。最终正常构建另复核旧版Font Awesome两枚图标确实可见；未在原生窗口保存凭据或连接真实主机。有连接列表、顶部入口迁移和更多菜单由上述带真实控件/测试存储的回归覆盖；没有进行真实原生窗口的带记录列表截图或逐帧动画验收。仅关闭本轮验收副本，保留用户原窗口。

正式切换仍为0，旧前端保留，桌宠继续暂缓。真实SSH/系统Agent/主机密钥轮换的远端验收、多DPI/IME和帧率量化仍按R038保留，不由本次视觉调整视作完成。

## R040：连接页顶部操作与子页面内弹窗定位（2026-11-29）

按用户最新截图修正R039布局，范围仅连接设置及其紧凑Arc Dialog适配；原React/Tauri继续按渐进迁移约定保留，不修改SSH后端或其他设置内容。

- “导入 OpenSSH 配置”和“添加”始终在小标题右侧，空列表/带记录共用一处渲染和回调；删除空状态底部的两个按钮容器及有记录才显示顶部操作的分支。窄窗仍允许操作区换行。
- 弹窗与遮罩改由连接子页面的全尺寸absolute容器布局，继续使用GPUI deferred绘制优先级；移除viewport尺寸读取和Window anchored原点定位，不再按整个窗口居中，也不增加测量缓存/帧后校正。最大宽高受当前页面内16px留白约束，长表单仍只滚动正文、底栏固定。
- 统一轻遮罩和较清晰的主题前景色边框，覆盖范围仅当前连接子页面，左侧设置栏/标题栏保持原样；无弹窗阴影。新建/编辑、导入、主机信任、认证挑战沿用同一弹窗组件、ArcPresence/弹簧和原焦点/忙碌关闭保护。
- 清理Dialog/Entry/Spec的dim字段、builder及两处赋值，不保留透明/深色两套旧路径；移除已被Font Awesome替换且无调用的Laptop图标打包项。Server仍有远程页/MCP等真实消费方，因此保留。fields::card仍由导入预览、主机信任及密钥检查使用，没有误删有效复用组件。生产Rust代码本轮24行新增、56行删除，净减少32行；额外增加的是实际行为回归。R039上一轮已删除179行旧列表布局，并非仅追加第二份页面；旧Tauri完整前端保留是迁移要求。

验证：

- 先运行新增定位/顶部入口回归，两项在修改前实际失败：空态按钮仍在底部；带侧栏Host中modal中心x=530而当前页面中心x=672.5。修正后正常GPUI工作区相关14/14通过，日志.tmp/gpui-connections-r040-{before,tests}.log。新增覆盖新建/导入在首帧按真实子页面中心、遮罩bounds等于页面bounds、切换分类可用、侧栏收纳后重新居中；原CRUD/失败重试/认证下拉/固定底栏/440px窄窗/导入解析/主机信任/更多菜单键盘与焦点回归继续通过。
- 正常工作区all-targets Clippy（-D warnings）、fmt与实际build通过，日志.tmp/gpui-connections-r040-{clippy,fmt,build}.log。仅命令内设置应用dev/test opt-level=0，未改profile或共享快照target。保留既有LNK4098链接提示；无后端及旧前端变更，未重复根workspace和Tauri构建。
- computer-use使用.tmp/gpui-connections-r040/user-data独立数据库和当前构建程序副本验收：空态右上角两入口、新建弹窗相对展开侧栏后的页面居中、仅页面变暗且弹窗白底边界清晰、侧栏收起后弹窗实时重新居中、Esc恢复页面、导入弹窗在收起侧栏后页面居中。首次验收副本窗口在导航前退出，未获得失败日志；重新启动同一构建后完成上述检查，不能据此宣称退出稳定性已专项验证。未保存凭据、导入真实配置或连接远端，结束后仅停止本轮副本，未停止用户应用。

未完成/边界：未做多DPI/IME、真实SSH和逐帧动画/帧率专项验收，继续沿用R038/R039保留项。旧前端保留、正式入口未切换，桌宠暂缓。

## R041：钩子已保存区域恢复旧版横向标题行（2026-11-29）

对照用户标注与旧HooksSettings中saved区域的mb-2 flex items-center justify-between/空态py-2实现。根因是新版把标题、groups数量依次加入flex_col，导致数量另占一行；不涉及保存接口或钩子运行逻辑。

- 在原saved_list内将标题和真实groups数量合并为独立横向行，左右对齐、垂直居中、宽度与编辑区一致；原纵向外层只负责标题行和列表，不增加第二份页面或额外卡片。加载态仍保留，空态改为下一行灰色“暂无保存的钩子”，对齐旧版文字、12px字号和上下留白。新增/删除后数量继续来自原Snapshot。
- 新增可访问标签及可观测ID，并修正原Host回归等待条件：已有未提交页面实现只在加载失败时显示hook-refresh，应等待真实已加载的数量元素。只提交这处等待条件、saved区域布局、独立回归与模块注册；没有提交或覆盖其他已有Arc按钮/编辑器/提示/钩子行改动，旧React/Tauri保留。
- 正常工作区3项回归通过：实际布局验证标题与数量同高、左右贴齐编辑区、空态位于下一行；真实保存后数量变为1且空态移除；原Host格式化/保存/确认删除，以及后端追加/删除/拒绝陈旧与无效草稿均通过。测试只用独立存储和不会执行的fixture命令，从未点击测试命令入口。补充观测标签后，修正前布局断言实际复现标题y=562、数量y=590的纵向排列。日志.tmp/gpui-hooks-r041/{before-layout,tests}.log；早期测试文件通配导入导致test宏递归，改为显式导入解决，没有提高recursion_limit。
- all-targets Clippy（-D warnings）、fmt、实际build与diff检查通过，日志同目录{clippy,fmt,build}.log。命令内应用dev/test opt-level=0，未改profile、依赖或共享快照target；保留既有LNK4098链接提示。无后端/旧前端变更，未重复根workspace或Tauri构建。
- computer-use在.tmp/gpui-hooks-r041/user-data独立数据库和当前构建副本中核对标题左/数量右、与编辑框等宽和下方空态；带记录及删除由真实控件回归覆盖。原生窗口未保存钩子、未执行命令，结束后仅停止本轮副本。

边界：本轮修正用户标出的排列，未重写整页；旧版截图“内置2”来自Tauri专用effective-hooks投影，原生Snapshot仍只返回用户/插件groups，本轮没有硬编码补这个数字。多DPI/逐帧动画及真实钩子执行不属于本次验收。正式入口未切换，旧前端保留，桌宠暂缓。

## R042：远程工作台交互与原生终端调研方案（2026-11-29）

本轮仅调研和制定逐步复现方案，见 [gpui-remote-workbench-plan.md](gpui-remote-workbench-plan.md)。没有新增远程页面功能、安装终端依赖或修改产品运行链，不能标为远程工作台已迁移。

- 对照用户六图，读取旧 RemoteSidebar/RemoteView、SSH挑战/认证、终端controller/输入策略/工作区、双栏文件/操作/传输/外部编辑与转发调用链；核对原生remote占位入口、设置连接测试流程及现有SSH/终端/文件服务。明确图四是成功前的主机核验；进入页面自动打开选择器是用户本轮要求，旧代码仅手动打开。取消后不循环弹出，返回存活工作台不重复连接。
- 官方检索服务503后，直接读取crates.io包元数据、发布源码、docs.rs和官方仓库。建议Alacritty 0.26.0纯仿真配当前GPUI绘制，复用原TerminalSessionBackend、字节cursor与输入租约；不采用第二套PTY。补充Bezel 0.2.34的选择/回滚/键鼠和媒体模块证据，但其bezel-gpui/theme与当前Kit类型来源不同，仅列适配探针/参考；gpui-terminal 0.1.0仍缺鼠标选择和回滚导航。WezTerm/vt100保留备选，Zed GPL终端模块只作架构参考。
- P0提取公共连接表单/挑战，P1真实连接选择，P2新建/核验/认证，P3离线终端探针，P4单SSH终端，P5双栏文件浏览，P6文件操作与传输，P7终端高级功能/转发，P8文件预览/辅助面板/整体验收。每步列UI交互、真实服务、错误/取消/过期、验收和未完成边界；设置页与Remote不互相引用，不复制第二套服务或传输队列。
- 记录Arc组件/分栏、页面内居中轻遮罩/无阴影、不使用Alert或额外蓝圈、输入/回滚/录制/传输预算、可见行绘制与虚拟文件列表要求；性能指标是后续测量目标，不宣称已有速度结论。

验证边界：本轮核对源码/官方发布清单、文档本地路径与diff空白；没有运行Rust产品编译、终端兼容性探针、真实SSH/SFTP、原生窗口交互或性能基准。下一步为P0/P1，等待用户后续执行指令；旧React/Tauri保留、正式入口未切换，桌宠继续暂缓。

## R043：远程页与连接设置共用配置和管理组件（2026-11-29）

范围为远程方案P0/P1：接通配置选择与管理，不在本轮启动SSH连接、执行测试命令或打开PTY。旧React/Tauri和其他已有未提交改动保留。

- 将原settings/connections下的表单、认证字段、导入、主机信任、测试流程和列表实现迁到中立features/ssh_connections；设置分类目录保留自己的路由注册，远程插件只引用公共ConnectionManager，不跨页面引用设置业务。文件是移动和复用，没有复制第二套表单、服务、配置或凭据存储。两个入口均调用原backend::connections与同一个SshService；只读DTO不回显密码/私钥。
- 远程页首次进入且无选择时自动打开真实Arc选择弹窗，提供原连接名称/地址、选择、新建、编辑、OpenSSH预览导入、主机信任和删除。选择仅保留配置ID和当前DTO投影，显示“已选择”，不把保存状态或历史在线状态冒充真实已连接；核验/认证续接与成功后进入工作台仍属P2及以后阶段。远程删除采用原版二次点击确认，关闭菜单会重置确认；设置页保留原直接删除行为。
- 新建、编辑、导入复用设置已有Arc字段/高级选项/Agent和信任能力；仅绘制最上层打开的弹窗，取消或保存后恢复选择列表，OpenSSH应用表单后取消/保存仍回列表，不叠加常驻遮罩。沿用Arc弹簧/Presence、紧凑按钮、页内居中轻遮罩和无阴影；通知统一feedback，不使用Alert或额外蓝圈。移除旧占位connection_dialog与失去消费方的unavailable辅助函数。
- 取消选择框不在render循环重开；重新激活无选择的远程页可再次打开，已有选择则保留并重新读取配置。设置连接分类重新激活也刷新，因此两处保存修改通过原存储互相可见，不另设同步缓存；远程侧栏调宽/收纳及返回原页面保持原边界。
- 回归定位到弹窗栈生命周期缺陷：子表单退出动画期间仍保留在entries尾部，旧close/dismiss只取last而忽略open，恢复后的选择框无法立即关闭。改为只操作最上层open条目，退出动画继续按原ID清理，不增加延时补丁或另一套弹窗状态机。排查时尝试的额外通知层已删除，配置加载本身正常。
- 连接字段依赖的纯展示card/row提取到ui/form_layout，设置controls重新导出原边界，避免公共SSH组件反向依赖设置页面；已有未提交的其他控件改动不随本轮提交。

验证：

- 正常GPUI工作区16项相关回归通过：远程3项、公共连接组件12项、原设置Host的SSH表单1项。覆盖真实创建/编辑/保存及跨页面读回、选择不触发连接、OpenSSH真实解析/导入/取消、两级弹窗和焦点恢复、侧栏收纳/调宽/返回、删除确认，以及原认证字段/密钥清理/主机信任/失败草稿保留/窄窗键盘回归。数据使用测试内存数据库、MemorySecretStore和临时配置文件；原拒绝路径测试仅访问本机临时关闭端口，不连接真实SSH。日志.tmp/gpui-remote-r043/{before,tests-delivery,shared-tests,host-tests}.log；最初自动打开断言在原实现实际失败。
- 正常工作区all-targets Clippy（-D warnings）、格式与diff检查通过，日志.tmp/gpui-remote-r043/{clippy,fmt}.log。仅命令内降低应用dev/test优化，测试启用incremental以复用编译产物，未修改Cargo profiles、依赖或共享源码快照target。无后端/旧前端契约变更，未重复根workspace和旧Tauri/Vite构建。
- 当前正常GPUI工作区cargo build实际完成最终代码编译/链接并生成947cf18f678ce61f/out/deepagent_desktop_gpui.exe，保留既有LNK4098提示；命令最终在覆盖target/debug/deepagent-desktop-gpui.exe时因用户仍运行的旧预览进程11904锁定文件而失败（os error 5）。没有停止该用户进程，也没有把整条build命令描述为成功；使用该次新链接产物的副本完成窗口验收。旧预览退出后才能更新默认cargo run入口。日志.tmp/gpui-remote-r043/build.log。
- computer-use在.tmp/gpui-remote-r043/user-data与独立workspace启动最终产物副本，核对自动选择弹窗、新建表单/取消回列表、OpenSSH导入/Esc回列表、再次Esc关闭、手动重开、页内轻遮罩与无阴影、侧栏收纳后重新居中。实际窗口发现并修复full_surface按钮被侧栏拉满高度及远程内容未绘制workspace底色的透底问题；增加36px行高/顶部位置布局回归，最终窗口已复核紧凑入口和工作区底色。配置带记录/编辑/保存/删除由真实控件回归覆盖，窗口中未保存凭据、导入正式文件、连接主机或启动PTY；验收结束仅停止本轮副本。动效使用Arc既有实现，未做逐帧量化、多DPI/IME或退出稳定性专项验收。

未完成：选择后真实begin/respond/cancel连接续接、新建后自动连接、SSH终端、协商/转发工作台和双栏文件工作台；没有新增Alacritty依赖或声称终端完成。生产入口未切换，旧前端保留，桌宠暂缓。

## R044：远程连接核验、认证与真实连接续接（2026-11-29）

范围为远程方案P2。先核对旧SshConnectionFlow/SshHostKeyPrompt/RemoteSidebar以及原SshService的begin/respond/cancel、主机信任和connection_details实现。连接管理继续使用R043公共组件和同一份配置，不修改共享SSH服务或协议。

- 选择已保存连接、新建/导入表单首次保存成功后调用原begin_connection；编辑保存只更新配置、不自动连接。连接成功再读取connection_details，持有本次transport_generation后才显示成功；不把缓存在线状态当成认证结果。远程成功不执行echo测试命令、不创建PTY，设置页的显式测试按钮继续保留原echo测试路径。
- 共用主机核验与认证控制器，拆为flow/challenge、requests、layout和connection状态模块。核验显示目标/跳板、路由与端点、算法、指纹和本地格式有效期；必须勾选核验才可仅本次连接，后端can_save为真才显示保存并连接。认证支持私钥口令与多提示keyboard-interactive，echo=false使用masked输入，提交/取消/失败/替换挑战均清空响应；支持Enter提交。弹窗继续用Arc页内居中、轻遮罩、无阴影、焦点与动效，不使用Alert或蓝圈。
- 连接状态区分连接中、待核验、待认证、已连接、失败、取消和断开；失败保留真实原因与重新连接按钮。每个Flow按实体身份隔离，校验connection/attempt/challenge、主机角色/路由与有效期；忽略旧响应并清理其挑战，旧流程不得覆盖新连接或关闭新弹窗。界面过期会阻止提交，后端仍为最终有效期/信任权限权威。
- 在既有PagePlugin注册表增加可选on_deactivate，Host仅调用生命周期回调。离开远程/连接设置页取消待处理UI流程，保留已成功连接；返回远程页验证同一配置与transport代际，不以旧快照伪造在线。取消挑战使用原cancel_host_key或cancel_connection_attempt，未新增取消中心；网络请求已发出时保留结果回收控制器，迟到挑战收到后清理，不按连接ID粗暴断开其他消费者共享的transport。
- 测试仅额外显式使用锁文件已有的russh 0.65.2/rand 0.10.2作为dev-dependencies，构建本机随机端口SSH夹具；没有新增产品依赖、替换配置存储、修改SSH认证/信任规则或提前接入Alacritty。

验证：

- 正常GPUI工作区23项相关回归通过：公共连接/挑战18项、远程流程3项、原设置Host表单1项与全设置分类挂载1项。新夹具只监听127.0.0.1随机端口，使用独立MemorySecretStore/测试数据库、临时known_hosts和内存生成的测试密钥；未读取正式凭据、连接外部主机或运行真实Shell。真实协议覆盖仅本次不持久化、保存信任写原store、拒绝/取消后重试、多提示MFA、加密私钥口令、响应清空、generation确认、断开复查和离开页面取消。夹具统计会话通道为0，远程成功未执行echo或创建PTY；过期/错误作用域/旧流程迟到的回归覆盖UI隔离。日志.tmp/gpui-remote-r044/{connection-delivery,remote-delivery,settings-host,routes}.log。
- all-targets Clippy（-D warnings）、格式及diff检查通过。仅命令内应用dev/test opt-level=0与测试incremental开关，未改Cargo profiles、依赖版本或与源码快照共享target。新增直接测试依赖使用原锁定版本，Cargo.lock只追加本应用的两条dev依赖引用；未修改共享Rust行为或旧前端契约，未重复根workspace/Tauri/Vite构建。日志同目录{clippy,fmt}.log。
- 正常工作区cargo build已完成编译/链接，但最后覆盖target/debug/deepagent-desktop-gpui.exe时被用户正在运行的旧进程11904锁定，命令最终失败（os error 5）；保留既有LNK4098链接提示。没有停止用户进程，也不把整条命令写为成功；采用本次同工作区新链接产物的隔离副本做窗口验收，默认cargo run入口待旧预览退出后更新。日志同目录build-delivery.log。
- computer-use使用.tmp/gpui-remote-r044/user-data及独立workspace，配置只有本机关闭端口、测试用户名和临时不存在的密钥路径，不含正式凭据。核对真实配置列表、选择后发起请求、连接失败的原Notification/原因、保留选中名称、实际点击重新连接。窗口发现重试按钮受Arc默认self_start影响靠左，改为在状态区独立居中行，添加真实布局断言后3项远程回归通过。最终链接产物副本已复验按钮在内容区居中，点击后再次收到真实连接拒绝通知；验收结束仅停止本轮副本，保留用户旧窗口。主机核验/认证成功由上述真实SSH协议+GPUI控件回归覆盖，未在原生窗口填写凭据或保存信任，也未进行公网SSH、系统Agent、真实跳板/代理、多DPI/IME或逐帧动画专项验收。

未完成：原生终端仿真/绘制与真实PTY、双栏文件工作台、协商/转发详细面板仍属P3及以后阶段。生产入口未切换，旧React/Tauri保留，桌宠暂缓。

## R045：Alacritty 原生终端离线探针（2026-11-29）

范围为远程方案P3，说明见 [gpui-terminal-probe.md](gpui-terminal-probe.md)。没有接入真实Shell或提前启动PTY；远程连接、旧React/Tauri和桌宠范围保持既有约定。

- 核对Alacritty 0.26.0正式发布包与Bezel 0.2.34的发布源码/依赖，锁定Apache-2.0的alacritty_terminal并关闭可选serde。Bezel依赖另一套bezel-gpui/theme/ui和媒体层，本轮采用当前GPUI的独立Element适配，不混用实体/窗口，也不宣称已跑双renderer性能比较。Cargo.lock新增7个包，没有升级已有依赖版本；所有Arc控件仍来自既有已发布SDK。
- 新增中立features/terminal：分离原始字节、仿真、固定探针调色板、网格/块字符绘制、键盘编码、IME、交互视图和独立probe窗口。只绘制可见网格，ASCII合批、中文/emoji/组合字形按列定位，背景合并，常见块/象限字符几何对齐设备像素；支持基础颜色/真彩、反色、下划线、光标形态、回滚、拖选/词/行/矩形选择、复制、交替屏与resize/reflow。回滚上限10000行，网格上限500×300，解析内部分块/输入/查询回复有界，同步更新有结束/超时处理。
- 新增--terminal-probe启动分支，在backend::init之前打开固定字节窗口，不读业务数据库/凭据、不连接网络或创建进程/PTY。Arc工具栏只控制固定样本；输入和查询回复分离，仅进入内存/底栏，不回显为ANSI、不写Shell或日志。终端输出触发的OSC52禁用，URL/标题/进程事件不授予OS访问。普通产品入口和远程成功后的待迁移状态未切换。
- 字节边界回归实际发现VTE 0.15的advance_partial_utf8在恢复“· 中文”时可能消费后续空格而未打印，首轮split=22失败。读取发布源码定位后增加最多3字节的不完整UTF-8后缀缓冲，原始非法字节/ANSI仍原样传递，不改Cargo缓存或另写ANSI解析器；完整逐字节/每边界回归已通过。

验证：

- 当前正常GPUI工作区13项终端回归全部通过，另有3项远程页和1项全设置路由回归通过，共17项。覆盖跨块UTF-8/ANSI、宽字符/emoji/组合字符、颜色/宽字符光标覆盖/交替屏、查询响应和OSC52禁用、reflow、历史/快照上限、回复洪泛明确失败、同步更新超时、特殊键/修饰键/应用光标/bracketed paste、实际GPUI工具栏/滚轮/拖选/复制/提交和预编辑、UTF-16代理对、输入上限及1/1.25/1.5/2倍模拟缩放。日志.tmp/gpui-terminal-r045/{tests-final,remote,routes}.log。初次测试编译的Keystroke::parse静态生命周期标注已修正；tests-2中11项通过、1项边界失败，修正根因后才完成终端验证。
- 离线固定样本观测：未优化test profile解析1843200字节117.262ms，4800个可见单元快照0.245ms。仅是本机一次CPU观测，不是发布性能、GPU/呈现帧率或端到端按键延迟承诺。
- 当前工作区all-targets Clippy（-D warnings）与格式检查通过，日志同目录{clippy-final,fmt-final}.log。命令仅设置本应用dev/test opt-level=0及测试incremental，未改Cargo profiles或共享快照target；实际编译器rustc 1.100.0。没有改变共享后端/旧前端契约，未重复根workspace/Tauri/Vite构建。
- 正常工作区cargo build完成产品编译/链接，生成acbe74bb9878ad5d/out/deepagent_desktop_gpui.exe（188434944字节）；命令最后因用户旧进程11904锁定target/debug/deepagent-desktop-gpui.exe而失败（os error 5），不能称整条build成功。保留既有LNK4098链接提示，不停止用户进程。使用该次新链接产物副本进行窗口验收，用户退出旧预览后可重新cargo run更新默认入口。日志同目录build.log。
- computer-use核对独立离线窗口的中文/emoji/组合字符、颜色/反色/下划线、块/象限几何、光标、查询回复和固定bracketed paste字节、交替屏/主屏恢复、实际回滚与选区高亮、最大化/还原后内容保留。边缘拖动未触发窄窗resize，未将其计为窄窗原生验收；尺寸/reflow及多倍缩放由控件测试覆盖。未通过原生窗口输入凭据、执行命令或改安全设置；Windows真实IME候选选择仍未手动验收。结束只停止本轮副本。
- 既有可选performance::frame记录180个原生窗口CPU帧，首帧28.431ms；其后中位数4.370ms、p95 8.719ms、最大25.247ms。样本含工具栏/回滚/选区/最大化操作，不含真实网络、GPU呈现或端到端键入；不是稳定60fps或延迟达标证明。日志同目录native-stderr.log，仅包含CPU耗时，不记录终端输入/输出。

未完成/边界：P4的TerminalSessionBackend真实输入输出、订阅/补读、cursor/gap/EOF、连接代际、输入租约/锁定/接管/排队和危险粘贴确认仍待接入；探针编码不能替代这些策略。文件工作台仍属P5以后。复杂ZWJ emoji、Kitty键盘/鼠标报告、图片协议、明暗主题投影、搜索/链接、光标闪烁、多会话与真实TUI未宣称兼容；实际Windows输入法候选选择/跨屏DPI和持续远程性能仍需专项验收。旧前端保留，生产入口未切换，桌宠暂缓。

## R046：单个真实 SSH 原生终端（2026-11-30）

范围为远程方案 P4，细节见 [gpui-ssh-terminal.md](gpui-ssh-terminal.md)。接通 R044 的认证连接与 R045 的 Alacritty 网格，旧 React/Tauri 入口保留；文件工作台继续留给 P5。

- 新增 `backend/terminal` 有界工作者，复用同一个 SshService、SshTerminalSessionBackend、SqliteTerminalLeaseStore 与原 read/write/resize/close、订阅、锁和输入租约。没有新建 PTY、字节存储、权限或审批中心。打开前后核对 transport generation，取消迟到打开会清理其 session，关闭不按连接 ID 断开其他消费者。
- 新增独立 LiveTerminal、会话内粘贴策略/普通 Arc Dialog 与单终端 Workbench。顶部文件/终端标签、离开返回保留同一会话，终端容器沿用 Arc Resizable；支持显式关闭/重新打开，左侧展示真实协商算法。锁定、显式接管、关闭/失败/退出有独立状态；密码提交、取消或隐藏后清空，错误走既有 Notification，不使用 Alert。
- 输出先订阅再补读，解析 ACK 后推进 UI cursor，处理 gap/truncated、EOF 和不完整 UTF-8；有界事件队列防止无限堆积。隐藏视图继续解析但不触发无效重绘。输入批次 64 KiB、总预算 256 KiB，粘贴整次先预留再分块写；resize 合并最新尺寸。保留原 durable cursor 语义，不将 UI ACK 冒充后端持久化确认。

验证：

- 正常工作区 `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 terminal -- --nocapture --test-threads=1`：26 通过、1 个手动窗口夹具按设计忽略。覆盖原离线网格、真实 loopback SSH 的中文/emoji/Ctrl+C/查询响应、粘贴取消与确认、锁定/解锁、外部夺租约/显式接管、续租失败、resize、订阅/ACK/gap/EOF、拒绝 Shell、代际拒绝、取消迟到打开和关闭清理。日志 `.tmp/gpui-terminal-r046/tests-verified.log`。
- 同一次测试编译产物继续运行共享连接 18 项、远程页 4 项、宿主 10 项和路由 1 项，全部通过；去除与 terminal 筛选重复的一项，共 58 项不同回归通过。日志同目录 `{connections,remote,host,routes}-verified.log`。仅设置本应用 dev/test opt-level=0 和测试 incremental，没有修改 Cargo profiles。
- 集成测试最初抢在连接弹窗退场前点击，后续又点击了成功 Notification 覆盖的右上角关闭区域。按实际浮层生命周期等待/清理提示后通过；补充工具栏与终端区域不重叠的布局断言。撤掉调查期间的焦点调整与诊断代码，没有修改公共通知行为。
- 当前正常工作区 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 完整通过，默认 exe 已更新；本轮没有遇到 R044/R045 的旧进程文件锁。all-targets Clippy（`-D warnings`）与格式检查通过，保留既有 LNK4098 链接提示。日志同目录 `{build,clippy,fmt}-verified.log`。未改共享后端/TypeScript 契约，未重复根 workspace 和旧 Tauri/Vite 构建。
- computer-use 在独立数据目录与独立 workspace 的本次构建副本上，连接本机固定协议夹具，核对中文/emoji 网格、真实协商信息、文件/终端标签切换、侧栏收起/展开后的内容重排、显式关闭/重新打开、返回主窗口与窗口正常退出。没有通过终端 UI 输入命令、填写认证或改安全设置。窗口测试夹具初次误放在 `ssh/`，查证 UserPaths 后将测试配置放入 `deepagent-ssh/`，并修正夹具使用 UserPaths 派生路径；未修改产品数据目录逻辑。验收后仅关闭本轮副本和本机夹具，应用 stderr 无清理错误。

未完成/边界：文件读写/双栏/传输、转发、多终端/多分栏、搜索/录制等仍待 P5～P8。当前终端颜色/字体沿 R045 默认值，完整主题/终端偏好投影未接。外部主机上的真实 Shell/TUI、实际 Windows IME 候选选择、跨屏 DPI、长期输出及断线性能尚未验收；本机协议夹具不代表这些场景通过。生产入口未切换，旧前端保留，桌宠暂缓。

## R047：双栏只读文件工作台（2026-11-30）

范围为 P5 的只读文件核心，入口“更多 → 远程连接 → 连接成功 → 文件工作台”，对照、边界见 [gpui-file-workspace.md](gpui-file-workspace.md)。保留第四步的单终端与原 React/Tauri。

- 一个 FilePanel 复用两次，默认左本地/右当前 SSH，可分别搜索与选择已配置端点、输入路径、后退/前进/上级/刷新、收藏、筛选、按名称/精确大小/修改时间排序、勾选、复制首个选中项名称/路径及显示数量。目录双击进入，符号链接不自动跟随。键盘选择与滚动留在当前面板，不触发另侧导航。
- 后端适配仅调用既有 list_endpoint/SshService，读取前后校验 transport generation；每侧一个进行中请求和一个最新待处理路径，序号/端点隔离迟到结果。失败保留旧列表上下文但禁用旧数据操作，使用既有 Notification 与明确错误状态，不使用 Alert 或加载蓝圈。首次本地路径沿旧 terminal_cwd 的当前项目规则，已有历史优先。
- 虚拟列表只绘制可见行；历史 100/收藏 50 的边界沿旧版，按面板侧与端点保存到同一 DocumentStore 界面偏好，写入串行合并。文件双栏复用 Arc Resizable，CompactInput 依已发布 Arc Input 做 30px 工具栏适配；生产依赖未新增，测试直接引用锁文件已有的 russh-sftp 2.1.1，没有升级依赖版本。
- SSH“在此打开终端”弹出内容区居中的普通 Arc Dialog，取消保留原会话，确认才替换当前单终端。规范路径/代际经原后端重新核验，cwd 通过原 TerminalOpenRequest 传递，不向现有 PTY 注入 cd 文本。原版新终端标签行为待 P7；中间复制按钮保留布局并禁用，传输/属性/修改/解压/外部编辑待 P6，文件预览待 P8。
- 原生窗口查出公共 Arc Select 菜单没有阻挡底层鼠标命中，排序可能改变文件选择：在菜单真实 hitbox 增加 occlude，并补“排序不改变选择”回归。空目录提示移到列表顶部，排序弹出层保留能显示完整“修改时间”的宽度。未改其他页面业务。

验证：

- 正常 GPUI 工作区 `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 plugins::remote -- --nocapture --test-threads=1`：10 项通过。最后补齐当前项目默认路径后，再运行 `remote::files` 的 6 项，全部通过。覆盖真实本地/SFTP 列表、中文/长名/符号链接、u64 大小、筛选与排序、鼠标/键盘选择、剪贴板、历史导航、收藏保存、左右端点切换、慢请求迟到隔离、权限错误恢复、10,000 行虚拟化，以及目录 Shell 的弹窗取消/确认和会话隔离。日志 `.tmp/gpui-files-r047/{tests-verified,files-final}.log`。
- 同次应用测试产物继续运行 terminal（27 项通过、2 个窗口夹具按设计忽略）、ssh_connections（18 项）、host::tests（10 项）、registry（1 项）、browser::tests（3 项），均通过；与上项去重后共 67 项不同回归。终端编码/租约、设置连接共享、导航和既有 Arc 下拉保存没有回归。日志同目录 `{terminal,connections,host,routes,browser}-verified.log`。
- 最终正常工作区 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 完整通过，默认 exe 已更新。all-targets Clippy（`-D warnings`）、格式及 scoped diff 检查通过。仅为本次命令设置应用 dev/test opt-level=0 与测试 incremental，未改 Cargo profiles，未使用源码快照共享 target；保留既有 LNK4098 链接提示。日志同目录 `build-final.log`、`clippy-verified.log`、`fmt-final.log`。未改共享后端/旧 Tauri 契约，未重复根 workspace、Tauri/Vite 构建。
- computer-use 使用本工作区新链接产物副本及独立数据根/临时工作目录，连接只读本机 SFTP 夹具；核对文件双栏、目录双击/后退、收藏展示、Arc 拖动分栏与侧栏收纳、长文件名截断、精确大小。发现菜单穿透和空态位置后，使用修正 UI 的新构建副本复验：排序后仍 0/4 选中、修改时间完整显示、空目录提示在列表顶部、目录终端确认框内容区居中并可取消。最后的当前项目默认路径调整由控件/接口回归覆盖，未重复同一布局的窗口验收。原生窗口没有输入终端命令、填写认证或改安全设置；确认执行目录 Shell 由协议控件测试覆盖。应用与本机夹具均已退出，stderr 无清理错误。
- 测试初期修正了新测试宏的通配导入递归问题、异步输入/下拉退场时序，以及 `input("")` 不会删除已选中文字的测试辅助函数问题；没有为此修改产品等待时间或取消组件动画。窗口测试发现的问题按真实命中/布局边界修复后才完成验收。

未完成/边界：P5 的本地“在此打开终端”尚未接入本地 PTY，入口禁用；实时跟随 Shell cwd 缺原生 metadata 消费端，未用初始路径冒充实时目录。这两项仍需补齐，不能将 P5 或旧版 FileWorkspace 整体标为完成。旧 SSH list_endpoint 先完整读取目录，本轮只能拒绝展示超过 10,000 项的结果，不宣称已实现网络流式分页/前置内存上限。真实外部 SFTP 服务、网络断线恢复性能、跨 DPI/系统 IME 和大目录呈现帧率未专项验收。生产入口未切换，桌宠暂缓。

## R048（2026-11-30）：P6 文件操作与传输闭环

入口：更多 → 远程连接 → 选择并连接 → 文件工作台。实现和边界见 [gpui-file-operations.md](gpui-file-operations.md)。旧 React/Tauri 保留，生产入口未切换。

本轮接入：

- backend/file_ops 按原 Tauri 装配惰性单例 TransferCoordinator + ExternalEditorService，复用同一 SSH、SQLite remote_transfers_v1 与原取消树；没有创建第二份队列、存储、权限或外部编辑回传链。
- 左右复制、本地↔SSH 文件/目录上传下载、SSH↔SSH 中转复制和原直连 probe/SCP/rsync 入口；保留 16 项批次、链接限制、目录合并、generation/fingerprint、Ask 冲突阻断、部分入队前缀和剩余项续交。本地→本地明确提示不支持。
- 默认收起的传输列表，真实进度/状态/速度/数量/目标回执/清理警告、取消、普通传输重试、清理已结束任务；运行中文件/目录冲突原样回复 version/id/attempt，剩余文件范围随 nonce 重置。跳过/合并等保持旧版直接操作；覆盖与整个目录替换使用普通 Arc Dialog 再确认。
- 属性默认 lstat、显式 realpath、八进制 chmod/递归预览确认、安全解压预览与入队；上传/下载表单区分文件保存路径与目录父路径。解压展示安全配额、总量及前 50 项摘要。
- 外部编辑程序选择、默认关闭自动回传、真实文件观察/条件上传、暂停/恢复、另存为、重新下载、覆盖远程及关闭恢复；关闭保留本地文件并通知恢复路径。打开成功后偏好保存失败单独提示，不把它当成编辑启动失败。
- 操作、任务、冲突与编辑会话分文件组织；Arc 紧凑按钮/输入/Select/Checkbox/普通 Dialog，子页面居中、轻遮罩、无阴影、进退场动画和焦点恢复，提示使用 Notification。隐藏页不做无效刷新；终态合并刷新目录；离开页只停止观察；退出应用有界等待原队列取消清理。

实际验证：

- 当前正常工作区 `cargo check --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline --tests -j 2`、all-targets Clippy（`-D warnings`）、`cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check`、scoped diff whitespace 检查通过。最终实际 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 通过，正常 target 的可执行文件已更新。仅对命令设置应用 dev/test opt-level=0 与 test incremental，未改 Cargo profiles/依赖；保留既有 LNK4098 链接提示。
- `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 native_file_ops -- --nocapture --test-threads=1`：最终 8 项通过。5 项后端真实协议测试覆盖文件上传/下载与内容哈希、冲突/保留两者重试、目录合并与 nonce 拒绝、取消/暂存清理、观察退出不取消任务、SSH 中转/fingerprint、lstat/realpath/chmod/旧代际拒绝、清理记录不删文件、外部编辑自动回传/远程冲突/另存为恢复/重新下载备份/关闭保留文件。3 项 GPUI 控件测试覆盖真实复制预览/入队/目录刷新/属性与居中、部分提交不重复前缀、目录合并直接执行及覆盖确认/取消。
- 外部编辑测试使用已编译测试程序的 list-only 模式作为无编辑行为的进程替身，没有启动用户编辑器或执行 Shell；下载、观察、条件回传、队列和恢复文件均为真实服务。新测试曾错误假设 save_as 即时返回 task_id，核对原服务后改为等待既有观察器与真实发布结果，没有修改产品轮询周期来迁就测试。
- 安全解压原内核的 Linux Python 测试 11 项全部通过，覆盖路径穿越、重复/类型冲突、符号链接/特殊项/稀疏文件、配额、预览后源/目标变化、跳过/覆盖、Unicode/二进制/空目录、tar gzip 与清理。使用本机已有容器镜像，关闭网络、只读挂载两个源文件、只读根目录，临时文件仅写 tmpfs；按旧测试预期的导入布局挂载 helper，未改共享 Python/Rust 后端。
- computer-use 使用正常工作区构建副本、独立数据根及临时工作目录，本机 SFTP 夹具。实际核对属性/lstat、显式 realpath、子页面居中、关闭、复制预览、下载入队、目录自动刷新、默认收起/展开任务列表；实际下载中文.txt 的 3 字节为 abc，任务显示已完成、100% 和 SHA256 回执。首轮夹具达到 480 秒自动退出时，界面明确报 connection lost 且未伪装入队；重启夹具/独立数据后完成下载复验。未在 UI 输入终端命令、填写认证或修改安全设置，应用及本轮夹具已退出，正常关闭 stderr 无清理错误。
- 最终同一应用测试产物继续运行 remote（13 项）、terminal（27 项通过、3 个手动窗口夹具忽略）、ssh_connections（18 项）、host::tests（10 项）、registry（4 项）、browser::tests（3 项），全部通过；连同上述 8 项去重后共 78 项不同 Rust 回归，另有 11 项 Linux 解压测试。终端/目录代际、共享连接、导航和 Arc 输入默认行为没有回归。
- 日志位于 `.tmp/gpui-files-r048/`：`tests-final-current.log`、`build-final.log`、`clippy-final.log`，以及各项 `*-final.log`；原生运行日志在 native/。格式检查无输出且退出码为 0。这些为本地验收产物，不提交。

保留项：真实外部 SSH 的 SCP/rsync、真实桌面编辑器及远端 Python 环境、长时断网/跨进程恢复、DPI/IME 与帧率专项尚未验收；未运行根 workspace 和旧 Tauri/Vite 全量构建，本轮未修改它们的业务实现或契约。P5 的本地目录终端与实时 Shell cwd、P7 多终端/转发、高级终端能力、P8 文件预览及辅助面板继续单独迁移；桌宠仍暂缓，不能把第六步视为整个旧工作台全部完成。

## R049（2026-11-30）：P7.1 多终端工作区与端口转发

入口：更多 → 远程连接 → 连接 → 终端。第七步按功能分批交付，本批不表示 P7 全部完成。对照与实现见 [gpui-terminal-workspace.md](gpui-terminal-workspace.md)，旧 React/Tauri 和生产入口保留。

- 新增终端标签、上下左右分栏、标签拖放/排序、关闭确认与空栏合并、结束后重开、锁定/解锁和显式接管入口。每标签保留同一个 LiveTerminal/原 Shell，复用原 SshTerminalSessionBackend、SQLite 租约与输入/查询响应路径；标签移动和分隔条拖动不重建会话。
- Arc Resizable 唯一持有横/纵分隔条状态与动效；模型只保存布局树与比例。沿旧版最多 24 标签、8 分栏、64KiB，校验节点/深度/身份/活动标签/路径和比例。布局保存复用 DocumentStore 的 native_ui_preferences_v1，500ms 合并、串行写入、CAS 拒绝旧窗口覆盖；读取/写入失败明确反馈并可重新读取。
- 恢复已保存布局必须普通 Arc Dialog 确认，先检查所有连接的活动 transport，失败保留当前 Shell，确认通过后创建新会话；锁定时禁止恢复，不静默认证或恢复旧进程。关闭/恢复弹窗相对终端子页面居中、轻遮罩、无阴影，保留进退场并恢复到存活终端焦点。隐藏标签继续消费输出但不绘制。
- 文件目录“在此打开终端”按旧版改为新增标签并保留原 Shell，删除原单终端替换确认和重复工具栏逻辑。独立终端与工作区菜单共用同一锁定/接管方法；工作台只组合文件/终端，不再持有第二套终端布局。
- 左侧栏接真实协商信息与 local/remote/dynamic 转发，完整监听/目标/非回环表单、实际分配端口、任务状态/通道/累计字节、事件展开和停止。调用原 SshService，不新增 registry；修改监听地址清除非回环勾选，服务端继续校验代际与开放范围。普通提示使用 Notification，没有 Alert 或新增蓝圈。
- 转发每 5 秒串行读取，启动/停止后立即刷新，revision/mutation/ticket 隔离迟到结果与重复定时循环；按钮或拖动收起侧栏、隐藏页面、连接更换均停止旧观察，不因收起而取消用户的转发任务；断开清理由原 transport 负责。

实际验证：

- 当前正常工作区 all-targets Clippy（`-D warnings`）、`cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` 与 scoped diff 检查通过；最终默认配置 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 通过，正常 target 的默认可执行文件已更新。测试/Clippy 仅通过命令环境将本应用 opt-level 设为 0 并开启测试 incremental；最终 build 移除 dev 覆盖，未改 Cargo profiles/依赖。保留既有 LNK4098 链接提示。
- 最终 `cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 native_forwarding -- --nocapture --test-threads=1`：3 项通过，真实 SSH direct-tcpip、forwarded-tcpip 和 SOCKS5 验证数据双向往返、正常 EOF 后字节结算、停止、代际拒绝与断开；控件测试覆盖启动/停止、事件、修改监听清除勾选与隐藏停止轮询。夹具只绑定回环随机端口，不连接请求中的外部主机。
- 同一最终应用测试产物运行 remote（20 项）、terminal（34 项通过、4 个手动窗口夹具忽略）、native_file_ops（8 项）、ssh_connections（18 项）、host::tests（10 项）、registry（4 项）、browser::tests（3 项），全部通过；去重共 **89 项不同 Rust 回归**。新增测试覆盖真实 Arc 菜单/分隔条/标签拖放、会话身份保留、键盘输入与仿真器查询隔离、关闭取消/确认后焦点、结束后重开、确认恢复新身份、恢复失败保留原 Shell、保存冲突与明确重新读取；P4/P5/P6 共享链路一并回归。
- computer-use 在正常工作区默认构建副本、独立数据根与临时 cwd 上，核对新增标签、横/纵分栏实际拖动、跨栏标签移动、关闭确认的居中/取消/确认、保存布局恢复入口/普通弹窗/取消、侧栏收纳，以及真实转发启动后分配端口、事件展开和停止状态。保存布局只作为隔离夹具偏好播种，确认后重建会话由上述控件/协议测试覆盖；未宣称本次原生窗口完成成功恢复的全流程。夹具两次达到预设 480 秒自动退出时，页面明确显示连接失效，没有伪装运行；第一次退出后使用新隔离数据库复验转发。UI 未输入终端命令、填写认证或修改安全设置，应用及夹具均已退出，正常关闭 stderr 无清理错误。
- 首轮转发测试发现夹具 echo 没有发送写侧 EOF，立即 stop 会按原服务取消规则结算为 0；补齐夹具 shutdown 并等待真实结算。另将输入状态订阅的异步断言改为等待实际 Change，不修改产品事件/动画时间迁就测试。复核后补齐跨栏插入顺序、关闭后有效焦点、过期弹窗退场隔离与转发 mutation 后迟到读取拒绝，最终整组回归通过。
- 日志位于 `.tmp/gpui-terminals-r049/`：`clippy-current.log`、`forwarding-current.log`、各筛选 `*-current.log`、`fmt-current.log`、`build-current.log`；原生/夹具日志在 native/。本地验收产物不提交。没有修改共享后端或 TypeScript/Tauri 契约，未运行根 workspace、旧 Tauri/Vite 全量构建。

保留项：P7 的搜索、快捷命令、历史、高亮、广播、全部终端批量锁定、录制/回放、ZMODEM、Shell metadata/终端偏好仍未迁移；P5 的本地目录终端、实时跟随 Shell cwd 和 P8 文件预览/辅助面板继续独立实施。当前 Arc 拖动使用 96px 最小尺寸，保存时比例校验收敛到旧版 15%～85%。真实外部 SSH/TUI、长时多终端大输出、跨进程异常退出恢复、DPI/IME 与定量帧率仍未专项验收，桌宠暂缓。

## R050（2026-11-30）：文件右键菜单与可关闭终端标签

- 两侧文件栏的复制名称、复制路径、属性、解压、外部编辑从底栏移到已发布 Arc ContextMenu；底栏只保留选中/总数。菜单随鼠标右键定位文件/文件夹，左键选择和双击进入目录保留。右键未选中行会选中该行，右键已选中项保留多选；单项操作遵守原接口限制，本地未接入的属性/解压/外部编辑继续禁用，目录/链接不开放解压或外部编辑。
- 菜单复用原 FilePanel::copy 与 Requested → FileWorkspace::request → 原操作 Dialog/后端链，没有复制执行器。Arc 原组件默认支持左键打开，本地仅在文件行阻断该左键触发，保留 SDK 的菜单呈现/进退场和悬停动效。面板只记录当前菜单目标，不持有第二套菜单动画；切换行/面板仅显示一个菜单，左键选择、筛选/排序、重新加载会撤销旧目标，revision 防止旧目录回调误操作新列表。菜单代码独立在 files/context_menu.rs，原底栏五个按钮已删除。
- 终端标签改为类似可删除 Tag 的紧凑圆角矩形，新增独立 Arc × 按钮，保留拖放/排序和活动态。× 复用原关闭确认与会话关闭/租约释放，后台标签关闭不先激活它，取消不关 Shell，其他标签和回滚保持原实体。不是自由文本 TagInput，键入内容仍送原终端，不把退格解释为删会话。
- 最后一个标签也可关闭，保留空态和 + 新建入口，不自动新开 Shell。布局模型仅允许单个空根节点表示无标签，保存/校验/恢复沿同一 DocumentStore 文档；空态新建仍走工作台当前连接及原 generation 校验。旧非空布局继续读取，未新增服务、依赖、协议或持久化集合。

实际验证：

- 最终正常工作区 all-targets Clippy（`-D warnings`）、`cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check` 和 scoped diff 检查通过。默认 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2` 最初已链接但无法覆盖被 PID 2600 占用的 exe；用户确认退出后重试通过，默认 exe 已更新。没有结束用户进程或强制关闭正式 SSH，会话验证使用隔离夹具。保留原 LNK4098 链接提示。
- 最终测试产物运行 remote 22 项、terminal 36 项（另有 4 个手动窗口夹具按设计忽略）、native_file_ops 8 项、ssh_connections 18 项、host::tests 10 项、registry 4 项、browser::tests 3 项，全部通过，去重共 **92 项 Rust 回归**。覆盖两侧文件/目录真实右键、左键不弹菜单、菜单复制/SSH 属性链、禁用项不执行、跨行/跨栏单菜单、点击列表关闭、刷新废弃菜单、虚拟列表，以及后台标签 × 取消/确认、最后标签关闭/保存空布局/重新新建、原拖放与会话隔离。
- 首轮菜单测试使用了普通按钮的 disabled 元数据，核对 Arc SDK 后改为真实点击验证禁用项不执行；点击禁用项后的 Escape 焦点场景未作为本轮通过项，关闭由点击列表验证。旧终端拖放测试原来从标签中心起拖，新增 × 后中心命中了按钮，调整为标签文字区。未修改产品延时或 SDK 动画以迁就测试。
- computer-use 使用本次默认构建副本、独立数据根/临时 cwd 和有界 loopback SSH/SFTP 夹具，实际核对标签 × → 子页面居中确认 → 关闭最后标签 → 空态 + 新建；两侧底栏操作移除、左侧文件/右侧目录及文件右键菜单、跨栏/跨行菜单替换、目录禁用项与点击复制后收起。真实 SSH 属性及文件操作接口由上述控件/协议测试覆盖；夹具按预设 480 秒退出时侧栏明确显示连接失效。未在 UI 输入终端命令、填写认证或修改安全设置；本轮应用/夹具均已退出，应用 stderr 无清理错误。
- 日志在 `.tmp/gpui-context-r050/`：`context-final.log`、各筛选 `*-verified.log`、`clippy-verified.log`、`fmt-verified.log`、`build-retry.log`；原生运行日志在 native/。本次测试/Clippy 使用命令级应用 opt-level=0/test incremental，默认构建未使用覆盖；未改 Cargo profiles。未修改共享 Rust 后端或旧 TypeScript/Tauri 契约，未重复根 workspace、旧 Tauri/Vite 全量构建。

保留项：P7/P8 和本地文件操作的原有缺口不变；本轮仅调整右键菜单与终端标签。原 Tauri/React 入口保留，生产入口未切换，桌宠继续暂缓。

## LSP 四语言资源接入（2026-12-02）

- 原“按需下载资源”页增加语言服务分组，显示 rust-analyzer、TypeScript/JavaScript、Pyright、JDT LS；JDK25 在运行环境分组。继续使用共享 RuntimeService 的目录、校验下载、进度、取消、安装账本和卸载，不新增原生服务或持久化。
- 同步独立 Cargo.lock，使原生宿主包含共享后端已经采用的 async-lsp / diffy / rmcp 依赖。正常工作区 `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 1` 和本工作区格式检查通过；保留原 LNK4098 提示，没有改 profile 或复用其他 checkout 的 target。
- computer-use 在新构建、独立 data root / cwd 上实测四语言分组、中文搜索、已安装筛选和手动刷新。临时 Rust 二进制移开后刷新为 0 项，恢复后刷新为 1 项；窗口正常退出，stderr 无错误。未在 UI 点击下载、安装或卸载，实际四服务器发行包的安装、校验、账本及查询由共享后端真实集成测试覆盖。临时数据目录的清理被自动审批拒绝（blocked by policy），保留在 `target/lsp-gpui-acceptance/data`；测试进程已退出。
- 自动检测只在 LSP 工具实际调用时进行，未加入每轮准备、页面 render 或常驻预热。当前每次查询仍拥有并回收服务器，不复用跨调用索引；Java 临时工作区随进程结束清理。权限、可信配置和完整测试边界见 [工具升级记录](../plans/2026-12-02-tool-runtime-upgrade.md#第三批四语言资源管理与大型索引)。正式入口保持原状，本项不代表 GPUI 整体切换。

## LSP 官方标识（2026-12-02）

- 四种语言服务按资源 ID 显示本地官方素材：rust-analyzer 扩展图标、TypeScript 官方品牌包的原始 SVG、Pyright 扩展图标及 Eclipse 官方产品图标（用于标识 JDT LS，不宣称其独立商标）。来源记入原 `apps/desktop/src/runtime-logos/README.md`；Tauri 与 GPUI 共用同份文件，原生 AssetSource 编译内嵌，无运行期联网。
- `cargo build --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 1`、修改文件 rustfmt、资源页既有回归 4/4、可用 Node 直接执行的 `tsc --noEmit` / Vite 生产构建通过。保留已有 LNK4098 与 Vite 外部依赖/chunk 提示，未运行完整 pnpm 测试流水线。
- computer-use 用本次新构建和独立 `target/lsp-logo-acceptance` 数据/cwd，实际核对四个 PNG/SVG 图标在语言服务行正确显示；测试窗口正常关闭，stderr 无错误。首个隐藏启动的自有测试进程未暴露可见窗口，已核对路径后终止，再以可见窗口验收；没有操作生产配置、下载资源或改变沙箱后端，正式入口不变。
