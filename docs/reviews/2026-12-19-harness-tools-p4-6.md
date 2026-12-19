# Harness P4.6 工具发现与请求前缀

基线为 P4.4 的 `7898f2ed`。P4.5 的本机审计在基础夹具首次搜索“规划子任务”时观测到 30 个工具增至 31 个，前 17 个保持原位。P4.6 用相同的合成请求、临时数据库和 SDK 回环服务复测。

| 协议 | 加载前 | 加载后 | 原先连续相同 | 现在连续相同 |
| --- | ---: | ---: | ---: | ---: |
| Responses | 30 | 31 | 17 | 30 |
| Chat Completions | 30 | 31 | 17 | 30 |
| Messages | 30 | 31 | 17 | 30 |

统计单位为 SDK 请求中从头开始完全相同的工具定义数。新增定义仍触发 `tool_schema_changed`，全部工具的哈希正常变化。重复选择与重开数据库后 31 个工具都保持原位。未测远程缓存命中率、计费和推理质量，未精简生产参数文案。

## 根因与处理

[工具清单](../../crates/deepagent-app-core/src/tool_manifest.rs)原先按注册表名称顺序筛选全部工具。[ModelAgent](../../crates/deepagent-runtime/src/model_agent.rs)在请求前还会再排序。新回归用例在改动前首次搜索后失败，只改清单时仍失败。调整两处后，普通函数搜索按以下本地设计工作。

1. 主代理和子代理分别从自己的权限与工具注册表解析可见清单。常驻项沿用确定性顺序。新发现项追加在末尾。MCP 使用指南跟随同源首个可见工具，后续选择名称靠前的工具也不会挪走已有指南。
2. [工具选择](../../crates/deepagent-builtins/src/tool_search.rs)分别记录展示顺序和最近使用顺序。上限仍为 20 个已发现工具。重复选择只刷新最近使用顺序，超限淘汰最久未选择项。普通搜索和 Skill 依赖使用同一选择逻辑。旧的无序调用接口保留。
3. [会话恢复](../../crates/deepagent-app-core/src/chat_service.rs)从配对成功的搜索结果和已记录发现的可用 Skill 依赖恢复顺序，旧记录或结果不完整时用已有发现增量补齐。继续使用现有事件格式、作用域、审批、权限检查和工具执行路径，不新增存储。只有已排序增量的旧历史无法还原原始选择顺序。
4. Harness 使用保序的动态工具来源。原有静态、普通动态来源仍按名称和类型规范化。显式启用的原生 Responses 搜索保留自己的历史投影，命名空间内的成员继续遵循协议排序。

只有现有清单、权限和路由投影保持一致且无淘汰时，新增工具才适用完整前缀保留。权限收回、工具移除、定义变化和超过上限可改变前缀。升级后已有会话首次使用新顺序也可能使工具哈希发生一次变化。

## 离线验证

- [SDK 端到端用例](../../crates/deepagent-app-core/tests/harness_registry_run.rs)在三种协议各执行 3 轮、5 次请求。先选择规划与地图搜索，再切换模型，重复选择规划并加载地图概览，最后重建服务、重开数据库并切回原模型。每步比较完整工具数组前缀和新增名称。仅模拟搜索，未执行规划或启动子代理。
- [MCP 恢复测试](../../crates/deepagent-app-core/tests/kernel_v2_e2e/mcp_discovery_restore.rs)按实际顺序比对持久化模型快照、请求投影和原生历史中的新增定义。保留代次、逐项哈希、执行次数、回退和会话隔离检查。
- [MCP 指南测试](../../crates/deepagent-app-core/src/mcp_runtime.rs)先由 Skill 加入依赖，再从同一服务器添加字母序更早的工具。逐协议检查指南只出现一次。规模测试从逆序连续选择 20 个工具，逐步验证已有前缀。

```powershell
cargo test --offline -p deepagent-app-core --features web,runtimes --test harness_registry_run p46_
cargo test --offline -p deepagent-app-core --features web,runtimes --test mcp_kernel_e2e -- mcp_discovery_restore mcp_catalog_change
cargo test --offline -p deepagent-app-core --features web,runtimes --test kernel_v2_e2e -- approval native_search_history session_search_visibility tool_search
cargo test --offline -p deepagent-app-core --features web,runtimes --lib -- p46_ tool_manifest:: p3_guide_loads discovered_tools_are_run_local harness_scale_tests::offline_smoke run_capabilities::
cargo test --offline -p deepagent-builtins --lib tool_search::
```
