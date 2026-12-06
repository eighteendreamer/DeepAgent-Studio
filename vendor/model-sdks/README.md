# 模型 SDK 受控源码依赖

这些是第三方 SDK 的 **runtime 源码快照**，不是 DeepAgent 的第二套协议客户端。
正式依赖不再指向被忽略的 `借鉴/` 目录。原始 MIT 许可证及版权保留在各目录。
未复制上游示例、测试和非当前 SDK 的云厂商子包；依赖按普通 library 构建，测试在
DeepAgent 的 SDK HTTP 边界执行。不要把此目录加入应用 workspace 或整仓格式化。

| SDK | 来源 | 锁定 commit | 版本 |
| --- | --- | --- | --- |
| async-openai / macros | https://github.com/64bit/async-openai | `e4daebb3ef3f4b89df9fbab5fb319bff077dcfce` | 0.43.0 / 0.3.0 |
| anthropic-sdk-rs | https://github.com/Haleclipse/anthropic-sdk-rs | `16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7` | 0.74.0 |

两者都是社区 SDK。snapshot 使用锁定的上游源码；变化按下表登记，并生成
`patches/*.patch`，避免从数万行第三方代码中猜本地修改。

| 本地变化 | P0 缺口 | 测试/删除条件 |
| --- | --- | --- |
| O Chat delta 的 `reasoning_content`（已有 6 行扩展） | E1，上游类型丢失已有 reasoning 展示 | P0 HTTP reasoning 探针；P3 统一有限扩展类型后移出此 fork，或上游支持后删除 |
| O stream unbounded queue 改为 16 项有界 queue，保留 drop 监听 | E2，消费者慢时缺少背压 | P1 取消/空闲关闭测试；原生上游支持后删除。事件与错误均 await send，不吞发送 future |
| O 解码错误不存储/记录响应原文 | E2，SDK 自己会输出正文 | malformed/secret 回归；上游提供安全诊断后删除 |
| O 5xx 也优先按 SDK WrappedError 解码，无 JSON 时只保留安全通用原因 | E3，原 SDK 把 5xx JSON 全文塞进 message，丢 code/type | P0 5xx 回归已更新为保留 code；上游修复后删除 |
| A HttpMiddleware 新增默认恒等 `map_response(Response)`，SDK 发送后、错误/流解码前调用 | E2，原 hook 只有共享引用，无法给 chunked 错误体加字节限额 | P1 三协议 chunked 错误体限额测试；上游提供 owned response hook 后删除。hook 不解析/修改 SSE |
| 两个根 workspace 仅列实际携带的 runtime packages；移除未携带的显式test/example target声明 | 打包边界 | 不涉及协议；升级时重新生成 |

应用只通过原生 `Responses::create_stream`、`Chat::create_stream`、
`Messages::create_stream` 调用。应用 middleware 只做 pool/预算、字节限额及安全元数据；
SDK 序列化、SSE 拆帧、类型解析保持唯一。SDK 本地变化不可扩大成供应商名/模型名特判。

可复核原始 commit 并重新生成变更清单：

```powershell
python vendor/model-sdks/audit-sources.py --openai-source <上游Git检出目录> --anthropic-source <上游Git检出目录>
```

脚本用 `git archive <固定SHA>` 比对本目录所有携带的源码、manifest、README 和许可证，
不会写入参考检出。P1 初次核对 O 269 个文件、A 87 个文件；SDK 内部 Rust 变化分别在
3 个文件和 2 个文件，另有 workspace manifest 的打包调整。

升级 SDK 时：先用相同 HTTP 夹具复现缺口 → 比较上游支持 → 删除已覆盖的本地变化 →
重新审查许可证、commit、差异和请求次数。不可自动跟随 main、未经测试覆盖本地改动。
