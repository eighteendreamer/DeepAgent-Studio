# Windows 原生退出：事件循环句柄生命周期修复

## 结论与边界

当前锁定的 `tauri-runtime-wry 2.12.5` 存在可在本机复现的跨线程引用计数竞态。
回移 Tauri 官方 PR #15411 后，同一压力场景连续 10 轮通过。
本轮没有修改前端样式、业务服务、Tauri command 或用户配置。

这修复了已复现的原生内存安全问题，但不等于证明所有历史退出都只有这一种原因。
用户本次报告的 `0xc0000374` 没有对应的新转储；现存转储来自较早一次
`0xc0000005` 访问冲突，不能将两次异常直接等同。

## 证据链

1. 锁定依赖中的 `Context` 派生 `Clone`，直接持有
   `DispatcherMainThreadContext::window_target`，同时以 `unsafe impl` 声明
   `Send` / `Sync`。Tao Windows target 内部持有非原子的 `Rc<EventLoopRunner>`。
2. 因此，后台线程正常克隆、释放安全接口暴露的运行时或窗口句柄，也会跨线程修改
   本应仅属于 UI 线程的 `Rc` 引用计数。这无需前端操作即可发生。
3. 本地旧转储的模块时间戳及 image size 与保留程序一致；异常指令在读取事件循环
   回调的虚表指针，其值为释放后的内存填充值。它支持“生命周期已损坏”的判断，
   但不能单凭这一条指令反推出首次错误写入的线程。原始栈地址扫描未当作完整展开栈。
4. 新增的 `runtime_handle_stress` 只创建原生运行时，通过公开接口让主线程与
   8 个后台线程并发克隆、释放句柄，不加载业务服务、用户数据或前端页面。
   未修复依赖发生 `alloc::rc` 安全前置条件失败并原生终止；本地两次运行的退出码
   分别为 `0xc0000409`、`0xc000001d`，没有伪称复现了完全相同的 `0xc0000374`。
5. 官方问题与修复：
   https://github.com/tauri-apps/tauri/issues/15408
   https://github.com/tauri-apps/tauri/pull/15411

## 改动

- 桌面 workspace 的 Cargo path patch 指向本地 `vendor/tauri-runtime-wry`。
  保持发布版 2.12.5 的其他源文件和依赖要求，仅完整应用官方 PR 中 `src/lib.rs` 的 diff。
  来源、commit、diff 哈希与移除条件记录在该目录的 `UPSTREAM.md`；保留两份原许可证。
- 事件循环强引用只由主线程运行时持有；跨线程句柄持有原子的 `Weak`。
  Display handle 查询通过事件循环分发，退出时允许回复接收方已经消失。
- 新增原生回归 probe，覆盖并发句柄克隆、事件循环 teardown，以及运行时销毁后
  后台线程才释放剩余句柄的情况。
- 新增 `scripts/Watch-NativeCrash.ps1`，使用已有 Microsoft ProcDump 抓未处理异常。
  一次进程结束后重新等待下一次启动，避免首次转储后监控永久停止。
  不修改系统 WER、PageHeap 或注册表配置。转储包含敏感运行时数据，仅留在本地
  被忽略的 `apps/desktop/target/native-crash/` 中。

## 已执行验证

命令均从 `apps/desktop/src-tauri` 执行，除非另有注明。

| 验证 | 结果 |
| --- | --- |
| 未修复依赖运行原生 probe | 两次原生终止，确认可复现 |
| `cargo run --offline --example runtime_handle_stress` | 通过 |
| 编译后的 probe 连续运行 10 次 | 全部通过，共 4500 万次句柄克隆/释放 |
| `cargo build --offline` | 通过 |
| `cargo test --offline --lib` | 36 通过、0 失败、1 忽略；原有真实视频测试需要外部媒体 |
| `rustfmt --check examples/runtime_handle_stress.rs` | 通过 |
| `cargo fmt --all -- --check` | 未通过；已有 `src/lib.rs`、app-core 等格式差异未顺手改动 |
| 官方 diff 反向应用检查 | 通过，确认回移与下载的官方 diff 一致 |
| PowerShell 脚本语法解析 | 通过 |
| 原生桌面验收 | 启动、技能页、设置入口、正常关闭（退出码 0）、再次启动均通过 |
| 监控跨启动重新附加 | 通过，第二次启动已重新附加；验收期间没有新增崩溃转储 |

初次尝试新开前端服务发现端口 1420 已被现有 Vite 占用，退出后复用现有服务，未终止
用户的 Vite。原生改动没有改变前端类型或桥接契约，本轮未重复运行前端全量构建。
未运行内核 workspace 全量测试、跨平台构建或数小时闲置验收；修复后长期稳定性仍需观察。

## 后续维护

兼容的官方发行版纳入该修复后，升级并重跑原生 probe 和桌面验收，再删除本地 patch。
若再次出现异常，优先分析新转储的首次异常与匹配符号，不能依据最后一条 Vite HMR
日志将问题归因于 CSS，也不要仅凭通用错误码继续追加前端规避分支。
