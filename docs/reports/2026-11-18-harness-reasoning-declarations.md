# Harness 思考声明实测记录

日期：2026-11-18。

> 下列矩阵属于 H027/H028 的历史程序。用户已改为天枢五档，旧七档及供应商默认策略丢弃；这些结果不证明 H029 新版通过。H029 验证结果见文末。

此报告记录各阶段真实测试，不替代新版五档矩阵。

## 测试边界

通过脚本连接原生 Tauri 程序的 WebView2 CDP，真实点击模型选择器、输入框并发送。
独立数据目录从已有加密配置复制，仅使用授权测试账户；没有修改用户正式数据。
透明本地代理原样转发，记录模型名、思考参数、HTTP 状态、事件类别和耗时；
不在报告中包含凭据、提示词、回答正文、数据库或完整运行日志。

矩阵程序 SHA256：`6A940233DFEC698629827709A22302107C357E148D1A154879877E0A494561B4`。
共 14 个模型、18 个场景。模型列表中的第三方条目当时没有思考声明，因此只能测试
不显式发送 effort 的默认请求，不能称为第三方可选档位验证完成。

## 原生参数矩阵

| 供应商/模型 | 选择 | 发出 effort | 返回 effort | 对话终态 | 总耗时 ms |
| --- | --- | --- | --- | --- | ---: |
| DeepSeek/deepseek-flash | 默认 | high | high | 完成 | 14948 |
| DeepSeek/deepseek-flash | off | none | none | 完成 | 9432 |
| DeepSeek/deepseek-flash | low | low | low | 完成 | 10128 |
| DeepSeek/deepseek-flash | high | high | high | 完成 | 10562 |
| DeepSeek/deepseek-flash | max | max | max | 完成 | 10953 |
| Layso/claude-fable-5-2 | 默认 | 省略 | 未回显 | HTTP 400，模型不可用类错误 | 8777 |
| Layso/claude-haiku-5-5 | 默认 | 省略 | 未回显 | HTTP 400，模型不可用类错误 | 8714 |
| Layso/claude-opus-5 | 默认 | 省略 | 未回显 | HTTP 400，模型不可用类错误 | 6145 |
| Layso/claude-opus-5-5 | 默认 | 省略 | 未回显 | HTTP 400，模型不可用类错误 | 6529 |
| Layso/deepseek-v4.1-flash-1017 | 默认 | 省略 | 未回显 | 完成 | 13427 |
| Layso/doubao-seedream-5-0-pro | 默认 | 省略 | 未回显 | HTTP 404，upstream_error | 8378 |
| Layso/gemini-3-flash-preview | 默认 | 省略 | 未回显 | 完成 | 10512 |
| Layso/glm-5.3-flash | 默认 | 省略 | 未回显 | 完成 | 9912 |
| Layso/gpt-6.2-sol | 默认 | 省略 | medium | 完成 | 12137 |
| Layso/grok-4.7 | 默认 | 省略 | 未回显 | 完成 | 12993 |
| Layso/kimi-k3.1-pro | 默认 | 省略 | 未回显 | 完成，先收到一次 HTTP 502 | 11338 |
| Layso/minimax-m3-1-flash | 默认 | 省略 | 未回显 | 完成，先收到一次 HTTP 502 | 41958 |
| Layso/qwen4-max | 默认 | 省略 | 未回显 | 完成 | 13543 |

13 个场景完成、5 个失败。DeepSeek 五例发出与回显一致；gpt-6.2-sol 在未发 effort 时
回显 medium，只能确认本次供应商选择了 medium，不能据此推断其他模型的默认值。
其余未回显的场景不能证明供应商实际采用的内部强度。

四个 Claude 失败请求使用当时注册表中的 Responses 协议；此处只记录真实 HTTP 失败，
没有为通过矩阵自动改协议。用户随后另外授权 Claude Messages 接口，独立 UI 验收另记。
两次 502 后再次请求的行为也已保留，不能将总耗时全部视为模型生成时间。

## 默认档位修复依据

用户确认采用模型声明：在设置页配置支持档位、API 参数映射和默认档位。
切到默认 high 的模型时，胶囊显示“高”，滑轨自动选中 high，仍可改选 low 等已启用档位。

DeepSeek Harness 的 `ModelSelect.tsx` 使用当前选择或 `reasoning.defaultEffort`；
仅缺少默认档位时提供供应商默认项。其 `llm-pi-ai` 使用锁定的 pi-ai 1.3.0 目录，
目录按供应商和精确模型 ID 索引；本次第三方列表有七个 ID 不在该目录。
因此没有把相似名称当作能力依据，也没有把所有第三方模型自动配置成 high。

后端新增 `reasoning_default` 到既有模型 capabilities JSON，默认值和手动选择共用映射。
未启用的默认档位在写入前拒绝。无数据库迁移、无新运行链。

## 已完成的相关验证

- 编辑器/Composer：54 项通过，包括默认值重开、非法默认值拒绝、切换自动选 high 后可改 low。
- TypeScript 检查及完整桌面构建通过。
- Models/http lib：280 项通过；思考声明三协议测试：6 项通过。
- AppCore 模型 resolver/service/registry run/seed：54 项通过。
- 原生新版编译、默认档位截图与完整 UI 验收继续执行，结果在执行记录 H028 补充。

全仓格式仍有未修改 `crates/deepagent-core/src/id.rs` 的四处旧差异；
未宣称完整 workspace 或严格 clippy 门禁通过。
