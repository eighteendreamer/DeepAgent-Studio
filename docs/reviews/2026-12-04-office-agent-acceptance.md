# Office Agent 实际能力验收

> 本文记录修复前的验收证据。插件工具开关及 Excel 截断问题已进入后续修复，当前实现与复测结果见 [修复记录](2026-12-04-office-agent-fixes.md)。

日期：2026-12-04。本轮只添加测试与记录，没有修改业务逻辑、用户插件开关或已有文件，也没有真实模型调用或下载安装。

## 结果

| 项目 | 实测结果 |
| --- | --- |
| Word 生成与读取 | 通过：真实 `.docx`，标题、中文、列表、XML 特殊字符可读回 |
| Excel 生成与读取 | 通过：真实 `.xlsx`，两张表、中文和字符串单元格可读回；没有验收公式计算 |
| PDF 读取 | 通过：固定单页文本 PDF 的文本提取；无 pdfium 时返回文本降级 |
| 无 LibreOffice 的转换 | 返回明确的运行时未安装错误；没有宣称转换成功 |
| Word／Excel 预览 | 通过：生产 FilePreviewPlugin 加载上述真实二进制，Word 内容显示、Excel Canvas 内容显示和两表切换；截图已人工检查 |
| 插件启停 | 通过：真实插件包的预览 app 和输出风格随开关出现／消失 |
| 禁用后办公工具 | **边界不完整**：插件禁用后，真实 workflow → 统一工具注册表 → `office_read` 仍能读取 Word，并产生成功运行终态 |
| 大表格读取 | **存在静默丢行风险**：205 行表只读取前 200 行；sheet DTO 有 `truncated=true`，顶层为 false，`OfficeService::read_text` 扁平化后丢掉截断提示，`office_read` 返回文本不能说明还有未读取行 |

Office Agent 的插件 UI 入口与原生办公工具目前不是同一个启停边界：`tool_runtime::register_office_tools` 只检查 OfficeService 是否存在，未检查 `office-agent@builtin` 的启用状态。这验证了“插件开关不统一管控底层工具”的判断；它不等于工具绕过原有文件权限。

大表格问题来自 AI 全文读取复用了 FilePreviewService 的预览限额。本地建议是把预览与模型数据读取的返回契约分开：保留预览上限，模型读取提供显式范围、分页、总行数和截断信息，避免把前 200 行当作完整数据。修复不在本轮“测试”的范围内。

## 执行依据与复现

- 现有预编译单元测试实际执行：`office_service` 5 项、`file_preview_service` 13 项、`office_tools` 3 项，均通过。它们作为既有局部回归，不替代本轮重新编译的集成测试。
- `cargo test -p deepagent-app-core --test office_agent_acceptance --features runtimes --offline -j 1`：重新编译通过，1 项综合集成验收通过；检查了真实文件、插件投影、205 行限额和禁用后的真实工具执行。临时配置／内存数据库全部在 D 盘测试目录。
- `apps/desktop/scripts/check-office-agent.browser.cjs`：通过。真实生成文件、真实 Rust 提取 DTO、生产 React 预览器；仅替换 Tauri IPC 和 asset 传输。页面错误为空。
- Excel 渲染器使用 Canvas；第一次 UI 检查因试图查找 Canvas 内的 DOM 文本而超时。检查后改为画布绘制、表名、切换状态和截图核对，复测通过。
- 测试与截图产物分别位于忽略目录 `target/office-agent-acceptance/`、`apps/desktop/target/office-agent-ui/`。

未验收：真实付费模型自动选工具、原生 Tauri 文件选择／asset 传输、Microsoft Office 实机打开、复杂模板／公式／宏、扫描 PDF OCR、PPT 完整渲染、真实 LibreOffice／Pandoc 转换。未重跑全仓和前端生产构建：本轮没有生产代码变化，且上一轮已记录全仓既有电脑控制测试编译阻塞。
