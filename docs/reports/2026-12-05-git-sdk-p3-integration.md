# Git SDK P3：固定基线与集成队列

## 实现与交互

先完成 Git／工作树设置布局调整，提交 `19c7cac0`。Git 设置提供常规、身份与凭据；
工作树设置提供合并队列、隔离目录。项目选择不改变聊天活动项目，非仓库目录可以确认初始化。
队列补充目标分支和成果数量。截图发现首次打开菜单前项目名未显示，已用浏览器测试复现，
改为直接从当前项目选择渲染名称，不依赖尚未挂载的菜单项注册标签。

P3 复用已有 GitWorktrees、DagScheduler、ManagedWorktrees、DocumentStore 和安全 checkout，
没有第二套调度器、事件存储或合并算法。主要生产变化：

1. 计划请求模型前固定目标分支与基线 OID；调度器也在创建任何工作树前冻结基线。
   同一计划后续创建的工作树不会意外吸收期间新增的主分支提交。
2. 依赖节点从上游不可变快照创建隔离工作树，继续使用现有三方合并。
   没有依赖的任务使用同一基线；需要看到 A 修改的 B 必须声明依赖 A。
3. 成功成果进入现有持久化队列前，建立队列独立引用：
   `refs/deepagent/integration/<交付ID>/baseline`、`input-000` 等。
   只接受已发布的成果 OID，不把任意本地 commit 当作任务交付。
4. 队列绑定原目标分支；切换分支或目标历史被改写时拒绝准备候选。
   目标分支正常向前提交可保留，候选以准备时最新 HEAD 与被冻结成果三方合并。
5. 每仓库集成锁和数据库 CAS 保证顺序交付；后项不能越过前项。
   仍需在候选目录检查、测试并人工审阅指定 OID 后确认合并。
   审阅后 HEAD 或候选变化会拒绝应用，要求重新生成与审阅。
6. 同一运行／同组 OID 保持原有去重 ID，包括归档后的重放。
   不把目标分支加入旧去重算法，避免升级后将旧交付重复入队。
7. 归档先持久化审计记录，再按精确 OID 删除队列引用；失败可重试。
   不删除源成果、源工作树或用户文件，不清理被其他进程改动的引用。

## 兼容、失败与边界

- `frozen` 是可选的新字段，旧 JSON 可正常读取。旧条目只在明确生成候选时冻结，
  不允许直接接受旧候选；先检查已记录的候选分支，避免拒绝后留下错误目标的引用。
  此问题已通过真实失败测试复现并修复。
- Git 引用和 SQLite 不共享事务。冻结后数据库写入失败时保留引用，供检查和重试，
  不能宣称跨存储原子提交。
- git2 0.21 的 `Transaction::commit` 明确不是原子操作，部分引用更新失败不会回滚
  已完成更新。冻结重试仅允许精确已有值，补齐缺失值，不覆盖外来更新；
  来源已丢失等情况保守失败，保留可恢复状态。归档清理同样允许重复执行。
- 同文件不同位置的文本修改可三方合并；同位置冲突阻塞并保留双方成果。
  不使用 ours/theirs 覆盖其中一方，也不让模型自报的“测试通过”替代审阅。
- 文本无冲突不等于业务语义正确；本轮没有添加自动语义裁决或自动运行任意项目测试。
- 子代理文件视图通过独立 worktree 隔离，但 worktree 共用 Git 对象库，不是 OS 沙箱。
  现有工具权限、审批、执行租约与沙箱仍然有效。

## 依据与本地设计

依赖交接与合并以当前 `managed_worktrees/snapshots.rs` 的 merge_commits 为基础。
`借鉴/deepseek-harness/.../client-ui-forge/src/local-diff.ts` 的 forkPoint 也明确区分
会话创建时记录的 baseCommit 与事后计算的 merge-base，本轮固定基线采用前者语义。
引用事务能力以本地 git2 0.21.0 的 transaction.rs 为准。

队列独立引用和 SQLite CAS 间的恢复顺序是本地设计：源工作树寿命与审阅队列寿命不同，
需要保持精确成果可达；沿用现有 DocumentStore 和恢复治理，通过失败、重开、重放测试验证。

## 验证

TDD 的失败日志与通过日志均放在 `D:/DeepAgent-TestTemp/git-ui-p3/`，包括冻结 API、
基线提前捕获、队列字段、目标传递、旧条目迁移和首次项目名展示的失败复现。

- SDK 全套：100 通过、2 个既有默认忽略。
- 子代理全套：26 通过，含同文件并行修改、冲突保留、diamond 依赖交接和提前冻结。
- 当前生产 git_integration.rs 独立测试入口：2 通过；直接包含生产源码，没有复制队列实现。
  覆盖两个同基线成果修改同一文件不同位置后顺序合并、跨进程重开、checkout 后数据库恢复、
  同位置冲突、旧条目迁移、重复交付／归档重放，以及两个并发确认恰好一次成功。
- SDK／子代理与队列测试入口的严格 Clippy 通过。
- 真实 React/shadcn 浏览器交互通过，检查宽／窄布局截图；接口数据使用夹具。
  验证身份刷新、秘密空值保留、主机指纹确认、初始化确认、队列目标、指定版本合并、
  截断提示和菜单打开前的项目名称。

- 工作区 Git 相关 lib 回归：36 个测试程序，56 通过、0 失败；包含生产 AppCore 队列测试。
- `cargo fmt --all -- --check`、暂存 diff 空白检查通过。
- Tauri 与 CLI 的 `cargo check` 通过。
- 最新完整 `pnpm build` 通过，包括前端测试门禁、TypeScript 和 Vite 构建。

关键命令（均使用本机现有配置／依赖）：

```text
cargo test -p deepagent-workspace --target-dir target/git-sdk-p1/build --offline -j 1
cargo test -p deepagent-subagents --target-dir target/git-sdk-p1/build --offline -j 1
cargo clippy -p deepagent-workspace -p deepagent-subagents --all-targets --target-dir target/git-sdk-p1/build --offline -j 1 -- -D warnings
cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_ --no-fail-fast
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1
cargo check -p deepagent-cli --target-dir apps/desktop/src-tauri/target --offline -j 1
node scripts/check-git-settings.browser.cjs
pnpm build
```

队列源码独立测试／Clippy 入口位于 D 盘临时目录，测试同一生产文件。
SSH 相关构建复用 P2 已从官方源码构建的 D 盘静态 OpenSSL（通过 OPENSSL_DIR 等变量指定），
不依赖系统 Git。工作区回归限定 lib 和 git_ 筛选，没有执行全量 workspace 测试；
专项 SDK 和子代理测试已完整执行。
本轮不操作用户远程仓库或凭据；没有重启桌面应用做真实 WebView 验收，也没有运行 GPUI。

2026-12-06 已补充真实 Tauri／WebView2 验收，7 组场景通过，详见
[实机验收记录](2026-12-06-git-p3-native-acceptance.md)。
