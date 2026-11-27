# DeepAgent Studio GPUI 原生迁移预览

独立 Rust workspace，固定 GPUI Kit 0.11.0。保留 `../desktop` 原 Tauri/React 入口；当前只实现关于页的部分预览，不是完整替代桌面端。

## 运行与检查

在仓库根目录运行：

```powershell
cargo run --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo fmt --manifest-path apps/desktop-gpui/Cargo.toml --all -- --check
cargo check --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo test --manifest-path apps/desktop-gpui/Cargo.toml -j 2
cargo clippy --manifest-path apps/desktop-gpui/Cargo.toml --all-targets -j 2 -- -D warnings
```

当前构建会读取 `../desktop/package.json`、原有 locales 的 about 文案，以及原有头像、二维码资源，必须在完整源码树中构建。资源编入原生程序，运行不依赖当前工作目录或联网下载。没有要求安装 gpui-shell、Node 或 pnpm 来运行原生预览。

## 目录与约束

- `src/main.rs`：应用和窗口入口。
- `src/host.rs`：插件插槽和导航外壳，不含页面业务。
- `src/host/actions.rs`：typed HostAction；复制页面文本和打开三个固定公开仓库地址，复制后读回验证。
- `src/plugins/mod.rs`：编译期页面贡献清单，不是工具注册表或第三方插件 ABI。
- `src/plugins/about/`：唯一首批页面；以后每页单独一个目录。
- `src/plugins/about/model.rs`：从旧 locale 构建的只读目录；保持逐字段中文回退，不另存开发者资料。
- `src/plugins/about/contact_field.rs`：逐字段复制、提示和 1.2 秒状态；弹窗和开发者卡片分别在本目录独立文件。
- `src/assets.rs`：原有产品图片及页面所需 Kit 图标的嵌入边界。
- `src/theme.rs`：现有视觉 token 的原生投影。
- `src/feedback.rs`：统一 Notification 入口。禁止 Alert/AlertDialog。
- `build.rs`：读取原产品元数据，失败明确中止，不静默使用伪版本。
- `src/tests.rs`：真实 GPUI 控件事件覆盖联系复制/重试计时、弹窗/焦点、窄窗、语言、主题、固定链接和嵌入资源（测试平台，无真实外部操作）。

本预览不启动模型、PTY 或工作流，不读取生产密钥，也不写用户数据库和配置。打开链接只使用固定公开 HTTPS URL；复制原页面联系资料或项目地址，不记录剪贴板内容。语言、Light / Dark 和项目地址复制为底部隔离的预览工具，不代表生产设置已迁移。

关于页已加入两位开发者、原始头像、联系字段、支持二维码及 Kit Dialog。原按钮中心缩放动效、自定义主题、DPI/IME 和真实浏览器最终导航仍有验收缺项；完整状态以台账为准。

## 跟踪

- [执行方案](../../docs/ui/gpui-migration-plan.md)
- [页面和功能台账](../../docs/ui/gpui-migration-progress.md)
- [终端和画布 Rust 库选型](../../docs/ui/gpui-terminal-canvas-research.md)

“代码已写”“预览已验证”“正式切换”是不同状态。以台账的实测结果为准。
