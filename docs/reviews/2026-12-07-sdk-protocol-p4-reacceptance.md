# P4 失败与未完成目标复验

基于 `ce57d35d` 后的当前工作区继续验收。保留已有未提交改动，未修改画布业务、
供应商配置、真实凭据、权限或沙箱。范围是测试配置、SDK 测试夹具与失败定位，
不是 P5/P6 生产代码清理；不能称为完整验收通过。

## 本轮修正与验证

1. Office 默认功能集没有 `runtimes`，注册工具的生产分支按该功能编译。
   Tauri 实际启用了 runtimes。保持生产逻辑不变，使用
   `cargo test -p deepagent-app-core --test office_agent_acceptance --features runtimes
   --offline --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1`，2/2 通过。
   覆盖文档读写、表格分页/截断信息、禁用插件后的工具边界。
   Cargo 测试目标现声明 `required-features = ["runtimes"]`；不带该功能显式选目标时，
   Cargo 会明确要求开启功能，没有删除测试或默认放行 Office。
2. 上下文库两项摘要恢复失败来自 `PtlThenOkTransport` 仅实现旧 stream。
   复用现有 SDK HTTP executor 夹具，第一请求返回真实 HTTP 413 JSON 错误，
   后续返回既有合成 SSE；SDK 负责请求编码、HTTP 错误及流解析。
   旧 stream 改为 panic，确保不会回退。摘要内容、历史截断、自定义指令保留及用量断言不变。
   `cargo test -p deepagent-context --lib --offline --target x86_64-pc-windows-msvc -j 1
   -- --test-threads=2`：72/72 通过。
   新增的 dev-dependencies 均使用仓库已锁定的 SDK/HTTP/futures 版本，未更新供应商 SDK。
3. 插件组件快照漏了当前已经打包的 computer-control、subagent-manager、utilities。
   按各自真实 manifest 补齐 skills/MCP/hooks/commands/apps/output_styles 的精确断言，
   渲染列表另检查 utilities，不只把总数改大。
   与探针目标一起开启 runtimes 回归，插件快照 4/4 通过。
4. 外部运行时探针在服务重启后重新验证是当前明确的设计，已有
   `environment_probe_cache_rechecks_external_versions_once_after_service_restart` 验证。
   旧失败用例要求外部启动器跨服务重启复用磁盘失败缓存，与此冲突。
   改为验证暖失败只探测一次、重启再验证、启动器配置改变后新服务可恢复；不改生产缓存策略。
   新断言与原探针超时隔离用例共 2/2 通过。

## 超时目标的实际情况

复用上一轮 Cargo 返回的真实测试可执行路径，对失败/未完成目标进行诊断，
不把复用的旧程序称为包含本轮测试修正的新构建。

- CLI 配置快照用例单独约 2.5 秒断言失败，实际 failed 与预期 succeeded 不符。
- 内核 goal 生命周期用例单独约 2.3 秒失败，明确报告 SDK HTTP runtime 未注入。
- 内核 `cancel_by_run_id_stops_model_stream_and_reaches_terminal_under_two_seconds`
  和 golden trace 的 `cancel_request_acknowledged_within_200ms` 单独各运行 30 秒仍不结束。
- golden trace 两项正常回复/工具链用例单独各约 1.8 秒直接失败。
- AppCore 原整目标提高上限到 20 分钟，实际执行约 1,010 秒后人为停止：
  日志连续超过四分钟没有变化，两个测试占住工作线程，停止状态明确记录为未完成。
  去重并与原目标 --list 核对后，共得到 1,659 项结果：1,501 通过、111 失败、47 忽略；
  尚余 214 项无结果。不能把这个部分计数累加成完整 Workspace 通过率。
- 两个等待点为侧边对话显式取消、子代理父任务截止。
  前者 join 等待 `transport.observed.notified()`，后者等待 `transport.entered`；
  这些信号由仅实现旧 stream 的夹具发送，SDK 路径不会触发。
  后续对剩余 214 项逐项续跑，每项独立 30 秒预算，避免再次挡住整条测试队列。

剩余 214 项已经全部尝试。与前面去重结果合并，原 AppCore 可执行目标的 1,873 项为：
**1,680 通过、139 失败、51 忽略、3 项超时**。这是同一旧程序的整目标加单项续跑，
不是修改后的整个工作区新一轮通过结果。三项超时分别是：

- `call_usage::tests::side_calls::explicit_panel_cancellation_keeps_usage_without_another_terminal`
- `subagent_runner::tests::audit_parent_deadline_finalizes_foreground_child`
- `subagent_runner::tests::h215_live_background_descendant_excludes_origin_archive_until_its_owner_exits`

验证命令生命周期另有用例未到达预期 build-started 标记，清理取消能完成；
保留其断言失败，不擅自归为 SDK 夹具或生产沙箱错误。

文件边界中“目标已存在”的失败用例单独复测通过，暂记为未稳定复现，
不能据此宣布竞争问题解决。Windows 符号链接 1314 权限错误没有通过改系统权限绕过。

## 门禁与范围

整仓 `cargo fmt --all -- --check` 再次失败，仍包含 Anthropic runtime snapshot
引用缺失 `tests/support/child_env.rs` 的问题；不创建假的测试文件掩盖打包缺口。
本轮修改的 Rust 源文件单独 rustfmt 检查通过。

本轮未重新执行付费 API、前端全量构建、Tauri 原生构建或桌面 UI：
未改生产模型链路与 UI，上一轮的三协议 33 场景和桌面恢复结果只作为已有证据，
没有冒充本轮重测。完整后端 17 个失败目标和 4 个未完成目标仍以原验收报告为基线，
本轮专项结果另列，尤其不把启用 runtimes 的结果当成默认功能集合全量成功。

本机证据目录：`D:/DeepAgent-TestTemp/sdk-p4-reacceptance/`。
保留原失败、复测及人为停止原因；不提交合成响应全文、用户数据库或运行日志。
构建、测试和临时文件均在 D 盘，重型编译串行、`-j 1`，未运行 GPUI。

## 收尾结果

| 专项 | 本轮结果 |
| --- | --- |
| 上下文库 | 72 通过，原两项摘要恢复失败转绿 |
| Office（显式 runtimes） | 2 通过 |
| 插件真实清单与宿主渲染 | 4 通过 |
| 外部运行时暖缓存／重启刷新／超时隔离 | 2 通过 |
| 共享 SDK HTTP 夹具全部 17 个模型层消费目标 | 61 通过、4 忽略、0 失败 |
| 原 AppCore 目标，整目标加剩余单项覆盖 | 1,680 通过、139 失败、51 忽略、3 项单独超时 |
| 新修改文件格式／diff | 通过 |
| 上下文库及测试 Clippy（--no-deps，-D warnings） | 通过；依赖仍打印既有 warnings |
| 整仓格式 | 失败，保留 SDK snapshot 模块缺失等问题 |

上述专项不拼接为新的默认 Workspace 总通过率；尤其 AppCore 诊断仍使用之前编译的
默认功能集程序，Office/插件/探针复测是本轮带 runtimes 的新测试目标。
原运行时、CLI、计费、MCP 内核等尚未迁移的旧夹具仍需逐项处理；
没有将其自动视作测试问题或恢复手写生产协议来规避失败。

本轮上下文 Clippy 命令为 `cargo clippy -p deepagent-context --lib --tests --offline
--target x86_64-pc-windows-msvc --no-deps -j 1 -- -D warnings`，exit0。
没有重跑或宣称 AppCore 严格 Clippy 已通过，其上一轮阻塞仍待处理。
