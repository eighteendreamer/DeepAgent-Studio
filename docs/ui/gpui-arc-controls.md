# 外观页 Arc 源码组件接入

**2026-11-29 SDK 迁移**：当前依赖已改为 crates.io 发布包。应用与 `vendor/arc-controls` 使用 `arc-gpui = { version = "=0.1.0", default-features = false }`；组件入口为 `arc_gpui::ui`，动画为 `arc_gpui::motion`，主题为 `arc_gpui::tokens`。`vendor/arc-resizable` 使用同版本 `arc-motion` / `arc-tokens`，Cargo.lock 中不再有 Arc Git 源。`arc-flow` / `arc-flow-core` 尚未被页面使用，保持不启用。以下 R021/R022 内容为历史接入依据，当前来源以本段、Cargo.toml 和迁移台账为准。适配层保留原有样式和产品交互，不因 SDK 发版回退为展示页布局。

**R022 更正**：用户要求旧 Tauri 交互优先，R021 直接采用展示页尺寸/内联展开不符合复现目标。按钮、普通 Select、分段与选色器现使用 [紧凑源码适配](../../apps/desktop-gpui/vendor/arc-controls/README.md)，仍锁定下述提交和同一 Arc 动画/token 依赖。选色器保持 32px 入口，通过浮层展开，不移动设置行；主题/字体改用普通下拉入口，避免原 MorphSelect 的省略和向下裁切。下表保留 R021 接入历史，以 R022 台账和适配 README 为当前行为依据。

上游：[eighteendreamer/Arc-rs](https://github.com/eighteendreamer/Arc-rs/tree/994c81e01037181f8cf0800544b71c3219541d23)。锁定提交 `994c81e01037181f8cf0800544b71c3219541d23`，使用其 MIT 许可的 Rust crate 源码，未依赖假想的已发布 SDK。许可文本同仓库 `apps/desktop-gpui/vendor/arc-resizable/LICENSE`；后续分发须保留。

`apps/desktop-gpui/Cargo.toml` 直接以 Git/rev 接入 `arc-ui`、`arc-tokens`。已有分栏适配的 `arc-motion`/`arc-tokens` 同步锁定该提交，Cargo.lock 仅保留同一来源。基础 GPUI Kit 仍为 `=0.11.0`。升级必须显式改 rev 并重跑原生控件与分栏回归。

| 外观区域 | 上游组件 | 保留的上游交互 |
| --- | --- | --- |
| 保存为方案、导入、复制、图片操作、错误重试、普通设置弹窗按钮 | `arc_ui::Button` | 自适应按压缩放、标签宽度弹簧、文字交叉过渡、loading 及键盘/禁用语义；打开弹层的按钮使用上游 `anchors_layer` |
| 主题方案、UI/代码字体 | `MorphSelect` | 触发器向列表表面变形、悬停高亮滑动、选中标签飞入、收起与键盘选择；使用 `hide_label` 避免重复小标签 |
| 强调色、背景、前景 | `ColorPicker` | 上游圆形色块与展开选色面板、二维饱和度/亮度、色相、格式切换、色值变形；选色直接回写原主题 |
| 背景图强度、对比度 | `Slider` | 真正可拖动/聚焦的滑块、轨道点按弹簧、边界阻尼、松手落点、数值气泡/滚动数字、方向键及 Home/End |
| 主题明暗、减少动效、差异标记 | `SegmentedControl` | 共享布局滑动选中块、方向键切换 |
| 半透明侧栏、指针偏好 | `Switch` | 开关滑块弹簧、按压拉伸、轨道颜色过渡、键盘/禁用语义 |

UI/代码字号继续使用原有 Kit NumberInput；本轮没有将外观以外的页面、导航、确认协议、终端或画布换成 Arc。原生分栏仍使用已有双轴适配，不复制第二套分栏状态。

## 应用边界

- `src/theme/arc.rs` 从现有主题材料/Kit 语义色生成 ArcTheme；保留 Arc 原始尺寸、圆角、弹簧和持续时间。ArcTheme 是只读渲染投影，真实偏好仍由唯一 Theme Controller / DocumentStore 保存。
- `appearance/arc_controls.rs` 仅绑定 Arc Slider 的 change/commit 到既有 preview/commit_preview，删除旧页内 SliderState/ColorPickerState 与事件订阅，不保留第二条交互链。背景强度继续同步透明度和亮度，原图预览不随强度变淡。
- 旧主题契约保存不透明 `#RRGGBB`。**本地适配**将 Arc 返回的透明选色按当前主题背景合成为不透明 RGB，避免向旧协议写入八位颜色；不修改分享格式或全局调色板协议。相关颜色边界有回归。
- 方案色块仍展示在选择入口旁；选项列表采用上游 MorphSelect 样式。自定义方案的重命名/删除仍打开普通 Kit Dialog；提示仍走 Notification，禁止 Alert。
- Arc 原生控件沿用上游指针样式；原“使用指针光标”值仍保存，尚未变成全应用统一鼠标样式策略。差异标记消费端、全局精确主题揭示及 DPI/IME 的缺项继续见迁移核对表。
- GPUI 基础实现无法精确提供浏览器滤镜时，上游自身用 BlurFallback；本项目未将这种近似描述为逐像素一致。
- 本次原生验收观察到 MorphSelect 靠近窗口底部时向下列表会被视口裁切，需滚动页面；部分紧凑中文触发文本会省略。保留为上游布局边界，不将其描述为所有窗口位置均验收通过。

验证结果与剩余事项见 `gpui-migration-progress.md` 的 R021。旧 Tauri/React 仍保留，正式切换状态不变。
