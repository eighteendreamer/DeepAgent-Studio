# Markdown 表格复制样式与放大预览

## 范围与实现

主对话、远程对话和数学 Markdown 共用 `MarkdownText.shared.tsx` 的 table 渲染器；本轮通过一个 `MarkdownTable` 组件统一增加右上角复制、放大操作，不修改模型输出、对话事件或数据库。此前的远程工具空命令分析不属于本轮修改范围。

- 复制读取当前表格 DOM，输出 `text/html` 与 TSV 格式的 `text/plain`。HTML 保留表头底色、文字颜色、边框、字号、字体、粗体、行内代码、对齐和安全网页链接，样式为计算后的内联值，不依赖本系统 class/CSS。现代 WebView 返回的 CSS Color 4 颜色转换成常见的 sRGB 值，便于富文本软件识别。
- 导出只遍历表格与文本排版标签，不复制工具栏、脚本、事件属性或应用内部属性。没有把模型 HTML 直接拼进剪贴板。
- 复用 `clipboard.ts`，优先使用 `ClipboardItem` 同时写入 HTML 和文本；旧环境或 API 拒绝时尝试既有 `copy` 事件路径，并同时设置两种格式。若无法复制富文本，明确显示失败，不把仅复制纯文本当成成功。
- 放大复用已有 shadcn Dialog / GlobalModal：深色遮罩、居中独立表格、限定视口大小、内部滚动、复制和关闭按钮。支持 Esc、点击遮罩关闭、弹窗内焦点循环及关闭后恢复到放大按钮；流式新增的行继续更新，不缓存旧 HTML 截图。
- 复制按钮显示成功或失败图标与可访问状态。原表格保留横向滚动；不新增依赖或 Tauri command。

API 依据来自仓库现有 Clipboard/预览组件以及已安装 TypeScript `lib.dom.d.ts` 的 ClipboardItem、Clipboard.write、ClipboardEvent.clipboardData、getComputedStyle、CanvasRenderingContext2D 契约。

## 验证

- TDD：先运行真实 Markdown 浏览器夹具，复现没有“复制表格”按钮的失败，再实现共享组件。
- `check-markdown-table.browser.cjs` 通过：真实 React/GFM 渲染、HTML/TSV 两种格式、表头与粗体/代码样式、右对齐、边框、可移植颜色、安全属性、放大、流式更新、Tab 焦点循环、Esc/遮罩/按钮关闭、恢复焦点、420px 窄视口，以及富文本回退和失败提示。已查看实际放大截图。
- Markdown 图表、远程聊天、消息目标定向测试 18 项通过。
- `tsc --noEmit` 与独立 `vite build` 通过。
- 完整 `pnpm build` 已运行，仍停在本轮未修改的 `check-hover-info.test.cjs` 两项既有断言：原生 title 与 Web 搜索开关 role。日志在 `apps/desktop/target/markdown-table-build.log`；未宣称完整构建通过。

浏览器验收拦截剪贴板写入、检查实际 ClipboardItem 的 HTML/文本载荷；旧 copy 事件使用合成事件。未实际在 Word/WPS/Excel 中粘贴验收。支持富文本的目标可保留表格样式；仅接收纯文本的目标使用 TSV。不同编辑器对边框、字体、表格宽度的解释可能不同。

截图位于 `apps/desktop/target/markdown-table/expanded.png`。测试夹具、日志、截图和构建产物不提交。
