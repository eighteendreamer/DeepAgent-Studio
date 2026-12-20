# GPUI 渐进迁移执行方案

创建：2026-11-27。当前执行状态见 [迁移台账](gpui-migration-progress.md)，复杂显示区域选型见 [Rust 库调研](gpui-terminal-canvas-research.md)。

## 1. 目标和不可突破的边界

- 在尽量保留现有布局、主题、信息密度、快捷键和操作反馈的前提下迁移。
- 一个页面、一个功能、一个按钮地验收；不设以日期强制切换全部页面的期限。
- 保留 `apps/desktop/src`、`apps/desktop/src-tauri` 和现有构建、启动方式。
- 新原生入口放在 `apps/desktop-gpui`；第一阶段是独立预览，不替换原应用启动入口。
- 每个页面一个插件目录；一个代码文件不能包含多个页面的业务实现。宿主只负责窗口、导航、插件插槽和公共能力。
- 每项设置各自一个 `src/plugins/settings/<category>/` 目录，经 `src/plugins/registry.rs` 总路由切换；分类元数据和挂载入口由该目录提供，侧栏从同一注册表派生。公共设置外壳只保留布局，未迁移分类共用的空状态不承载业务。
- 基础 UI 控件使用 [GPUI Kit Component](https://gpui-kit.com/zh-CN/component/)。布局容器使用 GPUI；终端和画布的专用显示内核允许采用经验证的 Rust 库。
- 后续用户指定的分栏改用 [Arc-rs Resizable panels](https://github.com/eighteendreamer/Arc-rs)：侧栏和底部终端共用固定提交的组件适配，复用原弹簧与动效参数；上游只有横向，纵向和外部状态扩展单独记录验证。终端面板采用该组件不代表终端显示内核已迁移。
- 提示信息禁止使用 `Alert`、`AlertDialog` 和浏览器 `alert()`。普通反馈统一经 `feedback` 使用 Notification；字段错误留在表单，确认操作采用 Dialog，审批仍走现有审批中心。
- 不新增第二套 RunStore、run_events、审批、取消、权限模型、工具注册表、MCP registry 或工作流执行引擎。

当前用户明确指定 GPUI Kit，因此旧项目规则中 shadcn 优先的要求继续适用于保留的 React 页面；GPUI 页面按本次用户指定的组件来源开发。

## 2. 已核实的现状

| 区域 | 当前拥有者 / 入口 | 迁移边界 |
| --- | --- | --- |
| 主工作台 | `apps/desktop/src/App.tsx` | 原生 Host 只组合页面，不迁移成另一个巨型 App 文件 |
| 设置 | `components/SettingsView.tsx`、`components/settings/settingsCategories.ts` | 每个设置分类都是独立页面插件 |
| 关于 | `components/settings/AboutSettings.tsx`、`src/locales/zh.json` | 项目信息、开发者、联系、支持分别记录进度 |
| 主题 | `src/theme/themePresets.ts`、`themeTokens.ts` | 先对照默认主题，再逐项适配用户主题、字体、透明度和动效 |
| 终端显示 | `components/plugins/TerminalPlugin.tsx`、`components/terminal/` | xterm 替换涉及仿真、绘制、输入、回放和协议，不是换一个文本控件 |
| 终端后端 | `crates/deepagent-terminal`、AppCore 和 SSH 实现 | 继续复用会话协议、输入租约、锁定和 backend；不新增 PTY 所有者 |
| 无限画布 | `src/canvas/CanvasApp.tsx`、`src/canvas/workflow/` | React Flow 视口/节点交互、编辑器、媒体预览、持久化和工作流分别验收 |
| 运行内核 | `crates/deepagent-app-core`、runtime、persistence、harness | 所有桌面宿主最终共用这些边界 |

源码事实优先于历史文档。例如旧“无限画布 UI 升级方案”曾描述前端模拟执行，当前 `workflowExecutor.ts` 已调用 `start_workflow`，不可据旧方案再建前端执行引擎。

## 3. 技术路线与版本

本轮通过 `cargo search`、`cargo info` 和下载到 Cargo cache 的源码核实，`gpui-kit`、`gpui-component`、`gpui-shell` 均已发布 0.11.0。新入口固定 `gpui-kit = "=0.11.0"`，使用其 umbrella API，不分别拼装不同版本的 GPUI 类型。

文档页面存在旧版本缓存；API 签名以安装的 0.11.0 源码和实际编译结果为准。依赖锁定和许可证审查属于每次升级验收的一部分。

第一阶段采用 **Rust 原生 Host + 编译期页面插件**。这是本地设计：项目已有 Rust 内核，终端和画布还需要原生扩展，因此先用独立模块和 typed Host action 建立页面边界。没有动态库 ABI、插件市场、任意脚本执行或热卸载承诺。

GPUI Shell 是后续可选扩展路线，不是“插件化”的前置条件。其官方 README 仍标记部分贡献注册、keymap、PluginManager CLI 未闭环。尚未验证的脚本接口不能成为首批页面的依赖。

```text
GPUI 原生 Host
  ├─ 页面注册信息（ID、标题、创建函数）
  ├─ 统一主题 / 反馈 / typed Host action
  └─ plugins/<page>/
       ├─ mod.rs     页面注册，不含其他页面业务
       ├─ view.rs    当前页面视图
       └─ 后续按实际复杂度拆 state / 对话框 / 子组件

接入业务时：页面 → 最小 typed adapter → 现有 AppCore/Runtime/Store
保留入口：React → Tauri adapter → 同一 AppCore/Runtime/Store
```

页面注册只管理 UI 挂载，不承担工具发现、权限批准或业务数据存储。第三方插件权限及隔离尚未实现，不将当前编译期模块称为安全沙箱。

## 4. 共存和回退

1. 第一阶段新旧应用分别启动；GPUI 预览不启动模型运行时，也不写生产数据库或用户配置。
2. 后续引入真实数据前，确认进程所有权、host lock、配置目录、数据库写入者和事件订阅生命周期。不能让两个宿主未经协调同时拥有同一运行时或 PTY。
3. 页内逐按钮迁移指 GPUI 页面内部逐项完成，不假设能将一个原生按钮直接嵌进 React DOM。
4. 页面默认入口切换必须有已验证的启动/导航机制。当前不存在的 `legacy | gpui` 路由开关只属于后续设计，不能在台账中写成已实现。
5. 原生嵌入 WebView 的能力、平台覆盖和输入层级需单独验证；当前没有采用 WebView 作为迁移捷径。
6. 每一批次单独提交；回退优先恢复旧入口或撤销该批次提交，禁止通过删除用户数据回退。

## 5. 视觉和交互基线

每页迁移前保存截图和操作清单，基线包括：浅/深色、窗口宽度、125%/150% DPI、中文字体与输入法、hover/pressed/disabled/loading、滚动位置、焦点恢复、Tab、Esc、Enter、快捷键、错误及空状态。以完整复现为目标：即使 Kit 存在对应组件，也要逐项对比图标、资源、对齐、留白、文本选择、tooltip、复制状态及重复操作；缺项明确登记，不用“组件已替换”代替交互验收。

主题数据以现有 `themePresets.ts` 和 `themeTokens.ts` 为准；本轮先做默认浅色的基础 token 映射。未实现的自定义主题、透明度、字体和动画必须在台账标未完成。不能将“用了 GPUI Kit”视为“保留了现有设计”。

关于页的产品版本和全部现有 locale 的 about 文案由构建脚本读取原有元数据，头像和二维码直接嵌入原有资源，避免第二套手工维护的产品事实。当前原 locale 仅中英文具备完整 about 段，其他语言保持旧版逐字段中文回退；不能声称已翻译 13 种语言。GPUI 预览技术栈与产品已经接入的能力分别标注。

Kit 0.11.0 Dialog 的公开 entrance 选项不包含触发按钮中心缩放。当前使用 FadeSlide；旧 GlobalModal 从按钮中心 scale 0.96 → 1、0.32 秒展开和 0.22 秒遮罩的效果尚未等价复现。后续先评估上游扩展点；不复制第二套模态框与焦点管理来掩盖缺项。

## 6. 分期实施与退出条件

2026-11-27 用户调整本轮顺序：先按提供的两张参考图搭对话页框架，使用 Kit Resizable 处理左、右、底部工作区，常驻最左导航；全部收起时仅保留导航与对话区。关于页未完成项继续登记，当前先不扩展该页或启动终端/画布业务迁移。

布局树是本地组合设计，底层尺寸约束、拖动和显隐状态使用 [Kit Resizable](https://gpui-kit.com/component/resizable/)。每组单独持有 `ResizableState`，保留隐藏 slot 和页面实体，不另写 resize 引擎。结构：常驻导航 → 左区 /（上部对话＋右区 / 下部区域）；底部不能覆盖到左区。验证以八种显隐组合、实际控件拖动、收起/展开尺寸恢复和原生窗口为准。

| 阶段 | 本阶段交付 | 进入下一阶段前必须满足 |
| --- | --- | --- |
| P0 现状和记录 | 本方案、全量页面目录、功能台账、终端/画布候选库 | 记录区分计划、代码落地、验证和入口切换 |
| P1 原生骨架和关于页首片 | 独立应用、页面插件插槽、主题基础、Notification、项目信息与项目地址按钮 | 编译、相关检查、真实窗口显示与按钮验证；未完成项明确 |
| P2 关于页补齐 | 开发者资料、头像、联系复制、支持对话框、国际化 | 每项交互和资源路径验收；关于页整体完成后再切入口 |
| P3 简单设置 | 外观、快捷键，再按实际依赖处理其他设置分类 | 每分类独立插件，保存/失败/重启恢复一致 |
| P4 普通业务页 | 插件、技能、开始、自动化、知识库、导航等逐页推进 | 真实数据与既有服务接通，权限和事件生命周期保持 |
| P5 聊天 | 输入器、附件、消息、流式、工具、审批、取消和 replay 分片 | 不改变 sequence、终态及恢复语义；高负载和中断回归 |
| 专项 T 终端 | 仿真库探针 → 原生显示 → 输入 → 工作台功能 | 见终端专项准入；未通过前继续使用 xterm |
| 专项 C 画布 | 视口/命中探针 → 节点/边 → 编辑/媒体 → 执行/恢复 | 见画布专项准入；未通过前继续使用 React Flow |
| P6 发行 | 文件关联、托盘、多窗口、更新器、安装和回退 | Windows 原生完整验收，其他平台按实际覆盖记录 |
| P7 清理 | 只清理已完成稳定期、无调用者的旧实现 | 无未迁移功能、回退和发行验证完成；单独提出具体删除清单 |

T/C 专项调研与探针可以提前开始，但不能因为基础页面进度而强制切换复杂区域。

## 7. 每个功能的交付规范

1. 读取旧实现、调用方、事件、存储和测试。
2. 将页面拆为独立可验收条目，先记录旧行为和失败条件。
3. 从 GPUI Kit 复用控件；只有专用显示能力另设 renderer seam。
4. 小步实现并更新台账：旧入口、新入口、已迁移功能、未迁移功能、验证证据、切换状态、回退方法。
5. 执行格式、相关编译/测试/lint。只有改到 React/Tauri 契约才要求对应 `pnpm build`；旧入口仍保持可启动。
6. 手动运行原生窗口。headless 测试不能替代字体、DPI、IME、布局和 GPU 显示验收。
7. 状态达到“已验证”后才能考虑默认切换；只有所有功能均切换并通过稳定期才能标整页完成。

初始命令（以本目录实际 Cargo 配置为准）：

```powershell
cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml -p deepagent-desktop-gpui -p arc-resizable -- --check
cargo check --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo test --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets -j 2 -- -D warnings
cargo run --manifest-path apps/desktop-gpui/Cargo.toml -j 2
```

新入口使用独立 workspace，避免 GPUI 依赖进入 CLI/运行时现有 workspace 的默认编译链。

应用的 `Cargo.lock` 跟踪入库。首次依赖求解基于 GPUI Kit 0.11.0 发布包自带锁文件，再由 Cargo 针对本应用和 test-support 重算；上游发布源码对应 commit `e97fe438129c5e4ccab504f2e6fafd9a4e396bba`。不修改 Cargo 全局配置，不用升级所有依赖来绕过构建问题。

## 8. 官方依据

- [GPUI Kit 组件](https://gpui-kit.com/zh-CN/component/)
- [gpui-kit 0.11.0 API](https://docs.rs/gpui-kit/0.11.0/gpui_kit/)
- [gpui-component 0.11.0 API](https://docs.rs/gpui-component/0.11.0/gpui_component/)
- [上游项目和 umbrella crate 分层](https://github.com/longbridge/gpui-kit)
- [GPUI Shell 已有能力与限制](https://github.com/longbridge/gpui-kit/blob/main/crates/shell/README.md)

本文件是项目本地实施方案，不复制上游文档正文。新增自有源码采用[项目许可证](../../LICENSE)。

## 9. 2026-11-28 执行范围调整

用户已授权继续迁移所有设置内容与已有后端接口，桌宠明确暂缓。先按原版 20 类建立逐项核对表，各分类独立目录，总路由切换；旧前端继续保留。优先以原 AppCore 接通常规、配置、模型、个性化、统计、归档和浏览器等分类，逐项记录验证，不以完成目录或按钮为整页完成。所有恢复舌片移除，默认收起及按钮恢复动效保留。

独立 GPUI workspace 现依赖共享 path crate，格式检查应显式指定包，避免 `cargo fmt --all` 连带修改原运行时源码。
