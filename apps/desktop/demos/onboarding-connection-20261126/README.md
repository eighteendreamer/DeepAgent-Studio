# 初始化第一页：模型接入设计稿

这是三套独立 HTML 本地设计稿，用于确认布局和交互方向。入口为 `index.html`，也可以单独打开 `minimal.html`、`guided.html`、`studio.html`。请保留同目录的 CSS、JavaScript 和图片。

| 方案 | 文件 | 设计重点 |
| --- | --- | --- |
| A 极简聚焦 | `minimal.html` | 居中卡片、黑白灰、默认收起连接设置，降低首次输入负担 |
| B 分栏引导 | `guided.html` | 浅紫灰品牌区与表单分栏，说明产品价值，展开地址与协议 |
| C 深色工作台 | `studio.html` | 供应商导航、集中配置和实时连接摘要，适合自定义网关 |

## 交互范围

- 默认选中 DeepSeek 官方 API，Chat Completions 协议；可改为 OpenAI、Anthropic 或自定义供应商。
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
