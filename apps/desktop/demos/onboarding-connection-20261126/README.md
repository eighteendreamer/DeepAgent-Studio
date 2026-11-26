# 初始化第一页：模型接入设计稿

这是三套独立 HTML 本地设计稿，用于确认布局和交互方向。入口为 `index.html`，也可以单独打开 `minimal.html`、`guided.html`、`studio.html`。请保留同目录的 CSS、JavaScript 和图片。

| 方案 | 文件 | 设计重点 |
| --- | --- | --- |
| A 极简聚焦 | `minimal.html` | 居中卡片、黑白灰、默认收起连接设置，降低首次输入负担 |
| B 分栏引导 | `guided.html` | 浅紫灰品牌区与表单分栏，说明产品价值，展开地址与协议 |
| C 深色工作台 | `studio.html` | 供应商导航、集中配置和实时连接摘要，适合自定义网关 |

## B 方向简化与 B1 表单重排

第二轮对比入口为 `guided-refined.html`。当前选定方向为 **B1**，直接打开 `guided-air.html` 查看最新表单布局。

| 方案 | 文件 | 设计重点 |
| --- | --- | --- |
| B1 留白分栏 | `guided-air.html` | 保留 43% 品牌分栏，右侧只有单行密钥输入；点击标题中的供应商打开底部配置面板 |
| B2 一体卡片 | `guided-card.html` | 品牌区与简化表单收进同一张卡片 |
| B3 窄侧栏 | `guided-rail.html` | 缩窄品牌区，增加表单周围留白 |

B1 默认标题为「通过 DeepSeek API 进行使用」，只显示一个 46px 高的 API Key 输入框与「确定连接」按钮。点击标题里的供应商名称打开 Bottom Sheet，设置供应商、协议、名称与 API 地址。当前内置选项严格对应 `crates/deepagent-persistence/src/harness_registry.rs` 的 DeepSeek、Layso，另提供自定义，不将 OpenAI、Anthropic 当作产品内置项；两项内置协议均按仓库默认 Responses 预填。

面板使用草稿：取消、Esc、关闭、点击遮罩都不应用修改。确认后关闭面板、更新标题；更换供应商、地址或协议会清空旧 Key，防止带入其他接入。确认配置时，主按钮居中收拢为 46px 圆形 √，显示「配置已应用」，随后恢复「确定连接」。点击主按钮则演示收拢、加载和完成 √；配置确认与真实连接验证是不同状态。

Bottom Sheet 视觉和交互参考用户指定的 https://uiarc.dev/components/bottom-sheet （本轮实际读取网页并查看展开效果）。为了保留可直接打开的独立 HTML，本地设计稿用原生 `dialog` 还原底部入场、抓手、遮罩、滚动区与确认操作，未安装 React 组件包；支持原生模态焦点限制、Esc、焦点返回、抓手点击/键盘展开和头部拖动释放后的展开/关闭。完整的跟手阻尼与速度投影不是本稿实现范围，正式落地应使用指定 Arc 组件。按钮收拢尺寸与缓动参考现有 `OnboardingWizard.tsx` 和 `onboardingMotion.tsx`。所有方案共用 `preview.js` 中的供应商、协议与校验规则，未修改生产向导。

## 交互范围

- 第一轮及 B2/B3 默认选中 DeepSeek 官方 API、Chat Completions 协议，可改为 OpenAI、Anthropic 或自定义供应商。最新 B1 采用上文中的产品内置列表和 Responses 默认值。
- 自定义供应商支持名称、Base URL、API Key 和三个协议选项。
- 供应商与协议分别呈现。预设按供应商提供相应协议选项；选择 DeepSeek Messages 时同步预设 `/anthropic` 根地址。自行编辑的地址不会被协议切换覆盖。
- 供应商切换会清空示例 Key 并重置为密码输入；输入内容只保留在当前页面内存中。
- 可以显示 / 隐藏 Key、展开 / 收起连接设置、恢复预设地址、体验必填和 URL 校验。
- 「连接并继续」仅演示加载和完成反馈，不发送网络请求、不验证真实 Key、不保存配置、不进入后续页面。请使用示例文字体验。
- 适配桌面与窄屏，提供标签、焦点提示、错误反馈和减少动态效果支持。

## 依据和边界

当前 `OnboardingWizard.tsx` 已有用户未提交改动，本轮不修改生产组件。协议名称来自 `src/harnessModelsApi.ts` 和 `src/components/settings/HarnessProviderEditor.tsx`；进度沿用当前向导的模型接入、外观、语言、沙箱、工作模式五个阶段。字段密度、按钮和输入框外观参考已有 shadcn 组件。

本地设计：三种布局、供应商预设选择和模拟连接反馈由本轮设计；用户要求可直接打开的 HTML，因此使用原生语义控件及共享 CSS/JS，无 React 构建依赖。它们不表示这些接入流程已在产品中实现。正式落地时应复用现有 shadcn、供应商注册与连接接口。

DeepSeek 根地址与 Messages 路径参考 `crates/deepagent-models/src/discovery.rs` 和 `crates/deepagent-app-core/src/canvas/canvas_provider_service.rs`；供应商协议能力与根地址另参考以下一手资料，设计稿不承诺模型可用性：

- DeepSeek：https://api-docs.deepseek.com/
- DeepSeek Responses 支持依据：https://api-docs.deepseek.com/quick_start/agent_integrations/codex/
- OpenAI：https://developers.openai.com/api/reference/resources/responses/methods/create
- Anthropic：https://platform.claude.com/docs/en/api/overview

## 本地预览

直接双击 `index.html` 即可。也可在本目录运行 Python 静态服务器：

```powershell
python -m http.server 8766 --bind 127.0.0.1
```

访问 `http://127.0.0.1:8766/`。目录内无远程字体、CDN 或运行时依赖。CSP 禁止连接请求和表单网络提交；文档链接仅在用户主动点击时打开外部网站。

## 本轮实际验证

- `node --check preview.js`：通过。
- `git diff --check`：通过。
- 本地 HTTP 服务中检查总览页与三套设计稿的实际截图；检查桌面短窗口布局和 390 × 844 窄屏，无横向溢出。
- 浏览器交互验证：空 Key 错误、Key 显隐、供应商切换清空 Key、DeepSeek Messages 地址联动、OpenAI / Anthropic 协议预设、自定义地址保留、无效地址校验、模拟连接加载和完成提示。
- 未调用真实供应商 API；未修改生产组件或 Tauri 契约，本轮未执行生产前端构建和 Rust 测试。

### B1 表单重排验证

以下是前一版 B1 表单重排的记录；最新 Bottom Sheet 版验证见下一节。

- `node --check preview.js`、`git diff --check`：通过。
- 浏览器截图检查 B1 默认桌面布局、展开后的自定义配置和 390 × 844 窄屏；窄屏默认与自定义状态均无横向溢出。
- 实际操作检查：空 Key 提示、Key 显隐、连接选项展开、DeepSeek Messages 地址联动、切换自定义后 Key 清空、填写自定义配置后的模拟加载与完成反馈。
- 原版 B 的页面渲染和空 Key 校验通过；B2/B3 页面与继续按钮可用。B1 浏览器日志无错误或警告。
- 此次仅改 HTML 设计稿，未执行生产前端构建、Rust 测试或真实 API 连接。

### B1 Bottom Sheet 版验证

- `node --check preview.js` 和 `git diff --check` 通过。
- 浏览器截图检查默认页、底部配置面板、模拟连接完成的圆形 √；DOM 实测 Key 输入框高 46px。
- 实际操作确认内置列表仅含 DeepSeek、Layso 和自定义；协议预填、Messages 根地址联动、名称与无效 URL 校验、确认回写标题、取消恢复原配置、取消保留示例 Key、更换接入清空旧 Key均通过。
- 390 × 844 窄屏截图检查面板和固定底部按钮，页面无横向溢出；抓手键盘展开、Esc 关闭后焦点返回入口均通过。
- B2 按钮文字可见、空 Key 校验通过；原版 B 空 Key 校验通过；B1 浏览器错误与警告日志为空。
- 未请求真实 API，未进行真实连接验证，未运行生产前端构建与 Rust 测试。
