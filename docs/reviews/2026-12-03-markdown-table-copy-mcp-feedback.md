# Markdown 表格复制与 MCP 连接反馈

## 根因与修改

- `MarkdownTable` 原来从渲染后的单元格生成 TSV 作为剪贴板纯文本，丢失 Markdown 分隔行、对齐、强调、代码及链接语法。现在由普通和数学 Markdown 渲染器提供原文上下文，使用解析节点的位置提取对应表格源码；不改变稳定的渲染回调，不因流式更新重建表格或放大弹窗。
- 剪贴板纯文本改为表格 Markdown，保留已有带样式 HTML 以兼容富文本应用。不支持 HTML 复制时，允许降级为 Markdown 纯文本；全部写入失败时仍显示错误。放大视图使用同一份源码。
- `MCPSettings` 原来持有测试结果并展开全部工具名称和描述。现在复用既有 `message` 组件，成功只提示“已连接，共 X 个工具”，失败显示错误；保留配置版本检查，编辑后不会弹出过期测试的成功提示。

没有增加依赖，没有修改 Rust、MCP 连接、主动探活、权限、沙箱或持久化逻辑。本地设计仅涉及现有 Markdown 源文到复制内容的映射，以及现有消息提示组件的复用。

## 验证

- 修改前：MCP 消息反馈新增用例 2 项失败；浏览器复制用例明确复现实际 TSV 与预期 Markdown 不一致。
- 相关回归 32 项通过：

  ```text
  node --test scripts/check-mcp-json-import.test.cjs scripts/check-mcp-response-budget.test.cjs scripts/check-message-notices.test.cjs scripts/check-remote-chat.test.cjs scripts/check-message-targets.test.cjs scripts/check-markdown-charts.test.cjs
  ```

- `tsc --noEmit` 通过。
- MCP 浏览器验收通过：8 个合成工具仅生成一个简短消息，编辑器无工具清单，编辑后的旧测试不弹消息；JSON 同步、测试与保存载荷一致及待办生命周期保持通过。
- 表格浏览器验收通过：覆盖原始 Markdown 精确复制、周边正文排除、多个表格隔离、对齐与格式、转义竖线、数学渲染器、放大与流式更新、富文本样式、剪贴板降级和错误。测试使用独立 Vite 缓存，避免不同测试与正在运行的开发服务器相互触发依赖重建。
- `pnpm build` 已执行，停止在未修改的 `check-terminal-shell.test.cjs`：PowerShell 子进程 `spawnSync pwsh ETIMEDOUT`，10 秒超时。本轮未修改终端脚本。
- 独立 `node node_modules/vite/bin/vite.js build` 通过，耗时约 1 分 57 秒，保留已有外部模块兼容性及大 chunk 警告。

浏览器使用真实组件与模拟剪贴板/MCP API；没有使用用户配置、凭据或真实服务器。截图及日志保存在 `apps/desktop/target/`，不提交。未执行真实 Tauri 桌面与系统剪贴板目标应用验收；没有 Rust 变更，未运行 Rust 测试。
