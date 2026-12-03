# 数据查询与历史渲染性能优化验收

日期：2026-12-03。范围：Tauri 桌面端共享查询边界、设置数据读取、会话侧栏、历史对话投影及模型列表。没有修改 GPUI、权限策略或 MCP 探活策略。

后续进展见 [归档、统计与历史查询第二批](2026-12-03-archive-usage-history-performance.md)：归档窗口化、用量流式聚合、历史收据批量回显，以及桌面完整历史分页仍需处理的边界。

## 参考与方法

查阅 [KeyNest](https://github.com/eighteendreamer/KeyNest) 的 `c3fab1d22e1406f90c70c2924e8867401b1a62a8`，包括 `docs/architecture.md`、`src-tauri/src/domain/search.rs`、`src-tauri/src/application/vault.rs`、`src-tauri/tests/search.rs`、`scripts/test-desktop.mjs`。参考点是有界查询、明确的数据更新边界、万条合成数据基准、自动化交互验收。密码库的解锁期索引不能直接作为聊天事件缓存使用，本轮继续以既有数据库、事件账本和前端 store 为唯一数据来源。

采用测试先行：先复现历史 turn 身份全部重建、并发读取重复 IPC、缺少有界快照查询，再修改实现。真实页面自动化另外复现了模型列表从底部筛选时，旧 viewport 覆盖新筛选位置的问题，修复后重跑完整路径。

## 根因与修改

| 路径 | 原因 | 本轮处理 |
| --- | --- | --- |
| 设置及模型数据 | 同步数据库、凭据读取处于同步 Tauri command 或异步 worker 内 | `get_settings`、`harness_providers_list`、`harness_models_list`、`harness_active_models` 复用既有 `run_blocking` |
| 多组件读取相同数据 | 主 API 与 harness 各自调用 IPC，并发请求重复工作 | 统一 `queryDispatcher.ts`，只合并白名单内、参数相同的在途读取；完成或失败即释放，不保留已完成响应 |
| 修改后的刷新 | 简单复用在途 Promise 可能让修改后刷新继续加入旧读取 | 非白名单操作前后清除共享表；旧请求完成时只清理自己的表项，不移除后续请求 |
| 会话侧栏 | 普通、置顶、项目、自定义分区直接挂载全部会话；分区反复过滤全部会话 | 复用 `VirtualList`、共享外层滚动容器；大组仅挂载可见行；分区归组单次遍历 |
| 历史对话流式更新 | `groupTurns` 每次创建全部历史 Turn，抵消已有行 memo | 按不可变 block 身份复用未变 Turn，WeakMap 随历史释放；补齐有 ID 消息在前插历史时的 block 复用 |
| 模型列表筛选 | 新筛选 position 尚未同步时，旧 viewport 的 clamp 回写覆盖回顶 | viewport 带所属 position，切换时先使用新 position；实测从底部筛选、清空、切换服务商 |
| 恢复上下文快照 | 为读取一条 `context_usage`，先列全部 run，再反序列化最新 run 的全部事件 | 单条 SQL 获取最新 run 的最新指定类型事件，`LIMIT 1`；保持不回退旧 run、rewind/edit 校验及原解码语义 |

数据库新增 V30 索引 `idx_run_events_run_type_seq(run_id,event_type,sequence DESC)`，不改事件内容、顺序或 replay 契约。首次启动需要建索引，耗时取决于已有事件量；索引会增加少量存储及事件写入维护开销。

查询合并不包括命令执行、模型调用、下载、审批和环境探测。没有新增实时轮询、常驻数据副本或过期时间缓存。进行中的读取仍返回其原结果；本轮不新增全局取消或结果版本系统。

## 实测结果

### 生产组件：修改前后五轮

脚本：`apps/desktop/scripts/check-query-rendering.browser.cjs`。真实 React 组件、生产打包、Edge headless、1440×1000、合成数据，分别测五轮。修改前组件固定读取 Git `f2abc65b`；其余依赖使用当前工作树。绘制耗时为浏览器内状态更新起点至双 rAF；不含数据库、原生 IPC、模型响应时间。P95 使用 nearest rank，五轮样本的 P95 等于最大值，只能作为本机观察值。

| 场景 | 规模 | 修改前 P50 / P95 | 修改后 P50 / P95 | 挂载数量 |
| --- | --- | --- | --- | --- |
| 会话侧栏绘制 | 1,000 会话 | 878.9 / 982.4ms | 36.1 / 111.8ms | 1,000 → 29 行；DOM 14,057 → 494 |
| 会话侧栏绘制 | 10,000 会话 | 未采样 | 51.6 / 53.9ms | 29 行，DOM 494 |
| 历史对话绘制 | 1,000 轮 | 57.4 / 81.5ms | 60.5 / 76.6ms | 修改前后均 10 轮，DOM 232 |
| 历史对话绘制 | 10,000 轮 / 20,000 消息 | 未采样 | 74.6 / 82.7ms | 10 轮，滚至末尾仍 10 轮 |
| 模型筛选 | 1,000 模型 | 24.88 / 31.38ms | 24.41 / 165.79ms | 17 行；存在一次长尾，未宣称所有场景都更快 |
| 模型筛选 | 10,000 模型 | 未采样 | 24.92 / 28.55ms | 17 行，DOM 287 |

历史首屏原本已有虚拟化，千轮首屏没有明显提速。本轮历史优化主要是流式更新时保留未变 Turn 的身份：10,000 消息更新末条回答，前 4,999 轮对象全部复用、旧投影保持不变，避免这些行因对象重建重新渲染。

自动化还验证滚至最后一条、选中会话、项目及自定义分组展开/折叠、离屏组不挂载尾部、滚动后焦点保留。修改后全程仍观察到 55–106ms 的长任务，不能表述为所有交互零阻塞或瞬时响应。

产物：`apps/desktop/target/query-rendering/before-production/results.json`、`after-production/results.json` 及同目录截图；均为本地忽略产物。

### 完整应用设置与主要工作台导航

运行现有 `check-ui-responsiveness.browser.cjs` 的生产模式，17 类设置各冷/热切换一次，三组各 10,000 个模型，模拟模型列表读取延迟 120ms，合计 65 个动作。覆盖服务商切换、弹框开关、列表底部筛选/重置、模型启用/编辑、已访问页面保留、隐藏弹框读取约束；无 pageerror。

| 动作 | 样本 | P50 | P95 |
| --- | --- | --- | --- |
| 设置首次打开 | 17 | 354.4ms | 374.3ms |
| 设置热切换 | 17 | 69.0ms | 91.8ms |
| 服务商切换 | 8 | 19.9ms | 29.3ms |
| 模型操作 | 5 | 19.4ms | 25.6ms |

这是完整前端与模拟桥接的验收，不是实际安装环境的 Tauri/WebView2 或真实数据库端到端基准。没有以用户设置、凭据或远程服务作为测试输入。结果：`apps/desktop/target/ui-responsiveness/query-optimized-final/measurements-1x.json`。

### SQLite 有界快照读取

真实内存 SQLite、10,000 条约 2KB delta、序列化总量 21,845,917 字节，100 次定向读取。两次测试输出中，全事件读取及解码分别约 414.060ms、576.698ms；定向读取 P50 分别 0.052ms、0.073ms，P95 分别 0.200ms、0.389ms。这里比较的是原快照恢复路径必须做的全量工作与新路径，并不代表全部聊天历史已经分页。

测试断言 SQL 使用新增索引、只读取指定类型、选择最新 sequence、最新 run 无快照不回退旧 run、缺失会话返回空、保留原非法 JSON 解码语义；不把机器相关毫秒数作为脆弱硬断言。

最终单独复跑两个快照测试再次通过：全量 113.917ms，定向读取 P50 0.025ms / P95 0.036ms。该次系统负载已降低，与早期运行的差异说明时间值依赖运行环境；根因修复的依据仍是查询计划、有界返回和语义断言。日志：`apps/desktop/target/query-snapshot-verified.log`。

## 验证与边界

- 相关前端测试 100/100 通过；最终查询/虚拟列表聚焦检查 9/9 通过。新增 `test:data-query` 已接入标准 `build` 命令。
- TypeScript `tsc --noEmit`、Vite 生产打包通过；Vite 仍提示部分 chunk 超过 500KB，没有在本轮无依据拆包。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml -j 1 --offline` 通过，覆盖实际 Tauri command 及受影响 AppCore/Persistence 链路。
- `cargo fmt --all -- --check` 通过。独立 Tauri 根目录另跑 `rustfmt --edition 2021 --config skip_children=true --check apps/desktop/src-tauri/src/lib.rs`，报告电脑控制相关既有代码的格式差异；已核对 HEAD 存在相同内容，未为本轮性能改动格式化无关区域。
- Persistence crate 测试首次完整执行为 236 通过、5 失败，两个新增快照测试通过。在独立 baseline 源码 `f2abc65b` 上串行复核 H229 组，同样 5 项失败、17 项通过，确定不是本轮引入。失败涉及既有外部 SQLite writer、校验和、维护游标等路径。
- AppCore 单测未完成：先遇内存不足，单 job 重试后遇缺失 rmeta/fingerprint 路径。中途快照复跑也因构建产物路径缺失退出；最终单独执行 `cargo test -p deepagent-persistence --offline -j 1 --lib snapshot_query_tests -- --nocapture` 已通过 2/2，但不能报告 native 单测全部绿色。未执行清理用户 target 或结束用户进程。
- 补跑 `cargo test --workspace --offline -j 1`，约 34 分钟仍处于测试可执行文件编译/链接阶段，主动停止本次自有验证进程，未得到 workspace 测试执行结果。此次 AppCore 等生产库已编译通过；不能将编译进度计作测试通过。日志：`apps/desktop/target/query-workspace-tests.log`。
- `pnpm build` 在既有 `test:hover-info` 两项失败处停止（原生 title/开关结构契约）；本轮没有修改对应组件。随后单独运行 TypeScript 和 Vite 以验证生产构建，不将它们替代为完整门禁通过。
- 真机 Tauri/WebView2 的数据库到最终绘制全链路、跨平台，以及真实大数据库首次索引迁移耗时尚未验收。

## 全系统审计范围与后续优先级

本轮完成共用查询入口和有测量依据的热点，不把局部结果表述为全系统查询已经全部优化。

| 模块 | 当前结论 | 后续需验证内容 |
| --- | --- | --- |
| 设置/模型/页面保留 | 已跑完整前端自动化，核心 DB/凭据读取 offload | 原生 IPC、真实数据库冷启动及主线程 trace |
| 会话侧栏 | 万条窗口化、分组和选择通过 | 大量项目/分组、会话摘要查询与文件系统检查成本 |
| 历史内容渲染 | 万轮窗口化；尾部更新保留历史身份 | 富 Markdown、长表格/图表/附件的真实负载 |
| 会话详情加载 | 快照恢复改为索引定向读取 | 完整 transcript 读取、映射及 IPC 仍按会话加载，需要另做端到端大历史基准后决定游标分页 |
| 归档与使用统计 | 本轮没有数据证明可做同等结论 | 归档全量列表、usage 聚合及冷启动读放大 |
| MCP 状态 | 保持既有持久化/手动刷新策略 | 不添加实时探活和加载时环境扫描 |

后续应优先补原生端到端基准，再决定会话摘要/历史分页和统计查询计划；避免为了追求“瞬时”叠加第二套缓存或改变事件账本与权限边界。

## 可复现命令

在 `apps/desktop` 使用可运行的 Node/pnpm：

```powershell
pnpm test:data-query
node --test scripts/check-virtual-list.test.cjs scripts/check-history-preload.test.cjs scripts/check-chat-responsiveness.test.cjs
$env:TERMINAL_PLAYWRIGHT = '<本机 playwright 包绝对路径>'
$env:QUERY_PERF_SAMPLES = '5'
node scripts/check-query-rendering.browser.cjs --production --baseline
node scripts/check-query-rendering.browser.cjs --production
$env:UI_AUDIT_PLAYWRIGHT = $env:TERMINAL_PLAYWRIGHT
$env:UI_AUDIT_RATES = '1'
$env:UI_AUDIT_MODEL_COUNT = '10000'
node scripts/check-ui-responsiveness.browser.cjs --production --label=query-optimized-final
```

在仓库根目录：

```powershell
cargo fmt --all -- --check
cargo test -p deepagent-persistence --offline -j 1 --lib snapshot_query_tests -- --nocapture
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml -j 1 --offline
```
