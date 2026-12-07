# P4 取消与非终态用量验收

范围：基于 `06ec6df0`，继续处理侧边调用、子代理生命周期夹具以及 SDK 已解码用量的领域投影。
保留原有工作区改动；不修改画布、真实供应商配置、凭据、权限或沙箱规则。

## 已复现的生产缺口

SDK 的 Responses 生命周期对象具有可选 usage，但原应用只在 completed/incomplete/failed
分支读取它。in_progress 已报告 usage、随后取消时，观察器没有快照，已报告用量会漏记。

先新增真实本机 HTTP 红测：发送 SDK 原生 response.in_progress + usage，保持连接不结束，
随后取消。测试有截止机制，原实现约 0.28 秒失败：
`SDK-decoded progress usage must survive cancellation`。红测不是只手调累计器。

修复仅在 `deepagent-models/src/stream.rs`：created/in_progress/queued 与终态复用
`observe_usage`，消费 SDK 已解码类型。继续使用原计数校验、原始 usage 脱敏及既有观察器；
保留最新快照而不相加，字段缺省不清空前一快照，不新增解析器或计费机制。

新增 HTTP 回归还验证：三类生命周期事件中的重复快照、最终 usage 缺省仍保留快照、
非法缓存计数继续拒绝、取消没有伪造完成事件。

## 生命周期夹具迁移

- 子代理 PendingChild 复用现有 SDK 等待响应头 executor，通知从真正的 SDK 请求入口发出。
  Resume 夹具生成完整 sequenced Responses 事件，并在 SDK HTTP 边界记录请求。
  旧 stream 直接 panic，删除旧取消流实现，不能通过旧发送器兜底。
- 侧边调用原夹具在 completed 以后再等待/报错，还追加第二个终态。
  SDK 路径会在有效终态结束，不能用这个时序测试生成中的取消或重复用量。
  现改为显式 in_progress usage 快照后保持流、连接错误或单一合法终态。
  重复快照使用不同 sequence，保留真实预算、账单、脱敏、单终态断言。
- SDK SSE 解码运行在自身 spawned task，经有界通道交给调用方。
  HTTP body 被读取不等于应用观察器已消费 usage。取消/丢弃测试先驱动已入队事件，
  再取消或 drop；不以固定 sleep 掩盖竞争。依据本地 SDK `src/client.rs` 的 channel/spawn。
- 两项“完全没有运行时事件”的旧断言与现有 VerificationStarted 合约冲突。
  改为明确只有 adversarial VerificationStarted，没有成功费用通知或额外运行终态；
  不删除账单失败、未派发及账单记录缺省的检查。

## 构建及资源

默认调试信息的 AppCore lib test 在内存高峰 Allocation failed，退出码 0xc0000409。
失败日志保留，不视为用例执行失败或通过。没有关闭用户程序或修改系统页面文件。

随后仅通过命令行覆盖 `--config profile.test.package.deepagent-app-core.debug=0`，
使用 `--features runtimes,keychain,web --lib --no-run --message-format=json -j 1` 构建。
这是本轮测试调试符号的临时设置，不写入 Cargo.toml，不改变产品功能、权限或优化级别。
全部构建/临时/日志目录在 D 盘，重型编译串行。

## 验证结果

- 模型库与 5 个流/SDK 目标：325 项通过。包含模型库 279 项和首个取消 usage 回归。
- 补完后 Responses HTTP 目标：23 项通过（前面的 21 项重叠，不重复累加）。
- 上述模型回归按唯一用例口径为 327 项通过。
- `cargo clippy -p deepagent-models --all-targets --features http --offline --target
  x86_64-pc-windows-msvc -j 1 -- -D warnings`：通过，依赖自身仍有既有 warnings。
- `cargo check --workspace --offline --target x86_64-pc-windows-msvc -j 1`：通过。
- 运行时 Chat / Messages / Responses SDK 三个集成目标：14 项全部通过。

AppCore 首轮新 SDK 夹具执行的 12 项中，子代理 5 项通过；侧边调用暴露三个明确断言失败。
更新事件合约和显式取消同步后，丢弃 future 用例又重现同一队列竞争；
原失败及后续修正均保留，不将一次偶然通过当作最终验收。

最终带 runtimes/keychain/web 的新 AppCore 测试程序：15 个选定用例全部通过，
其中 7 项侧边调用、8 项子代理，覆盖原三个超时点。显式取消与丢弃 future 各额外重复
20 次，共 55 次执行全部通过，没有超时；每次仍检查唯一账单、脱敏和单终态。
这些是重复稳定性执行，不算 55 个不同用例。

扩大检查同一 `subagent_runner::tests` 分组的 22 个非忽略用例：18 通过、4 失败、0 超时。
另两项原忽略用例未执行，不计入通过。失败为：

- `audit_dag_child_rebinds_file_tools_to_assigned_worktree`
- `audit_dag_read_only_child_cannot_write_to_the_shared_project`
- `audit_read_only_subagent_rejects_tools_hidden_by_its_profile`
- `unrestricted_subagent_keeps_declared_write_tool`

这些使用其他尚未迁移的自定义传输夹具，其中只读子代理用例明确报
`SDK HTTP runtime is unavailable`；保留失败，不放宽工具/工作区权限。
上述分组与选定 15 项有重叠，不合并为新的 Workspace 总数。

修改文件 rustfmt（lib 模块仅检查本文件，skip_children=true）与 diff 检查通过。

## 边界与剩余验收

本轮没有重跑整个 Workspace 的全部测试、付费远程 API 或桌面 UI。
没有修改桥接/前端契约，前轮桌面证据不冒充本轮新后端的桌面验证。
CLI、运行时、计费等其他旧夹具仍需迁移；整仓格式和 AppCore 全量 lint 的既有阻塞未处理。
本轮专项通过不能替代完整验收。

本机证据目录：`D:/DeepAgent-TestTemp/sdk-p4-lifecycle/`。
保留 progress-red、models-green、responses-final、appcore 各次构建/测试及 checks 日志；
不提交本机日志、响应内容或用户数据库。
