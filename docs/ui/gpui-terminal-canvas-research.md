# 终端显示与无限画布：Rust 库选型记录

调研：2026-11-27。结论均为候选判断，尚无生产区域切换。不能仅凭某库支持“画线”或“终端”就认为可替换当前功能。

## 1. 现有职责必须保留

终端现有 `deepagent-terminal` 提供 TerminalSessionBackend、输入租约、锁、字节输出和恢复边界；AppCore/SSH 提供本地 ConPTY 和 SSH transport。React 的 xterm 负责仿真及显示，controller 负责订阅和 backpressure，其他文件负责录制/回放、ZMODEM、Shell 元数据、广播、粘贴确认和高亮。

画布当前采用 React Flow，而不是一个静态图表。创作/专业模式有节点参数、媒体、连线、选择框、撤销、导入导出、revision 持久化和原 runtime 工作流。节点业务与 renderer 解耦后，才能比较显示库。

GPUI Kit 负责按钮、表单、工具栏、面板和通知；专用区域另设原生 renderer。Dock/GridLayout/Chart 不直接等价于 VT 终端或 React Flow。

## 2. 终端候选

| 候选 | 适合承担的层 | 已核实能力 | 缺口 / 接入成本 | 初步判断 |
| --- | --- | --- | --- | --- |
| [alacritty_terminal 0.26.0](https://docs.rs/alacritty_terminal/0.26.0/alacritty_terminal/) | VT 仿真 / cell grid | Term、Grid、vte、selection、search、renderable_content、damage、resize 和终端事件 | 不自带可直接插入本应用的 GPUI View；还需文字/背景/光标绘制、IME、键鼠编码、链接和剪贴板策略 | **第一优先探针**；只使用纯仿真路径，不启用其 PTY/event loop 代替既有 backend |
| [gpui-terminal 0.1.0](https://docs.rs/crate/gpui-terminal/0.1.0) | 已有 GPUI TerminalView | 基于 alacritty 0.25.1；接受 Read/Write、支持颜色和键盘 | 依赖 gpui 0.2.2，和 Kit 的 gpui-pre 0.3.14 不是同一类型来源；上游明确没有鼠标文本选择和回滚导航，事件桥文档还忽略 PtyWrite | **现成 View 参考/适配候选**，不是可直接替换产品终端的成品 |
| [bezel-terminal 0.1.11](https://docs.rs/crate/bezel-terminal/0.1.11/source/Cargo.toml) | 仿真与 GPUI 网格 View | 包清单：alacritty_terminal 0.26、MIT | 依赖 bezel-gpui 0.3.10、bezel-theme 0.1.11，不能直接与 gpui-pre 的 Entity/Window 混用；适配成本、输入和 Windows 仍需验证 | **第二个原生 View 候选**，先检查依赖统一与功能覆盖 |
| [WezTerm term](https://github.com/wez/wezterm/tree/main/term) | 终端状态与协议 | 上游有独立 term 模块 | docs.rs 地址未成功访问，独立发布、依赖、API 和许可证边界需进一步审计；不能据仓库存在就认定适合直接依赖 | 备选，未锁版本、未接入 |
| [vt100](https://docs.rs/vt100/latest/vt100/) | 简单 ANSI 状态解析 | 作为另一条轻量仿真路线进一步评估 | 未验证当前终端全部控制序列、鼠标和现代协议兼容性 | 备选，不凭轻量直接替代成熟终端 |
| 本项目 ratatui/crossterm | CLI TUI | 当前 workspace 已用于 CLI | 主要为终端内应用布局/输入，不能因此代替桌面终端的 emulator 与 GPU renderer | 保留 CLI 职责，不作为 xterm 替代品 |

Alacritty 上游采用 Apache-2.0；正式新增依赖前还需核对锁定包元数据和其传递依赖。不要复制 Zed 整个终端模块来省事：可阅读其设计，复制实现必须先逐文件审查许可与耦合。

### 建议终端链路（本地设计，待探针验证）

```text
原 TerminalSessionBackend 的 PTY 原始字节
  → 原有协议预处理 / ZMODEM 边界
  → alacritty_terminal + vte（候选纯仿真）
  → 可见 grid / selection / damage
  → GPUI 原生 TerminalView

键盘 / IME / 粘贴 / 鼠标 / 仿真器查询响应
  → 现有输入策略与当前租约校验
  → 原 terminal session 写入
```

查询响应和广播用户输入必须区分；OSC 52、URL 和剪贴板请求不能因为 emulator 支持就默认放行。后台输出应合批、按可见行绘制，隐藏视图不能重开 Shell。

### 终端探针准入

1. 离线固定字节：SGR 颜色、中文宽字符、emoji、光标定位、清屏、交替屏、resize/reflow、回滚。
2. 仿真器查询响应返回原会话；不广播给其他标签。
3. 真实 GPUI View：等宽字体/CJK fallback、选区、光标、滚动、IME、Windows DPI。
4. 再连接既有 session，只读订阅优先；之后逐项开放输入/粘贴/resize，均经原权限和租约。
5. 工作台功能按台账 T02～T05 分开；录制回放只读，ZMODEM 保持字节位于 UTF-8/仿真之前。
6. 测量持续输出与大量回滚下的 UI 帧时间、内存、积压和取消；无数字前不宣称优于 xterm。

## 3. 无限画布候选

| 候选 | 能解决什么 | 与 GPUI 的关系 / 主要缺口 | 初步判断 |
| --- | --- | --- | --- |
| [gpui-flow](https://github.com/pacifio/gpui-flow) | 面向 GPUI 的节点编辑器；上游声明支持视口、端口连线、框选、撤销、小地图、可见性剔除和自定义节点 | [Cargo.toml](https://raw.githubusercontent.com/pacifio/gpui-flow/main/Cargo.toml) 当前依赖 Zed Git gpui，示例依赖 gpui_macos；与 Kit 的 gpui-pre 类型来源不同。Windows/Ctrl 快捷键、媒体与实际正确性尚未验证；MIT | **优先做原生兼容性审查/探针**，功能形态最接近现有 React Flow；不能照 README 宣称直接可用 |
| [FerrumFlow](https://github.com/tu6ge/ferrum-flow) | 原生节点/端口/边，插件、viewport、交互、undo/redo | 上游标记 alpha，[workspace 清单](https://raw.githubusercontent.com/tu6ge/ferrum-flow/master/Cargo.toml) 使用 gpui 0.2.2；API 稳定性、许可及 Kit 版本适配待核查 | **另一原生候选**；目前仅研究，不引入其执行器或协作存储 |
| GPUI 自定义 Element / canvas + [kurbo](https://docs.rs/kurbo/0.13.1/kurbo/) + [rstar](https://docs.rs/rstar/0.14.0/rstar/) | 原生绘制与输入；曲线/变换/几何；空间索引、可见范围查询 | 与同一 UI 树集成最直接；需要本地实现 viewport、selection、ports/edges、undo 命令和媒体节点交互，不是拿库即完整画布 | **自定义边界的备选/补充**；先审查现成原生库，避免过早自行重写编辑器 |
| [egui Scene](https://docs.rs/egui/latest/egui/containers/struct.Scene.html) + [egui-snarl 0.12.0](https://docs.rs/egui-snarl/0.12.0/egui_snarl/) | 平移/缩放和节点图编辑 | 面向 egui，不能直接放进 GPUI View；需验证纹理/输入/焦点/IME/缩放桥，另外还有主题和无障碍两套 UI 的成本 | **完整节点编辑备选**；集成探针通过才考虑，不能直接写成最终选型 |
| [egui_graphs 0.32.0](https://docs.rs/egui_graphs/0.32.0/egui_graphs/) | 交互图展示、图布局、graph view | 更适合知识图谱/项目图；不等于带类型端口、媒体编辑和工作流语义的编辑器 | 图谱候选，不直接替换无限创作画布 |
| [Vello 0.12.0](https://docs.rs/vello/0.12.0/vello/) | wgpu 2D 矢量绘制 | 不提供节点编辑器；GPU 上下文/纹理共享、剪裁和同步接入并非自动兼容；文档明确集成 renderer 非简单操作 | 只有性能/绘制能力证明需要时再引入，先不增加第二套 GPU 栈 |
| [iced Canvas](https://docs.rs/iced/0.14.0/iced/widget/canvas/struct.Canvas.html) | interactive 2D canvas | 同样依赖另一套 UI 框架，仍需自行实现节点编辑 | 参考实现，暂不作为首选 |

上表版本是调研时看到的版本，不是新增到产品的依赖承诺。初步适配性判断属于本项目推论；文档没有证明 egui 或 Vello 能无缝嵌入 GPUI。

### 画布的最小分层（本地设计）

- **Document**：沿用原节点 ID、端口、边、参数和版本；和渲染库类型解耦，转换层可往返旧格式。
- **Viewport**：world/screen 变换、光标锚定缩放、平移、可见范围；数值边界单测。
- **Interaction**：命中、选择、拖动、吸附、连线；状态机在一个地方拥有，不分散到节点业务中。
- **Renderer**：网格/边与节点表面分层绘制，空间索引剔除不可见对象；UI 表单仍来自 GPUI Kit。
- **Execution/Persistence Adapter**：只接原 runtime workflow 与 canvas store；不另建保存/审批/取消路径。

这些目录仅在具体迁移时按实际需要建立，本轮不先造一套空框架。

### 画布探针准入

1. 同一份无敏感样例验证 viewport 变换、鼠标锚定缩放、拖动、框选、连线命中和小地图。
2. 先比较 gpui-flow/FerrumFlow 的 Kit 类型统一成本和实际功能；再对比自定义 GPUI renderer 与 egui-snarl 集成。评估中文输入、焦点、滚轮、缩放/DPI、主题及弹出控件。不能只改依赖名就认为两种 GPUI ABI/API 兼容。
3. 分别测 100/1000/10000 节点场景的可见性剔除、拖动帧时间、内存和边数量；作为实验规模，不作为已达成性能指标。
4. 正确处理图片/文本/视频、裁剪/绘制和参数面板，避免只测矩形节点。
5. 导入/导出往返、撤销重做和重启恢复通过后，才接实际运行状态；审批/取消依然使用原链路。
6. 数据格式不兼容前先提供迁移/回退验证；探索阶段不写生产画布数据。

## 4. 当前选择与未完成事项

- 已核实：GPUI Kit 0.11.0 可从 crates.io 获取，组件/API 分层可查证；终端与画布已有业务边界。
- 已调研：alacritty_terminal、gpui-terminal、bezel-terminal、WezTerm、gpui-flow、FerrumFlow、egui Scene/snarl/graphs、kurbo、rstar、Vello、iced 的职责与接入成本。后补的原生库改变了优先级：先核对现成原生 View/编辑器，避免直接自行重写。
- 未完成：候选库的产品集成、性能、平台、IME 和全面许可证验收。尚未接入上述显示库、替换 xterm 或 React Flow。
- 下一步：先做 alacritty 纯字节测试、原生 View 依赖审查和 gpui-flow/FerrumFlow 兼容性探针，再据实际结果更新选型，禁止为了显得已迁移就只显示终端文本或静态节点。

## 5. 设置可视化（2026-11-28）

使用统计采用当前已锁定 GPUI Kit 0.11.0 的 `LineChart`，交互及类型以本地同版本 chart 源码为准；官方组件入口为 [Chart](https://gpui-kit.com/component/chart/)。年度热力图由同一 GPUI 视图组合 Kit Button，提供日期焦点、选择和色阶交互，不引入另一套 UI 框架。它只负责消费原 CostService 账本，不推断或重算供应商价格。

备选 [Plotters SVGBackend](https://docs.rs/plotters/latest/plotters/backend/struct.SVGBackend.html) 可用于未来静态图表导出。本轮已有 Kit 图表满足基本交互，不增加 Plotters、wgpu 或 WebView 作为统计显示依赖。Kit 折线图不等价于终端或无限画布，以上 T/C 专项选型和准入要求不变。
