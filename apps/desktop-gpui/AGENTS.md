# GPUI 原生迁移入口规则

继承仓库根 AGENTS.md。当前用户指定 GPUI Kit，因此本目录基础控件来自 gpui-kit::component，不引入 React/shadcn 页面。

用户后续指定分栏使用 Arc-rs Resizable panels：`vendor/arc-resizable` 为上游组件的 MIT 双轴适配版，动效使用 crates.io 的 `arc-motion = "=0.1.0"` / `arc-tokens = "=0.1.0"`。侧栏与底部终端统一使用该组件；不要恢复第二套分栏/收纳状态或另写页面专属动画。

用户最新指定 Arc SDK 使用 crates.io：应用与紧凑控件适配层统一依赖 `arc-gpui = { version = "=0.1.0", default-features = false }`，通过 `arc_gpui::ui` / `motion` / `tokens` 使用已发布组件和内核；禁止恢复 Arc Git/rev 依赖。分栏仅依赖同版本的 motion/tokens，避免引入无关 UI。`flow` / `flow_core` 是 SDK 的可选画布能力，当前页面未使用，不因更换依赖源而默认启用。

外观页继续使用 Arc 控件，不以 Kit 控件外面套同名包装代替。背景强度使用真正的 Arc Slider，复用原主题 Controller 的预览/提交。Arc 与 Kit 颜色由 `theme/arc.rs` 单向投影，不新增第二套偏好状态。升级版本时须核对已发布源码、GPUI Kit 兼容性、Cargo.lock 和实际窗口/交互回归。

交互和布局遵循[根目录 UI 设计与规范同步规则](../../AGENTS.md#56-ui-设计与规范同步)。原 Tauri 页面仅供核对业务行为，不能用 Arc 展示页的椭圆大按钮代替复现。`vendor/arc-controls` 保留原有局部紧凑适配（按钮、普通 Select、分段、浮层选色和抽屉），其内核/动效来自已发布 SDK；滑块和开关通过 SDK 直接使用。三个选色入口不撑高设置行，图片区域整体可点、支持预览/替换/删除；不恢复旧浏览器 1 MB 编码配额。异步保存不应禁用整页或重复重设主题/窗口材质。

- 每个页面单独放 `src/plugins/<page>/`；一个代码文件不能实现多个页面的业务。
- 每项设置独立放 `src/plugins/settings/<category>/`，通过 `src/plugins/registry.rs` 总路由注册与切换；分类名称、图标和挂载入口归该目录所有，导航从同一注册表派生，不另建分类表。
- 设置外壳只负责导航、收纳和内容插槽；未迁移分类可复用无业务的占位组件，真实业务必须写入各自目录，不能集中到占位组件或宿主。
- Host 只处理窗口、插件插槽、导航和公共 typed action；页面不直接引用其他页面。
- 导航区分页面、弹窗与动作：搜索不加入页面路由，新对话走同一开始页动作；技能/知识库/插件/自动化复用公共项目侧栏，画布沿用独立窗口。不在各页面复制导航或项目侧栏。
- 这是编译期内部页面插件，不是第三方插件沙箱或动态 ABI。不要擅自引入 gpui-shell、动态库加载或脚本执行。
- 禁止使用 Alert、AlertDialog 或原生阻塞 alert；提示统一经过 `feedback` 的 Notification，确认用普通 Dialog，审批复用原审批链。
- 不新增 runtime/store/审批/取消/工具注册表。真实业务接入必须复用现有 AppCore 和权限边界。
- 终端/画布采用经验证的专用 Rust 显示内核；不将普通文本或静态矩形视为替换完成。
- 保留原 desktop 入口；不要自动写生产数据、启动 PTY 或访问密钥来验证预览。
- 修改后更新 `docs/ui/gpui-migration-progress.md`：具体功能、未完成项、验证结果、入口和回退状态。
- 只有实际编译/测试/原生窗口验证通过才写“预览已验证”；没有切换生产入口不能写“已替换”。

本目录独立 workspace，命令见 README.md。新依赖版本/签名从锁定源码和官方资料核实，不从旧版文档猜测。

## 构建目录隔离

- 正常开发只使用本工作区的 `target/`。`.tmp` 中的源码快照、旧版基线和独立验收 checkout 必须使用它们各自的构建目录；运行 Cargo 时显式传入 `--target-dir <该快照绝对路径>/target`，不得指向本目录的 `target/`。隔离数据目录和窗口标题不能替代构建目录隔离。
- 不通过修改源文件时间戳或改依赖版本强制绕过缓存。若出现“源码存在、check通过、build/run找不到类型”，先核对实际链接的本地crate产物与dep-info；确认陈旧产物后，只用 `cargo clean -p <本地crate>` 清理对应包，再验证正常工作目录下的 `cargo build`。
- 最终交付需要验证当前工作区的实际构建；隔离基线通过不能替代用户执行 `cargo run` 所使用依赖图的编译。
