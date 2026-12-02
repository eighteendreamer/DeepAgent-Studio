# 远程聊天图片粘贴与 PTY 文本投影

## 根因

- `Composer` 的 `model-only` 模式原先将附件预览和 `onPaste` 一起关闭。`RemoteChatPanel` 的发送回调也丢弃附件；`startChatV2` 的 TypeScript 包装未转交后端已有的 `attachments` 参数。
- 共享 SSH 终端返回的是 PTY 协议流。截图中的 `ESC[7m` / `ESC[27m` 是反显开关，`ESC[A` / `ESC[C` 是光标移动，`ESC[?2004l` 是括号粘贴模式切换。Shell 编辑器在命令回显和重绘时发送这些序列，左侧 xterm 正常解释；右侧工具卡片把它们当普通文本展示，出现方框和参数残片。
- 这是终端协议与文本展示边界缺失；本次复现不是中文 UTF-8/GBK 错配。错误出在上一轮将原始输出直接赋给工具 `stdout`。不能用修改远端 locale、关闭 Shell 功能或重新注入脚本解决。

## 实现

- 复用主 Composer 的图片校验、附件入库、缩略图、删除和发送链路。远程模式只开放图片粘贴，保留仅模型选择的工具栏；普通文字仍直接粘贴，不启用本机技能、文件扫描和权限菜单。
- 支持 Clipboard `files` 及 `items` 图片；处理未完成或失败时禁用远程发送，避免附件被静默漏掉。支持图片单独发送，并在用户消息中保留可点击预览。
- 复用现有 `RunAttachment::Image` / `InputAttachment` 契约，发送本机已入库的路径、MIME 和摘要，由后端现有图片链路供给模型。没有新增远端上传或执行能力。
- `BorrowedTerminal` 在 AI 输出边界使用 `vte 0.15.0` 生成可读文本。解析状态跟随读取游标，UTF-8 尾字节和 CSI/OSC/DCS 跨次读取均保留状态；被略过的历史也初始化解析器。
- VTE 关闭默认 std feature，OSC 使用固定容量缓冲区，超长未闭合控制字符串不会随读取无限增长。现有 `vtparse` 为便携终端的传递依赖，其 OSC 使用动态 Vec；这里采用 VTE 的有界模式。
- 保留换行、制表符及中文/emoji，清理终端控制协议并规范 CRLF。原始 SSH 历史、左侧 xterm、输入、租约、审批和取消仍使用原链路。
- 历史工具卡片在展示时用 `strip-ansi 7.1.2` 清理控制序列，复制按钮复用同一可读结果，不改历史数据库。

参考：本地 `借鉴/navop/crates/terminal/src/exec_capture.rs` 区分原始捕获与文本清理；`借鉴/claudecode/restored-src/src/utils/messages/mappers.ts` 使用 strip-ansi。VTE 的 API、容量模式及许可证已核对本机 registry 源码，strip-ansi 已核对官方 v7.1.2 源码及 MIT 许可证。这里的文本投影保留已有流式工具契约，属于本地适配设计，不复制参考项目业务实现。

## 边界

文本投影不重建完整屏幕，也不通过删除相似行猜测哪些是命令回显。保留真实回显和进度文本；全屏程序的布局和光标重绘继续由左侧 xterm 展示。已被错误转码为替换字符或丢失的历史字节不能凭模式猜回原文。

## 验证

- TDD：先复现远程粘贴处理缺失、图片单独发送被拒绝、桥接未传附件、旧工具卡片未清理控制码，以及原始 PTY 直接进入工具文本，再实现修复。
- 终端 crate 25 项通过，包含跨观察窗口的中文和控制序列、超长 OSC、初始历史解析状态、原始历史保持、取消、接管与输出预算。
- 前端定向测试 27 项通过；主输入框、图片完整性、发送准入等补充回归 79 项通过。
- 新浏览器夹具运行真实 React Composer / RemoteChatPanel / 工具卡片，验证 Clipboard files/items、缩略图、处理期间禁发、纯图片远程请求、用户消息预览与旧工具输出。截图产物位于 `apps/desktop/target/remote-media/`，已查看实际截图。
- TypeScript 检查与独立 `vite build` 通过。
- `cargo fmt --all -- --check`、终端 crate 的 Clippy（`--all-targets -- -D warnings`）通过。
- 设置 `DA_TEST_BASH=E:/Git/bin/bash.exe` 后运行 `cargo test --workspace --offline -j 2 --test borrowed_terminal --test borrowed_bash -- --include-ignored`，两个受影响集成目标共 10 项通过，含生产 SSH 后端与真实 Bash 的持久输入输出验收。本轮未重复运行不带目标过滤的 workspace 全量测试；上一轮的 `computer_control_all_apps.rs` 测试夹具编译错误不在本轮修改范围。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --lib --offline -j 2` 通过。
- 完整 `pnpm build` 已运行，仍在本轮未修改的 `check-hover-info.test.cjs` 两项断言失败（原生 title 和 Web 搜索开关 role）；构建日志位于 `apps/desktop/target/remote-media-build.log`。

浏览器使用合成图片和模拟 Tauri 准入；SSH 验收使用本机回环的真实 Bash（管道模拟行规程），不是用户真实远端 OS PTY 或真实模型图片理解验收。未操作截图中的业务服务或修改远端 Shell 配置。
