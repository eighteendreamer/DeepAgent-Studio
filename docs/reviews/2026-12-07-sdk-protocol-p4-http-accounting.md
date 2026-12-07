# P4 继续验收：HTTP、预算计费与取消夹具

接续 `2026-12-07-sdk-protocol-p4-gates.md`，基线为提交 `7a221e01`。
本轮主要修改测试 producer，保留生产 SDK 路径、原业务断言、原忽略项和用户数据。
未改画布业务、供应商配置、凭据、权限或系统设置。

## 根因与处理

- `sse_framing` 原来通过旧 `LocalTransport::stream` 重写地址；生产已经走 SDK，
  因此从未发出请求。删除这层 wrapper，在临时数据库中将 provider 地址设为
  loopback fixture，沿真实 ChatService → SDK → HTTP → SQLite 路径验收。
- `audit_provider_retry` 注入的是旧 reqwest client，它的策略不能自动转移给 SDK。
  显式配置 SDK runtime，并修正成功 Chat 样本缺失的必填 chunk 元数据。
- framing 样本的 message 缺少 SDK 必填 `status`，修复样本生产方。
  空闲超时断言改为检查脱敏后保留的稳定 `[sdk_timeout]` 错误码；继续检查真实
  空闲间隔、三次请求、重试重置事件、唯一失败终态与数据库恢复。
- 预算、日历、失败 usage、重试归属、Hook、完成检查、子代理预算和费用协议的
  共用测试 Transport 显式注入 SDK HTTP executor。状态通过 Arc 与测试观察者共享；
  请求字段在 SDK 序列化后检查，HTTP 错误经 SDK 错误解码；旧 stream 入口直接 panic。
- 格式计价测试同样捕获真实 SDK 请求字节，保留请求体长度、默认值与覆盖值断言。
- 共用 SDK HTTP fixture 增加异步响应入口。挂起请求由 SDK future 持有，取消会
  drop 等待与 guard；没有轮询第二个取消 token，也不驱动旧 Transport 作为 fallback。
  用于完成检查的并发／取消／任务超时，以及 CLI 阻塞请求与连接 EOF 夹具。

## 已确认的专项结果

| 目标 | 最新结果 | 本轮前结果 |
| --- | --- | --- |
| `audit_provider_retry` | 2 通过 | 2 失败 |
| `sse_framing` | 3 通过 | 3 失败 |
| `deepseek_tokenizer_audit` | 9 通过 | 8 通过、1 失败 |
| `usd_accounting_e2e` | 49 通过、17 失败 | 3 通过、63 失败 |
| `kernel_v2_e2e` 全部 355 项 | 101 通过、247 失败、7 原忽略 | 55 通过、293 失败、7 原忽略 |
| CLI `deepagent` 全部 230 项 | 207 通过、16 失败、7 原忽略 | 199 通过、24 失败、7 原忽略 |
| `verification_panel::audit_tests` | 6 通过 | 6 失败 |

Kernel 全目标逐例复测，无外层截止，没有原通过项转为失败。
费用模块同时出现在独立费用目标和 Kernel 中，必须按目标分别报告，不能把重复用例
当作更多业务场景。所有输出与合成数据库位于 `D:/DeepAgent-TestTemp/sdk-p4-next/`。

完成检查覆盖真实 SDK 请求的正常返回、用户取消、任务超时与费用落库。
CLI 本轮消除的 8 项包含真实连接 EOF／进程退出收尾和并发请求场景；没有启用原忽略项。
共用 fixture 改造后的 Responses、Chat 与上下文／会话记忆回归另行记录最终结果。

## usage 兼容合约：用户确认后的根因修复

费用目标剩余 17 项中，16 项涉及尚未迁移的标题生成异步 Transport；另一项是
`main_tool_loop_defaults_absent_usage_details_without_losing_raw_samples`。
后者暴露了两套契约的冲突：历史宿主测试要求明细缺席时仍保留原始 usage 样本，
固定版本 SDK 的 `ResponseUsage` 则将明细定义为必填，模型单元测试也明确要求该合约。
历史 fixture 转换补零后，样本不再与原输入相同。

用户明确选择保留原有兼容能力，通过 SDK 类型层支持可选明细，不新增解析器。
先新增真实 SDK HTTP 红测，实际返回 `sdk_decode_error`，指明缺少
`input_tokens_details`；再将 SDK 的两组明细改为 Option，None 序列化省略。
宿主只在数值投影时将缺席明细视为零，原样本经 SDK 类型序列化仍保留缺席状态。
三个主计数保持必填，负数、溢出与缓存数大于输入数的验证保持。
工具延续的费用 fixture 不再给故意缺席的明细补零；原始样本和 SQLite 恢复断言保留。
新增 HTTP 用例覆盖完成、中断和失败终态下的四种明细组合，验证单次请求、单次 usage
观察及原始数值样本。SDK 来源审计通过，本地类型差异与删除条件登记到 vendor README。

可选类型实现后、扩展终态覆盖前，三协议 HTTP 回归为 Responses 24、Chat 13、Messages 11 项通过；
扩展终态覆盖后因涉及生产类型，重新进行整仓验收，不能将前述旧构建结果充当最终结果。

Windows 三个符号链接测试的基线错误仍是创建 fixture 时返回 1314；没有自动开启
开发者模式、提升权限或用硬链接替换符号链接。不能把它们算为产品边界验证通过。

桌面只读核对仍发现窗口归属异常：返回 DeepAgent 标题和 Codex app id，截图也显示
其他应用；按窗口 ID 重新绑定仍相同。未向该窗口点击或输入，真实桌面交互仍未通过。

上下文／会话记忆的共用 ScriptedTransport 与暂停包装器已迁移到同一 SDK HTTP seam。
上下文首次 59 通过、2 失败、7 忽略；定位并修复一个多输出正样本的索引冲突，
以及一个尚未迁移的部分流等待入口后，61 通过、0 失败、7 忽略。
会话记忆 41 项全部通过，完成检查再次复测 6 项通过；原业务断言保留。

上述上下文、会话记忆、CLI 与 Kernel 专项是 SDK 可选明细修改前的阶段结果。
最终整仓、费用兼容、真实 API 以及门禁以新 SDK 编译后的结果另列，
不把阶段结果伪装成最后一次全量成功。

## 新 SDK 整仓验收

证据目录：`D:/DeepAgent-TestTemp/sdk-p4-next/final-workspace/`。
本次重新编译 276 个测试可执行目标，随后执行全部默认测试；失败过的大目标
逐例设置 60 秒外层截止，其他目标整体 180 秒截止。没有启用原忽略项。

```text
cargo test --workspace --features deepagent-app-core/runtimes,deepagent-app-core/web,deepagent-app-core/keychain --offline --target x86_64-pc-windows-msvc --config profile.test.package.deepagent-app-core.debug=0 --config profile.test.package.deepagent-cli.debug=0 --no-run --message-format=json -j 1
```

编译成功。测试执行结果：**6,370 通过、413 失败、196 原忽略，外层超时 0**。
这是 Windows 当前工作区及指定功能集合的结果，不包括 doctest，也不等同于
所有平台或 `--all-features`。测试执行器的 4,147 条结果记录中，一条既可能是
一个独立用例，也可能是完整目标，不能直接当作用例总数。

| 目标 | 通过 | 失败 | 原忽略 |
| --- | ---: | ---: | ---: |
| 模型 crate 全部 43 个目标 | 499 | 0 | 8 |
| 其中 Responses / Chat / Messages HTTP | 24 / 13 / 11 | 0 | 0 |
| AppCore 库 | 1,760 | 67 | 55 |
| Kernel 集成目标 | 102 | 246 | 7 |
| 费用独立目标 | 50 | 16 | 0 |
| CLI 库／二进制测试目标 | 207 | 16 | 7 |
| MCP Kernel 集成 | 1 | 38 | 0 |
| Harness registry | 4 | 8 | 0 |
| Runtime speculation | 2 | 8 | 0 |
| Workflow audit | 138 | 6 | 28 |
| Builtins 库 | 416 | 3 | 3 |
| Thinking adapter | 0 | 4 | 0 |
| Harness model resolver | 11 | 1 | 0 |

模型 HTTP 计数是模型 crate 的子集，不能相加。Responses 的新增测试在单个用例中
覆盖 completed / incomplete / failed × 四种明细组合，共 12 次真实 loopback HTTP
交换；费用兼容测试的工具续接和原始 usage SQLite 恢复断言均通过。

失败日志中 321 项明确包含 `SDK HTTP runtime is unavailable`，对应自定义旧
Transport 尚未注入 SDK HTTP seam；3 项是 Windows 创建符号链接时报 OS 1314；
1 项是完成检查的 300ms 任务预算在冷初始化期间耗尽；其余 88 项目前仍是待定位
断言，不能一概标成夹具问题或既有业务缺陷。

完成检查的时序修复只将离线 SDK runtime 和分词器准备放到 kernel 计时之前，
不改 300ms 任务期限、450ms 观察窗口、2s 等待上限或唯一终态／取消清理断言。
独立冷进程和 6 项专项结果另行记录，原整仓失败保持原始记录，不覆盖。

新的桌面后端执行 `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1`
成功，耗时 185.45 秒；这只证明类型与编译检查通过，不代表新桌面
二进制已构建或 UI 已重启验收。本轮没有重新执行前端构建或改变画布业务。

新的三协议真实 API 各 11 项、共 33 项全部通过，覆盖文本、历史、工具续接、四档思考
及关闭、图片、取消和缓存观察。缓存命中由供应商决定；没有将零命中当作缓存能力已验证。
凭据仍通过现有只读数据库副本与 SecretStore 在内存传入，真实数据库配置未修改。

完成检查的时序修复后，独立冷进程用例通过（`deadline-cold.log`），随后 6 项生命周期
专项全部通过（`panel-suite.log`）。3 个检查请求真正进入 SDK 后被任务超时取消，
释放前观察到 active=0、唯一 `budget_exceeded` 终态已落库，原计费断言通过。
这项复测不覆盖整仓原始失败记录；本次整仓 413 个失败中有 1 项已由专项修复验证，
仍有 412 项未消除，不宣称整仓重新全绿。

其余断言中还包含 Responses SDK 不支持的配置思考档位、工作流部分 usage 的费用
恢复期望、worktree 未发布改动清理、真实构建进程未到达测试等待点等不同表现；
需要分别核对生产行为和 fixture，不能通过统一屏蔽断言或恢复旧 transport 解决。

## 最后门禁

- `cargo fmt --all -- --check` 通过；修改过的 SDK usage 类型另外执行
  `rustfmt --edition 2021 --check` 通过。
- 新 SDK 和时序 fixture 修改后的严格检查通过，耗时 283.22 秒：
  `cargo clippy --workspace --all-targets --keep-going --offline --target x86_64-pc-windows-msvc -j 1 -- -D warnings`。
  范围是 Windows 当前默认功能集合，不宣称覆盖 `--all-features`。
- 依赖中的 eventsource-stream 仍打印 5 条 warning，Cargo 仍会报告 unused dependency；
  严格检查退出成功不代表全部第三方依赖警告已清零。
- 整仓文档示例另行执行 `cargo test --workspace --doc`，沿用整仓测试的 Windows target、
  功能集合、offline、D 盘临时目录和 `-j 1`，35 个 crate 的文档目标中 2 个用例通过、
  0 失败、0 忽略，无外层超时，耗时 21.28 秒。
- 仅本轮 30 个源码／报告文件纳入交付检查。新增内容的常见 key、token、私钥模式
  扫描未发现匹配；测试输出、临时数据库、缓存和构建产物均留在 D 盘，不纳入提交。
