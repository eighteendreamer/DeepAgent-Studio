# Harness P4.1 目录预算、检索排序与连续调用

2026-12-19。对照 [P4 基线](2026-12-19-harness-tools-p4.md)，沿用同一台 Windows 机器、Cargo test 构建、合成样本和三种协议。测量覆盖本地请求组装、工具发现和脚本 Agent 执行。未发起付费模型请求，无法据此推算真实账单、服务端缓存命中率或实际模型的工具选择率。

两次复测各生成 66 组请求数据。三种协议分别与基线对照，除 1,000 和 10,000 个 Skill 的 6 组请求外，其他 60 组的 Token 估算和请求字节数均保持不变。估算使用项目现有的 tianshu_mixed_script_estimate。

## 首轮输入

| 工作区 Skill 数 | 目录字符数变化 | 目录 Token 估算变化 | 首轮总 Token 估算变化 |
| --- | --- | --- | --- |
| 100 | 6,071 → 6,071 | 1,538 → 1,538 | 2,298 → 2,298 |
| 1,000 | 23,806 → 128 | 5,961 → 42 | 7,171 → 750 |
| 10,000 | 236,806 → 128 | 59,211 → 42 | 64,921 → 750 |

[目录渲染](../../crates/deepagent-skills/src/registry.rs)按 Unicode 字符计算上限，包含 available-skills 标签与目录说明，外层 system-reminder 和请求封装单独计量。模型不可调用的 Skill 先被过滤。能容纳全部 ID 时，优先保留内置项的完整目录行，其余描述按可用空间分配。过小的预算可能省略说明或整个目录块，0 仍然关闭目录。

本地设计在完整 ID 列表放不下时，只展示能完整放下的内置项及 skill_search 提示，避免按名称顺序向模型偏推一小部分工作区技能。这组样本全部是工作区 Skill，因此规模更大时首轮反而更短。代价是模型可能需要额外一次检索，才能知道技能名称和使用场景。每轮重新生成相同规则的预览。[续聊回归](../../crates/deepagent-app-core/src/skill_catalog_reminder.rs)验证分页找回并调用未展示的末尾技能。sent_count 诊断值为上次预览实际列出的 ID 数。

## 工具检索

[发现索引](../../crates/deepagent-builtins/src/discovery_index.rs)在权限与必选关键词过滤后，优先返回覆盖所有分词的候选，再按原 BM25 分数排序。部分匹配保留在后面。完整覆盖优先只对工具与 Skill 检索启用，普通记忆检索保留原排序。若查询包含未收录的词，候选仍按 BM25 排序。

P4 的歧义样本 `spreadsheet report` 在大目录中曾首选 `read_spreadsheet`，目标 `export_report` 排第三。本轮它在固定样本中排第一。万级 MCP 的首选命中从 12/13 到 13/13，万级 Skill 从 11/12 到 12/12。所有规模的负样本均未误报。题目数量有限，并且此次优化使用了这批已知样本，不能推断线上准确率。

## 连续调用

[事件存储](../../crates/deepagent-persistence/src/event_store.rs)原先每次提交工具结果都读取整段压缩会话，检查是否需要原生自定义工具或客户端工具搜索的输出格式。

本地设计在每个 Database 内仅为一个会话保留[可丢弃的调用类型索引](../../crates/deepagent-persistence/src/event_store/call_index.rs)。首次需要时从事件文件重建，后续在既有锁内跟随已提交的事件组更新。索引使用会话、文件代次和字节长度校验。其他连接写入或历史回退使旧索引失效。频繁切换会话会增加重建次数。超过 4,096 个特殊调用或遇到超过 512 字节的特殊调用 ID 时回退到按历史查找。上述阈值只限制缓存，不拒绝调用。

只保留特殊调用的 ID 和类别。工具搜索结果仍通过当前权限和注册表生成。请求参数、工具结果和权限决定不进入索引。无持久化格式、协议或数据库迁移，未减少同步落盘次数。模拟 MCP 对端不附加延迟，SQLite 使用内存库，会话事件文件仍在隔离临时目录落盘。

| 次数 | P4 总耗时 | P4.1 总耗时 | P4.1 平均每次 | 总耗时降幅 |
| --- | --- | --- | --- | --- |
| 100 | 3.560 s | 2.935 s | 29.351 ms | 17.6% |
| 500 | 23.726 s | 14.649 s | 29.298 ms | 38.3% |
| 1000 | 62.694 s | 29.108 s | 29.108 ms | 53.6% |

表内为各规模单次独立复测，不能用作生产延迟保证。另一次有并发编译负载时，1,000 次调用用时 24.141 秒。两轮均核对了结果内容、ID、顺序、对端调用数和会话完成计数。受信并行策略未改，独立复测的 8 个模拟只读调用整批中位数从串行 418.694 ms 降至并行 303.181 ms。

三协议各自编码后，万级 Skill 场景的请求体字节数由 279,814 / 279,866 / 279,783 降为 3,124 / 3,176 / 3,093，依次为 Responses、Chat Completions、Messages。固定 10 台 MCP 服务器、10,000 个工具时，首轮保持 656 Token。万级 MCP 和 Skill 检索中位数分别为 9.503 ms、12.338 ms。服务端缓存命中率未知。

## 验证记录

- 两次离线矩阵均通过。工作区测试目标通过 cargo check。受构建盘可用空间限制，工作区运行了库测试，未运行全部独立集成测试。
- cargo test --workspace --lib 覆盖 35 个库。首次 4,783 项通过、65 项忽略、4 项失败。SSH 的 Bash 用例在系统默认启动程序下失败，使用该测试支持的 DEEPAGENT_TEST_BASH 指向 Git Bash 后，SSH 全组 60 项通过。余下 3 项为 Windows 符号链接夹具创建失败，系统错误 1314。
- 单包验证中会话并发用例曾在 Database::open 遇到 SQLite 锁冲突。单独重复 3 次、会话全组重跑和工作区库测试均通过。没有修改数据库锁策略。
- 改动文件通过 rustfmt 和 git diff --check。全工作区格式检查仍有与 P4 基线相同的 17 个文件不符。

## 复现

```powershell
cargo test --offline -p deepagent-app-core --features web --lib harness_scale_tests::offline_matrix -- --ignored --exact --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web --lib p41_
cargo test --offline -p deepagent-skills -p deepagent-builtins -p deepagent-persistence --lib p41_
```
