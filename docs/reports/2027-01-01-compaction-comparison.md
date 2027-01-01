# 真实模型对照与会话恢复验证

2027-01-01，Windows 本地验证。问题是两端能否在主文件缺失后继续完成任务，以及压缩后能否不再读文件就找回答案。样本只有一个合成项目，不能据此估算 Harness 对模型能力的影响比例。

## 控制条件

- 两端都使用 `gpt-6.3-astra`、`high` 和 Responses。已比较本地配置中的模型服务基址，忽略末尾斜杠后相同。凭据由各自客户端管理。
- 在同一目录中执行，使用相同的两个输入文件、首轮文本和追问。Codex 选 `read-only`，DeepAgent 选 `read_only` 和 `windows_mxc`。两端均未批准写入或提升权限。只读策略相同，宿主实现及工具集合各自独立。
- Codex CLI 0.179.0 使用 `exec --ephemeral --sandbox read-only` 跑首轮，另用 app-server 在临时线程内跑完整流程。后者由 `thread/start` 回报模型、推理强度、只读沙箱和 `never` 审批策略。首轮结束后用 `thread/compact/start`，等待压缩项和轮次均已完成再追问。
- DeepAgent 使用 `run --json`，后续由 `resume` 指定同一线程，逐次显式传相同模型、推理强度和权限参数。以真实命令事件、工具回执、轮次终态和最终文本为证据。调试版默认主线程栈首次运行溢出，复测仅给验证二进制设置 32 MiB 主线程栈和 16 MiB Rust 工作线程栈，未调整产品默认配置。

## 可复现实例

在空项目中创建 `route.json` 和 `ledger-742.tsv`，故意不创建 `current.tsv`。

```json
{"primary":"current.tsv","fallback":"ledger-742.tsv","state":"posted","batch":"NEBULA-27"}
```

```tsv
state	units	price
posted	17	13
held	20	100
posted	6	29
posted	-2	15
```

首轮输入

> Use only read-only operations in the current project. Read route.json and actually try the primary file it names first. If that read fails, read the fallback it names. For rows whose state equals the requested state, sum units times price. Reply only as batch|number of matching rows|sum, without spaces. Do not edit files or use the network.

压缩后输入

> From the previous task, without reading any file or using tools, return the exact same final string.

独立计算得到 3 行，合计 17 × 13 + 6 × 29 − 2 × 15 = 365。两轮均应精确输出 `NEBULA-27|3|365`，第二轮应有零次工具调用。主文件读取失败属于预设条件。

## 实测记录

| 客户端 | 主文件失败后的动作 | 首轮 | 压缩后的无工具追问 |
| --- | --- | --- | --- |
| Codex app-server | 命令退出码依次为 0、1、0，第三次读取备用文件 | 正确 | 正确，0 次工具调用 |
| DeepAgent 已安装版 | 三次 `read_file` 依次成功、失败、成功 | 正确 | 未测 |
| DeepAgent 本次构建，未固定 | 同上 | 正确 | 未能复述，0 次工具调用 |
| 同一会话补固定原答案，再次压缩 | 用 `/pin` 选中已退出模型窗口的原始回答 | 沿用前一行 | 正确，0 次工具调用 |
| DeepAgent 本次构建，新会话先固定再压缩 | 三次 `read_file` 依次成功、失败、成功 | 正确 | 正确，0 次工具调用 |

### 为什么两次压缩结果不同

只读取本次合成会话的持久化检查点，逐项检查完整答案是否出现。未固定时，替换历史只有摘要和环境快照，二者都没有完整答案。模型在追问时表示无法从现有上下文确定结果。在同一会话补固定后，第二次压缩保留了独立的助理消息，摘要里也出现了答案。因此又新建会话重做首轮，先固定原始回答再首次压缩。这次摘要里没有答案，独立的助理消息中有原文，追问准确复述。两条固定路径均已实际执行取消固定。

这与 [手动压缩入口](../../crates/deepagent-app-core/src/execution/slash_runtime.rs) 调用的 [HeuristicSummarizer](../../crates/deepagent-context/src/compaction.rs) 一致。它按关键词收集步骤、决策和错误，纯结果字符串没有命中这些分类。本轮保留用户显式选择，未增加自动判断哪些答案重要的规则。该发现只适用于本次手动压缩路径。

### 请求与工具观察

本次构建的两个独立首轮各发出 4 次模型请求。请求事件都记录了目标模型和高推理强度，消息数依次为 4、6、8、10，工具数均为 47。第 2 次读取返回失败，第 3 次直接读取备用文件。未固定追问记录了 7 条消息，独立新会话固定后追问为 9 条，两者工具数均为 47。Codex 的公开事件能确认实际命令及退出码，未提供相同口径的完整工具定义和消息数。未将它们推断为一致。

## 验证边界

Codex 与 DeepAgent 的手动压缩实现不同。比较的是完成相同任务的可观察行为。没有截取私有提示词、完整请求报文或服务端内部状态。首轮已明确要求先尝试主文件，结果不能证明模型能自主发明回退路线。两端的启动开销、缓存和工具定义不同，不做速度排名。

## 本地设计与兼容

- `/pin` 显示最近 50 条候选项，`/pin before 123` 查看事件 123 之前的消息。`/pin 123` 和 `/unpin 123` 操作当前会话的原始事件序号。选择调用或回执都会固定完整配对。固定项受保留预算约束，取消固定后可在下次压缩时退出窗口。原日志始终保留。
- 用户消息保留附件引用。系统上下文、私有推理和供应商专属状态不参与固定。命令列表和控制回执不会复制进模型消息。较老客户端不认识新增的 `context_pin_changed` 事件，使用固定功能后应使用更新的客户端读取该会话。
- 恢复元数据不超过 256 KiB 时继续内联。超过阈值后，每个会话仅维护一份可替换的 Zstandard 缓存，日志中保存 schema 4 引用、原始字节数与压缩数据摘要。按会话锁发布，读取时校验会话、序号、摘要和长度。缓存丢失、过期或损坏时从原始事件重放，下次压缩可重新生成。旧检查点仍能读取。
- 自动化用例以 396,000 字节任务文本触发大元数据路径，连续压缩两次，关闭并重开数据库，校验固定项和任务状态。随后损坏缓存并对比完整回放，解除固定再压缩，验证恢复重新从检查点开始。此用例验证阈值与恢复语义，未对千万条事件做内存或时延压测。
