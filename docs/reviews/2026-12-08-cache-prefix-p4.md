# P4：Harness 缓存前缀诊断和稳定化

## 范围与依据

仅修改 Harness 的模型请求诊断、工具顺序和现有运行事件投影。独立无限画布不参与。

当前仓库已有的事实：

- `ToolRegistry` 使用 `BTreeMap`，普通工具清单已按名称稳定排序；`ModelAgent` 的动态工具来源仍可能返回任意 `Vec` 顺序，因此在该公共入口统一排序，observer 和 SDK 看到同一份顺序。
- `SnapshotPlan` 已把环境、日期、路径、权限和协作模式放入有版本的追加式运行快照，稳定 instructions 独立保存；本轮验证和复用该边界。
- 压缩通过 `retain_latest_snapshot` 保留最新动态状态；本轮不改变压缩/裁剪阈值。
- Responses 的 `prompt_cache_key` 已使用持久会话身份；本轮不更换 cache key。
- P1 已有物理请求 `ModelAttemptReceipt` 和 `run_events`，本轮扩展它们，不新增存储体系或网络链路。

## 诊断契约

`receipt.cache_diagnostics` 包含用户要求的五个字段：

| 字段 | 含义 |
| --- | --- |
| `stable_prefix_fingerprint` | 稳定 instructions 的 SHA-256 |
| `dynamic_suffix_fingerprint` | 动态 instructions 部分及有序历史的 SHA-256 |
| `tool_schema_hash` | 通过现有协议工厂投影的实际工具 schema 哈希 |
| `context_fingerprint` | 结合稳定规则、动态历史、工具、配置、缓存作用域及附件身份的完整指纹 |
| `first_cache_miss_reason` | 根据本地差异和供应商 usage 给出的有边界诊断 |

同时记录本地首个变化 item 的位置、配置/作用域指纹、变化分类，以及缓存计数是否实际提供。只保存哈希、数量和固定分类字符串，不保存正文、端点、凭据或完整工具输出。逐 item 的哈希最多保留 512 个，完整历史仍参与整体指纹。

原有 P1 顶层 `context_fingerprint: u64` 是 token 校准使用的请求头锚点，保留语义；嵌套的 P4 `context_fingerprint` 才包含完整有序历史，二者不混用。

新 turn 从当前 session 的既有 `run_events` 读取上一条诊断。因此每轮新建 `ModelAgent`、服务重建或数据库重开后仍能比较。不同 session 不共享诊断基线。

本地变化分类包括：首次请求、缓存作用域变化、稳定规则变化、工具 schema 变化、请求配置变化、相同请求、历史追加、历史/动态内容改写。相同用户文本按消息位置保留，不能按文本去重。

## 解释能力的边界

`first_changed_item` 是本地语义历史位置，不是供应商 cache miss 的 token 位置。供应商通常只提供缓存命中计数，不提供缓存淘汰、后端路由或实际首个 miss 位置。

- 没有缓存计数字段：`cache_usage_unavailable`，不能记成测得的 0% 命中。
- 本地前缀没变但仍有 miss：`provider_cache_state_unknown`。
- 本地有配置/前缀变化：`local_request_changed_provider_boundary_unknown`，具体本地变化在 `local_change_reason`。
- 全部 prompt 都报告命中：`no_reported_miss`。

连续对话新增的尾部本就可能不命中。缓存按块计量、写入时机和上游状态也会影响比例，不能要求每轮单调上升，或仅凭累计比例缓慢上升断定本地有 bug。累计比例使用 `sum(hit_tokens) / sum(prompt_tokens)`，不平均每轮百分比；缺失缓存计数的请求不冒充可测量样本。

## 可复跑的真实对话入口

```powershell
node scripts/cargo-native.cjs run -p deepagent-app-core --example cache_prefix_p4 --features keychain,web --offline -- --execute --groups=2 --turns=8
```

未带 `--execute` 时只检查配置，不发模型请求。默认使用数据库当前选中的 Harness 模型；可同时传入 `--provider=... --model=...`，仅改变隔离数据库副本。

验收先只读复制真实数据库，凭据通过只读 Keychain/现有加密 SecretStore 获取；工作目录、数据目录和历史写入位于临时目录。每轮重建 ChatService 并重开数据库，连续同一 session；重复提问验证历史恢复。只输出数值、哈希和答案是否匹配的布尔值，不输出回复正文或密钥。

## 验证记录

### 真实对话（2026-12-08）

使用数据库当前选中的 `gpt-6.1-sol / chat_completions`，两批、每批两组，分别每组 8 轮和 10 轮，共 **36 次真实请求**。全部通过 ChatService 生产组装、SDK HTTP 与流解析；每轮重建服务并重开数据库，36 次历史答案检查全部正确，无重试或请求失败。

| 批次/组 | 轮数 | 有缓存计数的请求加权命中率 | 全部输入的命中率下界 | 缺少缓存计数 |
| --- | ---: | ---: | ---: | ---: |
| 第一批/1 | 8 | 98.16% | 86.05% | 1 |
| 第一批/2 | 8 | 97.94% | 73.58% | 2 |
| 第二批/1 | 10 | 98.00% | 78.59% | 2 |
| 第二批/2 | 10 | 98.21% | 78.76% | 2 |

29 次提供缓存计数的请求，总加权命中率 **98.09%**，单次 **97.24%–98.86%**。每组第二轮已约 98.35%–98.37%，没有出现可测命中率多轮仍低的现象；新增未缓存尾部使比例小幅波动，报告的命中 token 数按约 128 token 台阶增长。

每组稳定 instructions 哈希、工具 schema 哈希、会话作用域哈希都只有一个值；后续所有请求都为 `history_appended`。四组不同临时目录、不同 session 中稳定 instructions 和工具 schema 的哈希也一致，缓存作用域则按预期有四个不同值。首次 HTTP body chunk 耗时 2,379–13,398 ms。

**发现的实际指标缺口**：7 次返回了总 prompt usage，但没有缓存命中计数，包括每组首轮，以及三组的第 5 轮。本地稳定规则、工具 schema、缓存作用域及历史前缀都未改变。无法据此判断是零命中、上游遗漏字段还是后端缓存状态变化，明确保留 unknown。若 UI 把缺席当零，总累计率就会缓慢上升甚至回落，而已提供计数的单次命中率始终很高。

[逐轮脱敏指标](2026-12-08-cache-prefix-p4-live.json) 包含五个诊断字段、首个变化历史 item、字节数、耗时和分组统计，不含正文/凭据/真实 endpoint。

第二批最终命令：

```powershell
target/debug/examples/cache_prefix_p4.exe --execute --groups=2 --turns=10
```

### 自动化与构建

- `cargo fmt --all -- --check`：通过。
- `cargo check -p deepagent-app-core --example cache_prefix_p4 --features keychain,web --offline`：通过。
- `cargo build -p deepagent-app-core --example cache_prefix_p4 --features keychain,web --offline`：通过。
- models 全量：261 通过；persistence 全量：262 通过。
- runtime 全量：531 通过、1 失败、3 原忽略；动态工具排序的 observer 测试已更新并通过。剩余失败是既有 `h296_selected_partial_metadata_reaches_wire_budget_and_next_step` 写死 128K，而 HEAD 的 capability 默认已为 1M，本轮未更改容量规则或该断言。
- AppCore `p4_`：10 通过，其中新增缓存前缀回归 1 项，其余为既有 Git P4 测试。
- AppCore `runtime_snapshot::`：10 通过，包括三协议真实 SDK HTTP 的稳定规则、模式变化、压缩及冷恢复；该目录原有测试使用旧 `HttpTransport::stream`，本轮将其迁至现有 loopback SDK fixture。
- AppCore `system_context::`：13 通过、1 原忽略。
- AppCore `context_runtime::`：62 通过、2 失败、7 原忽略。失败的 `native_prune_changes_wire_and_survives_database_reopen` 与 `production_prune_revokes_mutations_and_cold_resume_does_not_inherit_read_authority` 仍断言旧结果文本完全消失，与当前有界表面保留 head/tail 的路径不一致；本轮没有改动这些裁剪实现或放宽其断言，不能宣称完整上下文验收通过。

首次 AppCore lib-test 编译遇到 LLVM 内存不足；重试仅用命令行 `--config 'profile.test.package.deepagent-app-core.debug=0' -j 1` 降低调试信息和并行度后通过编译。真实验收入口采用仓库现有验收约定的 16 MiB 线程栈，避免大型未优化 ChatService future 在 Windows 默认主线程栈溢出。两者都是验收运行措施，没有修改应用运行/权限/超时配置。

严格 Clippy 已通过以下命令（第三方 vendor 仍有自身 warning，不属于本轮改动）：

```powershell
node scripts/cargo-native.cjs clippy -p deepagent-models -p deepagent-runtime -p deepagent-persistence -p deepagent-app-core --lib --features deepagent-app-core/keychain,deepagent-app-core/web --offline -j 1 -- -D warnings
```

### Workspace 扩大回归

```powershell
node scripts/cargo-native.cjs test --workspace --lib --offline --no-fail-fast -j 1 --config 'profile.test.package.deepagent-app-core.debug=0'
```

35 个主测试目标全部执行结束，按各主目标最终 summary 统计（排除测试内部子进程自己的 summary）：**4,580 通过、74 失败、64 原忽略**。失败目标如下：

| crate | 通过 | 失败 | 忽略 |
| --- | ---: | ---: | ---: |
| deepagent-app-core | 1,754 | 69 | 52 |
| deepagent-builtins | 383 | 3 | 3 |
| deepagent-runtime | 531 | 1 | 3 |
| deepagent-ssh | 59 | 1 | 0 |

AppCore 的多个失败明确返回 `SDK HTTP runtime is unavailable; custom legacy HTTP clients require explicit with_sdk_runtime configuration`，说明相应旧测试 transport 尚未迁移；还包含上述裁剪断言、会话/调度/子代理等失败，未逐项完成根因定位，不一概归为环境问题。builtins 三项失败涉及 Windows 符号链接创建权限（系统错误 1314）；runtime 为上述旧容量断言；SSH 为真实 shell 的 dependency lookup 失败。本轮没有为了消除这些失败修改生产规则或无关断言，**完整仓库验收仍未通过**。

前端 UI 和真实 Tauri 窗口交互未改、未验收。本次真实对话覆盖的是桌面共用的后端对话接口，不冒充窗口交互验收。
