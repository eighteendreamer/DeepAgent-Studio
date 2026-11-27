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

当前构建会读取 `../desktop/package.json` 和中文 locale 的项目元数据，必须在完整源码树中构建。没有要求安装 gpui-shell、Node 或 pnpm 来运行原生预览。

## 目录与约束

- `src/main.rs`：应用和窗口入口。
- `src/host.rs`：插件插槽和导航外壳，不含页面业务。
- `src/host/actions.rs`：仅接受固定的 HostAction；目前只开放复制/打开公开项目地址。
- `src/plugins/mod.rs`：编译期页面贡献清单，不是工具注册表或第三方插件 ABI。
- `src/plugins/about/`：唯一首批页面；以后每页单独一个目录。
- `src/theme.rs`：现有视觉 token 的原生投影。
- `src/feedback.rs`：统一 Notification 入口。禁止 Alert/AlertDialog。
- `build.rs`：读取原产品元数据，失败明确中止，不静默使用伪版本。
- `src/tests.rs`：通过实际 GPUI 控件事件验证剪贴板和打开链接（测试平台，无真实外部操作）。

本预览不启动模型、PTY 或工作流，不读取生产密钥，也不写用户数据库和配置。打开项目只使用固定公开 HTTPS URL；复制只写该公开地址到剪贴板。

## 跟踪

- [执行方案](../../docs/ui/gpui-migration-plan.md)
- [页面和功能台账](../../docs/ui/gpui-migration-progress.md)
- [终端和画布 Rust 库选型](../../docs/ui/gpui-terminal-canvas-research.md)

“代码已写”“预览已验证”“正式切换”是不同状态。以台账的实测结果为准。
