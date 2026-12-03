# MCP 配置标签页与待办浮层生命周期

## 范围与依据

- 仅调整 Tauri 前端的 MCP 配置编辑器和聊天输入框上方的待办浮层。
- 复用现有 `shadcn/arc/tabs.tsx`，该组件已适配 [Arc Tabs](https://uiarc.dev/components/tabs) 及其 [MIT 组件源码](https://uiarc.dev/r/tabs.json)。没有新增依赖。
- 保留现有 MCP DTO、解析规则、测试与保存接口，以及缓存状态读取、手动刷新和完成事件机制。
- 没有调整 MCP 连接、模型、权限、沙箱、运行事件或历史持久化链路。

## 实现

### MCP 配置

`MCPSettings.tsx` 使用“表单配置 / JSON 配置”标签页，两种模式共用一份配置草稿和“测试连接 / 保存”操作。合法 JSON 输入立即更新草稿，移除“填入表单”操作；多服务器配置需要先选中其中一个。

切换回 JSON 时，`serializeMcpConfigDraft` 只输出可编辑字段。环境变量、参数、HTTP headers、cwd、响应预算和 enabled 得以保留，插件归属及只读来源元数据不会进入 JSON。

无效 JSON 保留最后一份合法草稿并阻止测试、保存，切换标签页不能绕过校验；主动修改表单后，以表单草稿为准。连接测试记录草稿版本，编辑后的过期测试结果不会再显示为当前配置的结果。保存期间禁用编辑，并防止重复提交。

### 待办浮层

原组件只根据历史待办是否存在决定显示，因此运行结束后仍保留入口。现在由 `ChatView` 的 `busy` 状态控制显示：运行结束后移除待办入口和已打开的待办浮层，保留文件变更入口。

新用户消息开始时清空当前待办投影，避免下一轮短暂继承上一轮任务；不修改或删除对话历史，也不把未完成任务伪造为已完成。

## 验证

1. TDD：修改前补充测试，28 项中 5 项失败，覆盖标签页缺失、结束后待办残留及跨轮继承；失败记录保存在本地构建目录。
2. 以下相关回归共 **95 项通过**：

   ```text
   node --test scripts/check-mcp-json-import.test.cjs scripts/check-mcp-response-budget.test.cjs scripts/check-composer-activity.test.cjs scripts/check-composer-controls.test.cjs scripts/check-chat-responsiveness.test.cjs scripts/check-process-collapse.test.cjs
   ```

3. `node node_modules/typescript/bin/tsc --noEmit`：通过。
4. `node scripts/check-mcp-tabs-todos.browser.cjs`：通过。真实 React、Arc Tabs 和待办 Popover 在 Chromium 中验证自动同步、无中间确认步骤、多服务器选择、过期测试结果隔离、测试与保存载荷一致、无主动探活、运行结束隐藏及保留文件变更。检查了表单和 JSON 页面截图。
5. `pnpm build`：执行但未通过，阻断在既有 `check-hover-info.test.cjs` 的两项检查：`SubagentConversationPanel.tsx` / `UsageSettings.tsx` 原生 title 和搜索设置缺少预期 `role="switch"`。相关文件未在本轮修改。
6. 独立执行 `node node_modules/vite/bin/vite.js build`：通过，耗时约 1 分 20 秒；保留现有浏览器兼容性与大 chunk 警告。

浏览器测试使用模拟 MCP API 和合成配置，没有连接用户真实服务器或调用模型。截图和构建日志保存在 `apps/desktop/target/`，不纳入提交；尚未做真实 Tauri 桌面及真实 MCP 服务验收。本轮没有修改 Rust 源码，未运行 Rust 构建或测试。
