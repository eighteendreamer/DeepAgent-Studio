# 消息发送与流式显示回归排查

## 范围与根因

本轮只处理主会话的消息动画与事件转发，不修改独立画布、模型参数、权限或超时配置。

`App.updateTranscript` 会把新的 turn activity 投影到用户消息，`chatMessageMapper` 因此产生新的用户 block。`UserMessageBubble` 原先把整个 block 传给 `useMessageEditMotion`，成为 layout effect 依赖；每次流式更新都会销毁 ResizeObserver、读取布局并重新运行收起动画。动画一直被重启时，气泡尺寸难以稳定。

另一个触发条件是开发模式 React StrictMode 的 effect 重放：原代码仅跳过首次关闭状态，重放时又开始一次关闭动画。动画应只由编辑状态的实际切换触发；内容、字体、宽度的真实变化继续交给原有 ResizeObserver。

`api.unwrapRunPayload` 还会为每个事件（包括其他 run 的事件）执行 console.log。删除这条临时逐事件日志，保留 run ID 过滤、事件顺序和后端诊断链路。

## 请求延迟与集中返回

只读检查截图对应的两次请求遥测及事件时间戳，未读取或修改凭据：

| 项目 | 第一轮 | 第二轮 |
| --- | ---: | ---: |
| 请求字节 | 57,594 | 57,747 |
| prompt tokens | 15,307 | 15,344 |
| 缓存命中 tokens | 0 | 15,104 |
| 首个 HTTP body chunk | 6,688 ms | 13,010 ms |
| 首个可见 token | 6,710 ms | 13,055 ms |
| 从 run accepted 到 model request started | 402 ms | 542 ms |
| 正文增量数量 | 7 | 7 |

每轮正文增量集中在约 4–7 ms 的窗口内。SDK 流投影和运行时回调没有发现等待完整响应后统一返回的分支。以上证据将主要等待定位在首字节之前；它不能进一步区分中转站排队、模型推理或其他上游因素，也不能据此承诺修改前端能把响应恢复到固定几秒。

## Windows 通知身份

项目固定的 `tauri-plugin-notification 2.4.0` 在可执行文件位于 `target/debug` 或 `target/release` 时不设置通知 app ID；其 `notify-rust 4.19.0` 依赖默认使用 PowerShell 的 ID。

[Tauri 官方通知文档](https://v2.tauri.app/plugin/notification/) 同样说明：Windows 通知面向已安装应用，开发模式显示 PowerShell 的名称与图标。这不意味着任务改由 PowerShell 执行。本轮没有为开发运行写注册表、伪造安装身份或修改通知依赖；安装包的通知身份没有进行实机验收。

## 验证

- `check-message-stream.browser.cjs --baseline`：加载 HEAD 的真实消息组件，连续增量复现动画反复启动，断言失败。
- 修复后的同一浏览器夹具：使用真实 React/StrictMode、MessageTurn、MarkdownText 和样式，90 次增量全部持续可见，短消息 shell 高度始终 48 px，内容变化自动重新测量，编辑/取消可用，无 page error。隔离 Vite 使用随机端口与独立缓存，退出时关闭浏览器和服务器。
- `check-message-edit-motion.test.cjs`：补充静止气泡连续重渲染和 StrictMode effect 重放回归。
- `check-chat-admission.test.cjs`：补充 100 次事件的 run ID 隔离与无逐事件日志验证；发送、取消与重试恢复的相关回归通过。
- `cargo test -p deepagent-models --features http --test sdk_runtime --offline -j 1`：16 项通过，新增三协议延迟增量且保持连接打开的验证。每个增量都能在 EOF 前交付。
- `pnpm build`：完整脚本通过，1,026 项测试通过、3 项跳过，TypeScript 和 Vite 构建通过。之后增加的 StrictMode/日志回归已专项执行；最终源码另执行 TypeScript 和 Vite 构建。

本轮没有重新进行安装包通知验收、真实供应商发送或完整 Rust workspace 验收。模型层测试仍报告已有的 fixture `sequence_number` 死代码告警；前端构建仍有已有 Browserslist、浏览器兼容性与 chunk 大小提示。
