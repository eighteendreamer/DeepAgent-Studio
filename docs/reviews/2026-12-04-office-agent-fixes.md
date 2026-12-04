# Office Agent 开关与表格读取修复

## 行为

绑定 PluginService 的宿主在 Office Agent 禁用／缺失时不注册 `office_read`、`office_docx_create`、`office_xlsx_create`。已经创建的工具引用在每次实际读取／写入前，仍复查现有插件启用状态；重新启用后可恢复调用。未绑定插件管理服务的无头宿主保留显式 `with_office` 行为。已获准并开始执行的文件操作不做强制中途撤销。

开关状态来自现有 PluginService，工具仅按现有 access revision 缓存准入结果，不新增后台探测、模型循环或插件准备流程。读取、生成及发生 revision 变化后的状态查询进入阻塞池，原工具权限与风险声明保持不变。

Excel 模型读取与 UI 预览限额分离。`office_read` 保留原 `path` 参数及 `path/text` 返回字段，新增可选 `sheet`、`offset`、`limit`，以及顶层 `truncated/message` 和每表范围信息：

- `sheet`：精确表名，省略时读取各表的有界页面。
- `offset`：相对该表已使用区域的零起始行偏移，默认 0。
- `limit`：每表最大返回行数，默认 200，范围 1–1000。
- `sheets[].range_start_row`：已使用区域在 Excel 中的一起始行号。
- `total_rows`、`returned_rows`、`next_offset`、`truncated`：总使用行数、当前页行数、下一页及完整性。

文本总预算为 1 MiB；达到预算时在行边界停止并返回续读位置，不切断 UTF-8 或悄悄丢弃行。无法容纳单行或后续表的页面会明确报错，要求选择单表／缩小范围。文件大小继续沿用预览的 64 MiB 上限。空页、无效表名及非法页大小均有明确处理。

例如 205 行表：默认返回 200 行、`truncated=true`、`next_offset=200`；再次读取同表的 `offset=200` 返回最后 5 行、`truncated=false`。工具描述要求读完全部页后再对全表下结论。旧的 OfficeService 字符串读取入口在部分数据后追加截断提示；PDF／不支持格式的降级原因也保留。

OfficeBackend 新增带默认实现的分页方法，旧适配器可以继续编译、使用原 path-only 调用；若不支持分页，会明确拒绝分页参数，不会静默忽略。

## 验证

TDD 先在现有实现上得到两项失败：禁用后仍暴露办公工具、部分文本没有截断提示。

修复后综合集成验证覆盖：三个工具启停与实际拒绝执行、重新启用、真实 Word／Excel 读写、205 行的 200＋5 分页、非法页参数／表名、超过 1 MiB 的中文宽行数据续读，以及 PDF 文本降级。UI 预览链路继续使用原文件与 DTO，未增加 Tauri command 或前端接口。

原始验收记录保留于 [Office Agent 实际能力验收](2026-12-04-office-agent-acceptance.md)。

已运行并通过：

- `cargo test -p deepagent-app-core --test office_agent_acceptance --features runtimes --offline -j 1`：2 项综合集成。
- `cargo test -p deepagent-app-core --lib office --features runtimes --offline -j 1`：14 项通过、1 项既有真实安装测试忽略，含旧工具引用的撤销与恢复、无插件服务宿主的文档生成兼容。
- 同一新版单元测试产物的 `file_preview_service` 13 项及 `tool_manifest::` 6 项过滤回归通过；这些过滤与上项存在覆盖交集，不合计成独立用例总数。
- `check-office-agent.browser.cjs`：真实生成 Word／Excel 的生产预览组件回归通过，双表切换正常，页面错误为空。IPC／asset 传输为测试替身。
- `cargo fmt --all -- --check`、暂存 diff 空白检查通过。
- `cargo test -p deepagent-builtins --lib office_tools --offline -j 1`：3 项通过。

全仓离线命令已启动；编译链接了大量无关目标后，考虑到已知旧测试仍无法编译，主动停止继续构建，再用 `cargo test -p deepagent-app-core --test computer_control_all_apps --features runtimes --offline -j 1` 单独复现。结果仍为 9 项既有编译错误（`use super`、`Fixture`、`CountingGate` 等），故不宣称全仓通过；该测试文件没有在本轮修改。

Tauri `cargo build --lib --offline -j 1` 通过（9 分 21 秒），其间应用保持运行。只读确认无未结束 run 和 CLI 管理占用后，短暂停止指定 Tauri 进程，`cargo build --bin deepagent-desktop --offline -j 1` 通过（58.97 秒），恢复普通启动。没有新增前端或 Tauri 命令契约，本轮未重复前端完整打包，也未调用付费模型。
