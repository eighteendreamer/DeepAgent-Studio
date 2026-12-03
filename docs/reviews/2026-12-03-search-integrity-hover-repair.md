# H229 搜索校验与悬浮提示修复

## 范围与依据

修复 H229 的五项失败、替换原生 title 信息提示，并恢复被前置门禁挡住的后续构建验证。不修改 GPUI、模型供应商、权限、沙箱或权威会话文件格式。

查阅的本地 Codex 参考：

- `借鉴/codex/codex-rs/rollout/src/recorder.rs`：列表使用 SQLite 投影，并对返回项执行有区别的轻量 read-repair 或完整 reconciliation。
- `借鉴/codex/codex-rs/rollout/src/metadata.rs`、`state/src/runtime/backfill.rs`：批量回填与查询分开，用租约与 watermark 记录维护进度。
- `借鉴/codex/codex-rs/rollout/src/compression/blocking_reader.rs`：文件读取放在 blocking worker，取消、EOF 与失败分别处理。

采用的是查询、文件核对、索引维护分离的边界。Codex 的元数据查询不能直接替代本项目的全文索引与 Zstd CRC 校验。本轮的 `validation` 范围标记和主动校验入口属于本地设计，复用现有 EventStore、严格扫描器、会话文件锁、搜索健康状态、维护游标及事务。

## 根因与处理

| 失败 | 根因 | 处理 |
| --- | --- | --- |
| 两项未命中历史损坏检测 | 增量查询跳过干净索引，却仍以全范围完整性校验的预期测试；大小、mtime 相同也不能证明文件未损坏 | 普通查询标记 `matching_histories`；主动校验标记 `all_histories`，实际扫描当前可见范围，包含未命中的干净文件；保留 CRC 损坏和恢复 mtime 的真实故障输入 |
| 外部 SQLite 写锁 | 夹具索引已经同步，没有进入其原本要测试的写入修复路径 | 显式设为 dirty 后，继续验证真实写锁错误、及时返回、原 busy_timeout 恢复，以及不把全局数据库错误标成文件损坏 |
| 投影/隔离事务故障 | 同上，健康索引没有进入故障 trigger | 明确制造待修复状态，保留真实 SQLite trigger 与原始文件不变断言 |
| 短预算维护游标 | 没有待维护索引，测试却要求必然产生维修水位 | 明确设 dirty，继续检验预算耗尽与公平轮转，不通过正常搜索额外制造无用维护来迎合测试 |
| 原生 title | 子代理标题、错误说明、统计模型名仍使用系统 tooltip；定位按钮也透传 title | 鼠标移入使用已有 HoverInfo；键盘仍可聚焦；定位按钮保留原点击行为 |
| 开关静态断言 | 只搜父 TSX 文件的 role/aria 字面量，忽略实际子组件 | 检查父组件接线，并渲染现有 ToggleSwitch 验证 role、true/false aria-checked 与无原生 title |

## 行为与性能边界

日常搜索继续查询增量索引，只修复缺失/过期/dirty 的投影，命中记录仍从权威文件还原并校验。干净的未命中历史不在输入搜索词时全量读取。

搜索窗口增加“校验历史”按钮。主动校验当前可见范围（沿用归档、关闭项目及 scope 过滤），完整检查实际压缩帧，不依赖长度、代次或 mtime 作为完整性证明。干净文件只读校验，不删除重建其 FTS，不打开长 SQLite 写事务；发现文件与投影漂移时再复用原子重建。源文件不因校验而修改。

`complete` 仍表示该次请求没有已报告的不可用项，新增的 `validation` 明确它是命中历史核对，还是尝试全范围校验。全范围校验受现有预算限制；忙碌/损坏/超预算均通过 unavailable 显示，不能把 `all_histories` 单独当作“全范围已通过”。空查询不能返回未执行的全范围成功。大范围可能需要更大预算或后续维护，本轮不承诺五秒内完成任意大小库的完整校验。

Tauri 沿用同一 search_sessions command，增加兼容的可选 validateAll 参数；AppCore DTO 保留 v1 的已有字段，增补 validation。旧前端参数省略时仍为普通搜索。前端校验模式要求后端返回相符范围，防止普通结果冒充完整性校验。服务 facade 在 blocking worker 内克隆，扫描时不持有桌面 service mutex。

校验期间保留旧结果；结果、失败只更新仍然有效的请求。校验操作用 message 反馈；持久的部分结果提示仍保留。主动校验绕过并清理搜索缓存，不自动重复执行；普通检索不触发完整性审计。修正原 retry 归零造成的额外请求。修改搜索词后，迟到的旧校验结果和消息提示不会覆盖新搜索。

## 测试与验证

- TDD：先运行原 hover 失败；新增范围、只读索引、协议转发测试失败，再实现。H229 仍用真实 SQLite 和合成权威文件，保留同尺寸 CRC 损坏、mtime 恢复、数据库写锁、事务失败、取消与文件不变断言。
- 新增：干净索引不得重建的 SQLite trigger、手动校验未命中损坏、零预算显式 Deferred、空查询拒绝、外部追加后修复投影、可见性/归档过滤与不泄露文件错误的跨层测试。
- 浏览器夹具运行实际 SearchModal、UsageSettings、SubagentConversationPanel 与 HoverInfo，仅替换合成 API 返回；验证手动校验、成功/部分结果反馈、在途保留结果、迟到响应拒绝、无自动重试，以及真实移入提示和定位点击。截图与日志保存在忽略目录 `apps/desktop/target/search-integrity/`。
- 恢复 hover 门禁后，完整构建暴露上一轮历史分页新增 historyEpoch/setHistoryOpen 未同步到两份测试宿主，补充真实 callback 所需绑定，未放宽断言。相关 55 项通过。

最终验证结果：

- `cargo test -p deepagent-persistence --lib --offline -j 1`：261/261 通过，原五项 H229 失败清零。新增干净审计不等待数据库级写入门的测试先失败，调整只读锁边界后通过。
- AppCore 新增校验/可见性测试 1/1 通过；相关搜索 2 项、上一轮分页对照 2 项通过。未运行整个 AppCore 或全 workspace 集成测试：上一轮已确认独立 `computer_control_all_apps` 测试 crate 的夹具引用错误，本轮没有改动它。
- 完整 `pnpm build` 通过，包含 38 组共 927 项 Node 测试、TypeScript 与实际应用 Vite 打包；构建仍有既有依赖 externalization 与大 chunk 提示。
- 最终浏览器夹具通过，包括主动校验成功消息、部分结果警告、旧结果不覆盖、普通搜索缓存校验前后均有效、没有自动重复校验，以及三类悬浮提示和定位点击；pageerror 为空。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 通过，最后的只读锁修改后再次通过。
- `cargo fmt --all -- --check` 与任务 diff 检查通过。
- 未执行真实用户库的全范围校验、原生 Tauri UI 端到端、全 features clippy 或跨平台验收；所有数据故障输入及浏览器交互均为隔离合成数据，没有修改用户历史文件。
