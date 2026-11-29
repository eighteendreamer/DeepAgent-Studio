# P3：原生终端离线探针

日期：2026-11-29。对应[远程工作台方案](gpui-remote-workbench-plan.md)的第三步；连接、租约、PTY 与文件工作台不在本次范围。

## 运行

在仓库根目录执行：

```powershell
cargo run --manifest-path apps/desktop-gpui/Cargo.toml -j 2 -- --terminal-probe
```

探针在 `backend::init` 之前分流，使用独立窗口，不打开应用数据库、凭据或 SSH，不创建进程/PTY。普通启动保持原入口。若旧程序仍锁住默认 exe，请先手动关闭旧预览再运行；验证过程中不强制关闭用户窗口。

工具栏使用现有 Arc 紧凑按钮：重播固定样本、追加回滚样本、切换/退出交替屏、查看查询响应、固定多行粘贴编码样本。字节只显示在底栏和内存收集器，不回显成 ANSI，不写终端或日志。这里的工具栏是开发探针，不加入正式远程工作台。

## 依赖选择与适配依据

- 固定 `alacritty_terminal = 0.26.0`，关闭可选 serde；Apache-2.0、Rust 1.85，实际 API 以下载的发布包为准。只使用 `Term`、`Processor`、网格/选区和事件，未使用它的 tty/event loop。其包仍包含跨平台 tty 的传递依赖，关闭 serde 并不移除这些依赖。
- 当前 GPUI Kit 0.11.0 使用 gpui-pre 0.3.14。核对 Bezel 0.2.34 的 emulator、view、keys 和 Cargo 清单：它使用 bezel-gpui 0.3.34、bezel-theme、bezel-ui，渲染还连带图片/媒体模块。实体和窗口类型不能直接混用。源码适配还需替换 theme、输入/焦点、绘制 API 和媒体层；当前 GPUI 的 ContentMask 结构与其调用也不同。
- 因此采用本地 `features/terminal` 的小型绘制边界，继续使用本项目 GPUI；没有引入第二套 GPUI，没有复制 Bezel 或 Zed 的业务代码。本次对 Bezel 是发布源码和依赖边界比较，未构建第二个 Bezel 运行时，也不提供两套 renderer 的同机性能对比。

一手资料：[Alacritty 发布 API](https://docs.rs/alacritty_terminal/0.26.0/alacritty_terminal/)、[发布包清单](https://docs.rs/crate/alacritty_terminal/0.26.0/source/Cargo.toml)、[Bezel 发布包清单](https://docs.rs/crate/bezel-terminal/0.2.34/source/Cargo.toml)。在线检索工具本轮返回 503，Alacritty 改从 static.crates.io 下载正式发布包，结合已有一手源码核对 API，并由 Cargo 锁定 registry 校验和。

## 本地实现边界

| 文件 | 职责 |
| --- | --- |
| `features/terminal/screen.rs` | 原始字节喂入 Alacritty，保留跨块状态，尺寸/reflow、回滚和选区；返回查询响应，缓存可见网格 |
| `bytes.rs` | 原始字节边界适配，最多保留 3 字节不完整 UTF-8 后缀，规避 VTE 0.15 部分码点恢复分支吞掉后续 ASCII 的已复现问题 |
| `element.rs` | 唯一原生网格 Element；按实际等宽字体测量，ASCII 合批，复杂字形按列定位；背景合并和内容裁剪 |
| `glyph.rs` | 常见块字符/象限的单元格几何，边缘对齐设备像素；用于验证 QR 类字符画接缝 |
| `palette.rs` | 离线探针固定调色板、ANSI/256/真彩色与终端动态色；不是应用偏好存储 |
| `input.rs` | 基础 xterm 特殊键、修饰键、应用光标模式和 bracketed paste 编码 |
| `ime.rs` | GPUI EntityInputHandler，UTF-16 范围、预编辑与提交分离、候选窗定位 |
| `view.rs` | 焦点、滚轮、拖选/词/行/矩形选区、显式复制、同步更新超时；只有离线输入收集器 |
| `probe.rs` | 独立验证窗口与固定字节样本 |
| `tests.rs` | 字节/状态测试、真实 GPUI 控件与缩放测试、离线吞吐观测 |

边界与预算是本地设计：Alacritty 不提供兼容当前 GPUI 的 View，因此需要显示适配；通过字节夹具、控件测试和实际窗口检查验证。每次解析内部以 64 KiB 分块，查询回复及单次输入/组合文本上限 64 KiB；回滚上限 10,000 行，可见网格上限 500×300，不为历史行建立控件。回复超限返回明确错误，不作为成功处理。OSC52 禁用，不由终端输出访问剪贴板、打开 URL、改标题或执行进程。

逐边界回归曾在固定样本 split=22 失败：`·` 的首字节位于前一块，VTE `advance_partial_utf8` 在恢复字符时把随后空格也计入消费字节，却只打印第一个字符。`bytes.rs` 保持字节原样、不做有损 UTF-8 转换，避免向该分支交付不完整码点；非法字节和 ANSI 控制序列仍原样交给 Alacritty。没有修改 Cargo 缓存源码或建立另一套 ANSI 解析器。真正 EOF 时的不完整尾字节处理随 P4 的输出 cursor/gap/EOF 一起接入。

## 验证与缺口

本轮实测结果在[迁移进度 R045](gpui-migration-progress.md)记录，未通过的项目不视作验收完成。

R045交付时，P4 接入前仍需实现原 `TerminalSessionBackend` 的订阅/补读、cursor/gap/EOF、会话/transport generation、输入租约与续租/锁定/接管、写入排队、查询回复独立路由、真实 resize 和关闭。原 `terminalInputPolicy.ts` 的多行/控制字符/危险/超大粘贴检查与确认必须接回原输入边界；本探针只有编码样本，不能代替安全策略。R046已实现上述单SSH终端基础接入，实际范围/验证见[单SSH终端](gpui-ssh-terminal.md)，离线探针自身仍不连接真实会话。

本次不宣称 Kitty 键盘、鼠标报告、Sixel/Kitty 图片、ZWJ emoji 全组合、完整搜索/链接、光标闪烁、多会话和真实 TUI 已兼容。固定深色探针不代表产品明暗主题已接入。实际 Windows 输入法候选选择、跨显示器 DPI、持续远程输出帧率和端到端键入延迟需专项验收；测试平台模拟缩放/组合输入不能替代这些结果。
