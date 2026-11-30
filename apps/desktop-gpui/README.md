# DeepAgent Studio GPUI 原生迁移预览

**迁移已暂停（2026-11-30）**：按用户要求暂停于 **远程连接界面**，最后检查点为 R050（文件右键菜单与可关闭终端标签，代码提交 `752d497c`）。恢复时从远程界面剩余的 P7/P8 及 P5 保留项续接；详见[迁移台账当前状态](../../docs/ui/gpui-migration-progress.md)。原 Tauri/React 前端与生产入口保留，等待用户恢复指令。

独立 Rust workspace，固定 GPUI Kit 0.11.0。保留 `../desktop` 原 Tauri/React 入口；默认展示对话页框架，左下角齿轮弹出菜单，选择“设置”进入分类导航与内容框架，不是完整替代桌面端。

远程连接 → 文件工作台的 P6 文件操作与传输已接入原持久队列，覆盖双向复制、上传下载、冲突确认、属性/权限、解压及外部编辑回传；具体能力、验证和外部验收边界见 [文件操作说明](../../docs/ui/gpui-file-operations.md)。传输任务默认收起，离开文件页不取消任务。

Arc 组件现使用 [crates.io 的 arc-gpui 0.1.0](https://crates.io/crates/arc-gpui/0.1.0)：应用与 `vendor/arc-controls` 依赖主入口（关闭默认 `flow`），通过 `arc_gpui::ui`、`motion`、`tokens` 调用组件。双轴分栏适配仅依赖同版本的 `arc-motion` / `arc-tokens`。Cargo.lock 锁定 registry 来源和校验和，不再依赖 Arc Git checkout。以原 Tauri 交互为准，保留紧凑圆角矩形按钮、普通 Select、分段、浮层 ColorPicker 和无遮罩抽屉的局部适配；Slider / Switch 直接来自 SDK。组件映射、许可和边界见 [Arc 控件接入](../../docs/ui/gpui-arc-controls.md)。

## 运行与检查

在仓库根目录运行：

```powershell
cargo run --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo run --manifest-path apps/desktop-gpui/Cargo.toml -j 2 -- --terminal-probe
cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml -p deepagent-desktop-gpui -p arc-resizable -- --check
cargo check --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo test --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets -j 2 -- -D warnings
```

当前构建会读取 `../desktop/package.json`、原有 locales 文案、原有头像/二维码、主题方案与内置字体资源，必须在完整源码树中构建。资源编入原生程序，运行不依赖当前工作目录或联网下载。没有要求安装 gpui-shell、Node 或 pnpm 来运行原生预览。

`--terminal-probe` 打开 Alacritty 原生终端离线探针，使用固定字节验证绘制/回滚/选区/输入编码，不初始化业务服务、数据库或 SSH，不执行 Shell。该入口不表示真实远程终端已接入；范围、验证和保留项见 [P3 探针说明](../../docs/ui/gpui-terminal-probe.md)。

源码快照和隔离验收 checkout 必须使用各自的构建目录。例如验证 `.tmp/native-snapshot/apps/desktop-gpui` 时，显式传入 `--target-dir <该快照绝对路径>/target`；不要将其 `CARGO_TARGET_DIR` 指向正常开发的 `apps/desktop-gpui/target`。项目数据隔离与构建产物隔离需要同时进行。

若遇到 `cannot find ShortcutRecorder in arc_controls`，先确认 `vendor/arc-controls/src/lib.rs` 已导出该组件。2026-11-29 曾发生源码快照共享构建目录、实际构建误用不含该组件的旧产物：此时 `cargo check` 可能通过，但 `cargo build` / `cargo run` 失败。已确认属于这类缓存问题时，在本目录运行 `cargo clean -p arc-controls`，再运行 `cargo run`，只重建该本地控件库及其消费方，无需清空全部依赖或修改源码时间戳。

## 目录与约束

- `src/main.rs`：应用和窗口入口。
- `src/host.rs`：Kit TitleBar、64px 常驻导航和保留页面实体的插件插槽，不含页面业务。
- `src/host/settings_menu.rs`：Kit DropdownMenu / PopupMenu；点击齿轮仅弹出菜单，“设置”进入默认的使用统计分类，Escape 或点击外部关闭。
- `src/host/more_menu.rs`：更多菜单含插件、自动化、无限画布、远程连接；插件、自动化、远程连接走总路由，画布复用独立窗口。
- `src/host/workspace_frame.rs`、`src/ui/workspace_directory.rs`：对话、技能、知识库、插件、自动化共用项目侧栏及唯一 Arc 尺寸/显隐状态；设置和远程保留各自分类/连接侧栏。
- `src/ui/sidebar_layout.rs`：项目目录、设置、远程共用的 Arc-rs Resizable panels 两栏布局；各调用方保留自己的组件状态，收起回收空间、展开恢复栏宽。
- `src/features/search/`：Kit Dialog 搜索弹窗，自动聚焦、Esc/外部/关闭按钮关闭、焦点恢复和每次打开清空查询；会话搜索数据未接入。
- `src/host/settings_frame.rs`：设置公共外壳，只组合分类导航、收纳、Resizable 和路由挂载的内容。
- `src/host/actions.rs`：typed HostAction；复制页面文本和打开三个固定公开仓库地址，复制后读回验证。
- `src/plugins/mod.rs`：编译期页面插件契约，不是工具注册表或第三方插件 ABI。
- `src/plugins/registry.rs`：唯一总路由表，统一查找、挂载页面；设置导航由同表派生，保留旧版 20 个分类 ID/顺序。Host 首次访问才挂载，切换后保留页面实体。
- `src/plugins/settings/<category>/mod.rs`：每项设置各自一个目录，拥有自己的 ID、标题、图标和挂载入口；后续视图、状态和测试放入对应目录。已接入的内容与缺项逐项见迁移台账；尚未实现的分类保留独立入口与明确空状态。桌宠按用户要求暂缓迁移。
- `src/plugins/chat/view.rs`：对话右侧和底部终端均用 Arc-rs Resizable panels，底部使用同组件的纵向适配；公共左侧全高，上部对话/右区、下部跨两区。按钮、拖动和键盘共用组件状态；全部恢复舌片已移除。
- `vendor/arc-resizable/`：从 Arc-rs `ef516f09` 提取的 MIT 组件，复用原 arc-motion 弹簧与 arc-tokens；分离 geometry、panel、state、view，补齐纵向、填满容器、外部保留状态、按钮收纳和像素尺寸。来源/适配范围与 LICENSE 随源码保留。
- `src/plugins/chat/workspaces.rs`：右/底部框架子区域；未接入的业务入口禁用，不假装已启动终端或打开真实工具。
- `src/plugins/skills/`、`knowledge/`、`extensions/`、`automation/`、`canvas/`、`remote/`：六个页面各自目录，经唯一总路由挂载。技能、插件管理与自动化管理的接入分别见 R027/R029/R030；知识库、画布及远程工作台仍有待迁移业务。
- `src/plugins/chat/composer.rs`：可编辑多行草稿和输入区布局；不发送请求、不授权权限、不读取供应商配置。
- `src/plugins/chat/tests.rs`：8 种显隐组合、三个分隔条真实控件拖动、尺寸恢复、页面保留和草稿保留测试。
- `src/plugins/settings/about/`：关于设置的独立目录，保留原有组件、数据和交互实现。
- `src/plugins/settings/about/model.rs`：从旧 locale 构建的只读目录；保持逐字段中文回退，不另存开发者资料。
- `src/plugins/settings/about/contact_field.rs`：逐字段复制、提示和 1.2 秒状态；弹窗和开发者卡片分别在本目录独立文件。
- `src/assets.rs`：原有产品图片及页面所需 Kit 图标的嵌入边界。
- `src/theme.rs`、`src/theme/`：唯一原生主题状态、方案/分享格式、字体注册、窗口材质与壁纸缓存；UI 偏好复用既有 DocumentStore。
- `src/plugins/settings/appearance/`：外观页独立目录，拆分主题、方案、预览、背景、普通 Dialog、其他选项与回归测试。
- `src/feedback.rs`：统一 Notification 入口。禁止 Alert/AlertDialog。
- `build.rs`：读取原产品元数据，失败明确中止，不静默使用伪版本。
- `src/tests.rs`：真实 GPUI 控件事件覆盖联系复制/重试计时、弹窗/焦点、窄窗、语言、主题、固定链接和嵌入资源（测试平台，无真实外部操作）。

设置页已通过 `src/backend.rs` 直接复用原 AppCore 服务。普通启动会解析原应用的数据根和数据库，保存设置会写入同一存储，密钥仍由原 SqliteSecretStore / KeychainStore 管理；测试不会回读已有密钥到输入框。原生验收请使用下方隔离路径。模型拉取与搜索测试只由用户主动触发，搜索测试经过原 ChatService / Kernel / 审批与取消链。聊天发送、本地PTY和工作流执行仍未迁移；远程单SSH终端的R046范围见下方。外观主题/字体/壁纸已接入公共主题层；语言、指针/差异消费端与精确主题动效仍有缺项，底部预览工具不能代表所有设置已生效。

关于页已加入两位开发者、原始头像、联系字段、支持二维码及 Kit Dialog。原按钮中心缩放动效、主题圆形揭示、DPI/IME 和真实浏览器最终导航仍有验收缺项；完整状态以台账为准。

框架操作：启动时项目目录、右侧工作区、底部终端默认收起，导航常驻，对话区占据剩余空间。标题栏左侧图标控制左区；内容右上角两个图标分别控制右区、底区；全部边缘恢复舌片已移除，底部 X 收起底区。首次展开分别恢复 280px、360px、240px，之后保留调整值；双击分隔条回到默认收起。设置分类栏和远程连接栏仍默认展开，保持各自独立状态。当前布局/草稿仅在本次进程和页面切换间保留，不跨进程保存布局或草稿；已接入的设置独立保存。

导航“新对话”和项目侧栏“新对话”共用同一动作：返回开始界面并聚焦输入框，沿用原 StartView 的未发送草稿保留行为；不立即创建持久会话。搜索只打开弹窗，不切换页面。无限画布沿用原独立窗口入口，重复点击聚焦已有窗口；窗口内容为待迁移占位，不代表画布引擎已实现。

远程连接管理（R043）：进入未选择连接的远程页自动打开 Arc 选择弹窗；取消后不循环重开，左栏可手动打开。远程与设置“连接”共用 features/ssh_connections 的管理组件、原 SshService 和配置/凭据存储，支持真实列表、新建/编辑、OpenSSH 预览导入、主机信任和删除；远程删除沿旧版二次点击确认。编辑/导入时仅显示当前弹窗，取消或保存返回选择列表，弹窗在远程内容区居中，侧栏收纳同步调整。重新进入页面刷新配置，设置修改可在远程页读取。R044已接真实连接：选择已有连接或新建/导入保存后启动原begin_connection，主机核验的仅本次/保存、私钥口令和交互式认证沿原挑战协议继续，取消/过期/失败重试和页面离开均隔离迟到结果。只有后端确认并读取到活动transport后才显示连接成功；R044连接控制器不执行设置测试命令或创建PTY。R046接通原SshTerminalSessionBackend、输入租约、续租、锁定/解锁、显式接管、cursor/EOF和粘贴确认；R047接通双栏文件列表；R048补齐[文件操作与传输](../../docs/ui/gpui-file-operations.md)。R049继续接通[多终端与端口转发](../../docs/ui/gpui-terminal-workspace.md)：标签/四向分栏、拖放排序、关闭确认/重开、显式布局恢复，目录打开终端新增标签并保留原Shell；侧栏使用原服务启动/停止local、remote、dynamic转发。终端各自保留原会话与输入租约，Arc统一持有分隔条状态。P7其他高级终端能力、本地目录终端、实时Shell cwd和P8预览/辅助面板仍未迁移。返回页面重新验证transport，左栏返回保留原进入页面。实际验证与保留项以迁移台账为准。

设置菜单中的登录状态、桌宠与退出登录尚未接入，因此状态说明如实显示、操作禁用。设置页框架不代表 20 个分类的业务均已迁移；返回对话会保留草稿及工作区状态。

设置页也复用同一 Arc 分栏适配：标题栏左上角按钮可收起/展开分类栏，收起时内容区回收空间，最左导航常驻。初始栏宽 220px，可调范围 200～420px；当前分类与调整后的宽度在收起/恢复间保留，设置和对话分别保留各自的侧栏状态（仅本次进程）。

Arc 分栏交互：1px 分隔线、13px 拖动范围；悬停/聚焦握柄弹簧伸展，拖动 1:1 跟随，边界外 44px 渐近阻尼，松手弹回；拖到底收起，使用现有标题栏/工作区按钮恢复；双击复位，方向键以 16px/Shift 64px 调整，Enter 收起/恢复，Home/End 到边界。底部终端对应上下方向键；输入框按键不触发分栏操作，减少动画偏好会直接到目标状态。

原生窗口已验证三条分隔线拖动、终端拖动收起/按钮恢复和双击复位；此前 Kit 自动拖动未观察到变化的缺项保留为历史记录。Windows 自动化验收曾在关闭窗口后出现 AccessKit UIA 无效句柄 panic，退出稳定性、跨 DPI 和长时使用仍待验收，当前不作为稳定发行入口。

组件依据：[Arc-rs Resizable panels 源码](https://github.com/eighteendreamer/Arc-rs/blob/ef516f09ab6a0d0b60285feb7a48fbff74786e52/crates/arc-ui/src/disclosure/resizable_panels.rs)。上游只有横向演示 API，纵向终端与现有按钮控制由本地适配补齐，未宣称是上游现成能力。

## 跟踪

自动化在“更多 → 自动化”提供原版空页、三个快捷模板、模板弹窗、自定义计划、任务列表与二次点击删除；创建/读取/删除调用原 ChatService/CronService。计划仍存于**启动工作目录**的 `.deepagent/scheduled-tasks.json`，与旧 Tauri 的目录规则一致，不另建数据库或调度器。重复任务7天到期、一次性任务和文件锁均由原服务处理。启动目录不同会看到不同计划；隔离验收必须将工作目录也设为隔离目录，以免执行已有计划。

“通过聊天创建”目前由宿主切回主聊天并预填原版提示词，主聊天发送尚未迁移，本轮不自动发送；按用户“功能支持即可，晚点完善”保留此缺项。定时执行已接原有运行链，但真实模型到点执行尚未验收；实际窗口关闭仍复现既有 AccessKit 无效句柄崩溃，不能视为稳定发行入口。表单、任务按钮及插件页已关闭额外焦点光晕，不添加鼠标蓝圈或圆形加载提示。

插件管理已在“更多 → 插件”接入共享 AppCore：原版双列列表、搜索/来源分类、整页详情、启停、创建、目录/ZIP 扫描安装和个人插件卸载。安装先扫描并确认，高风险项显式确认、阻断错误禁止安装；内置/工作区/会话插件只禁用，个人插件卸载保留数据。普通居中 Dialog 和现有 Notification 承担确认/提示，未使用 Alert。公共项目侧栏沿用原宿主。

插件服务与 ChatService/McpService/SkillsService 共用实例，启动时复用已有内置资源准备流程，后台发布准备结果并更新管理页。管理开关生效不代表 Browser、PTY、Office 等原生工作台内容已经实现；真实运行时外部连接、发行包资源配置及完整生产切换仍需分别验收。验证范围见台账 R029。

- [执行方案](../../docs/ui/gpui-migration-plan.md)
- [页面和功能台账](../../docs/ui/gpui-migration-progress.md)
- [终端和画布 Rust 库选型](../../docs/ui/gpui-terminal-canvas-research.md)

“代码已写”“预览已验证”“正式切换”是不同状态。以台账的实测结果为准。

知识库当前默认显示列表：标题/正文/标签搜索、新建与编辑抽屉、详情原样正文、删除确认、草稿采纳/丢弃及自动注入/自动沉淀开关复用原 KnowledgeService，并与 ChatService 共用实例。图谱按用户决定暂缓，入口禁用，等待 Arc-rs 图谱 UI 组件发布后接入；没有引入替代示意图或新的渲染引擎。对照与边界见 [知识库迁移](../../docs/ui/gpui-knowledge-migration.md)，验证见台账 R031。

## 隔离数据运行

```powershell
$env:DEEPAGENT_DATA_ROOT='D:/code/DeepAgent-Studio/.tmp/gpui-preview/user-data'
$env:DEEPAGENT_DB_PATH='D:/code/DeepAgent-Studio/.tmp/gpui-preview/user-data/deepagent.db'
cargo run --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2
```

这些变量只用于当前启动进程，不修改系统环境。控件测试使用独立内存数据库、临时目录和 MemorySecretStore，不读取生产数据。原 WebView 的 localStorage 偏好尚未导入；原生 UI 偏好保存在同一个 DocumentStore 的 `native_ui_preferences_v1` collection，运行时设置继续由 SettingsService 维护。

设置源码盘点与逐项缺口见 [核对表](../../docs/ui/gpui-settings-migration-checklist.md)。

## 外观迁移检查点 R014

17 套原方案直接在构建期从原 `themePresets.ts` 提取。原 WOFF2 字体通过仅构建依赖 `woff2-patched 0.4.0` 转成 TTF，与原 TTF 一并按真实 family 注册；运行不安装系统字体。`ttf-parser 0.25.1` 读取 family 名称。

主题选择、颜色、字体、透明侧栏、对比度、方案保存/重命名/删除/分享导入及壁纸保存到同一 DocumentStore 的 appearance 文档。滑块实时预览、手势结束保存；写入串行合并，校验或写盘失败恢复最后保存值并显示 Notification。壁纸的亮度计算与图像解码在后台，渲染只读缓存；透明 PNG 保留 alpha，0% 恢复原主题，独立画布不绘制壁纸。

指针与差异标记保持原版的会话内选项，尚无完整原生消费端；减少动效已连接 GPUI 开关，系统值使用进入页面时的偏好。14/12 px 字号沿用原版只读展示。圆形揭示/180ms 颜色过渡、旧 localStorage 自动导入、精确多层材质及跨 DPI 验收仍未完成，不宣称外观整页已切换。详细验证和差异见台账 R014。


## 六类设置接入检查点 R015

新增独立目录中的快捷键、按需资源、MCP、钩子、连接与环境内容。底层复用原 AppCore / SSH 服务，不改变正式入口；原工作台的聊天、SSH 文件/终端、无限画布业务仍按各自台账迁移。

- 快捷键目录从旧定义构建，当前 6 项公共原生动作支持录入、冲突、清除、恢复和保存；其余命令明确显示消费端缺项。输入与弹窗不会触发宿主全局快捷键。原 WebView localStorage 绑定尚未导入。
- 资源页包含原图标、分组、筛选/搜索、安装统计、下载/进度/取消/重试、定位、卸载普通 Dialog 和旧资源迁移。安装器及实际网络动作只由明确按钮触发，验收不运行它们。
- MCP 使用原服务管理用户配置与插件只读声明。首次进入只读列表，状态探测需点击刷新；编辑保留原 DTO 的隐藏字段。
- 钩子保持原版“仅新增”草稿，按事件追加，删除只针对用户分组，测试走原生产调度。完整 stdout/stderr 与部分原展示细节仍未完成。
- 连接设置包含认证链、Agent、代理/跳板、时序/高级选项、SSH config 预览、新建/编辑/删除、原挑战确认协议和主机信任管理。SSH 保存适配器及资源复制迁移 helper 下沉到原 AppCore，由 Tauri/GPUI 共用。
- 环境页复现原演示的列表、详情和平台脚本编辑；原版没有保存/执行接口，明确禁用对应动作，不伪装成真实项目配置。

MCP/钩子管理使用原 `PluginService::configured_projection` 只读声明接口；其内部复用原加载、启用、依赖和投影规则。它不会准备 payload、启动插件/MCP、发布工具或改变原 ready generation。

SSH 表单的内容滚动与固定按钮交由 Kit Dialog 管理，避免嵌套滚动区阻断高级字段。任何测试输出都不能代表真实 SSH、Agent、X11、下载器或安装器已经通过联网验收。具体检查结果与剩余功能见迁移台账 R015。


## 设置页性能检查 R017

设置插槽使用 GPUI 的受控子树缓存，数据/筛选/主题/尺寸变化仍会失效。统计页保存按账本 revision、范围、年份和模型区分的单份显示投影；日历格使用 Kit Base Button，保留原生键盘、焦点与无障碍交互。

开发预览仅对本应用 UI、GPUI 和 Arc 包设置优化级别，后端包的开发配置不变；首次依赖重编译和后续 UI 编译会增加耗时。常用 `cargo run` 命令不变。对比数据、测试方法与限制见 [性能调查报告](../../docs/ui/gpui-settings-performance.md)。

默认不输出帧诊断。需要检查应用内容的 CPU 帧时间时，在启动该次预览前设置 `$env:DEEPAGENT_GPUI_PROFILE='1'`，stderr 输出固定页面 ID 与耗时；设为 `'0'` 可关闭。诊断不代表 GPU 帧率。使用上文独立数据根验收，不将测试账本导入生产。

```powershell
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 settings_cpu_profile -- --ignored --nocapture --test-threads=1
```
