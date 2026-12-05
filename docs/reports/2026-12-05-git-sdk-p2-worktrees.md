# Git SDK P2：子代理 worktree 生命周期

日期：2026-12-05。接续 [hunk 与网络验证](2026-12-05-git-sdk-p2-hunks-and-network.md)。

后续已接入普通会话工具的原生 worktree 链路，见 [普通会话批次](2026-12-05-git-sdk-p2-session-worktrees.md)。
下文保留本批次交付时的阶段记录。

## 本轮落地

`GitWorktrees` 的创建、依赖集成、快照和清理由共享 `ManagedWorktrees` SDK 边界处理，
删除原有 `git worktree`、`merge-tree`、临时索引环境变量、`commit-tree`、`update-ref` 命令链。
既有 WorktreeProvider、DagScheduler、SubagentRunStore、事件与 AppCore 清理入口继续使用。
没有新增第二个运行存储或调度器，没有调用模型服务、真实远程仓库或用户数据库。

- 同一 DAG 的基线仍在现有 OnceCell 中冻结；各节点是独立 detached worktree。
- 上游成果按提交图做三方合并；祖先关系直接复用，冲突拒绝创建下游目录，保留所有来源。
- 快照以独立内存索引收集最新工作文件与删除，不改来源 HEAD、真实索引或主目录。
- 成果使用 `refs/deepagent/dag-output/<name>`，以零预期 OID 创建，禁止重复或符号引用覆盖。
- 快照和合并提交继续使用原有机器身份 `DeepAgent DAG`，不伪装成用户提交；普通 Git 提交仍读取用户配置。
- 复用原生写锁、hooks/签名/过滤器策略和 SecretScanner；密钥扫描覆盖初始基线之后的已提交修改。
- 未支持的外部过滤器/LFS、子模块明确拒绝，不默默遗漏文件。
- 同步 SDK 工作在受限的 blocking worker 中运行；操作门和许可随 worker 持有，调用方取消不释放运行中许可。
- 多个 provider 争用同一仓库写锁时有期限等待，避免并发子任务随机失败；现有普通写操作保留快速失败行为。

## 运行保护和安全清理

DagScheduler 在执行节点前，通过统一 provider 方法设置 Git 自带的 worktree 锁，执行返回后释放。
执行 future 被丢弃时保留持久锁和目录；不把取消解释为允许清理。AppCore 的单任务清理继续先检查
原有 SubagentRunStore 的运行状态。没有新增第二套取消或审批中心。

每个新 worktree 的 gitdir 中记录版本化的 `deepagent-managed.json`，只证明目录归属、初始提交和 common gitdir，
不替代运行事件或数据库。重开 provider 可核对它；缺少标记的旧目录不会自动认领或删除。
路径检查拒绝父目录穿越、symlink、Windows reparse point、伪造 worktree 路径和跨仓库元数据。

清理先核对归属、detached HEAD、标准 index 锁、Git 进行中状态和 worktree 锁，再检查：

- 忽略文件必须由用户先显式处理；不能因被 Git 忽略就删除。
- 无成果时，仅允许删除无改动且 HEAD 仍为初始提交的目录。
- 有成果时，工作文件必须完整匹配成果树，所有当前提交都可从成果引用恢复。
- 独立暂存版本若不在 HEAD 或成果树中，拒绝删除；发布后或恢复运行后新增的修改同样保留。
- 通过检查后才调用 SDK prune；成果引用永久保留，本轮没有实现它的垃圾回收。

现有测试中“清理后成果引用消失”和“恢复后新文件仍可强删”的预期同步改为数据保留。
清理失败不会清空 AppCore 的 worktree_path，也不发送成功移除事件。

## 依据和本地设计边界

已核对固定 `git2 0.21.0` 的 worktree、repo、index、transaction API 和 libgit2 1.9.7 的 worktree.c，
沿用 P0 的隔离、独立索引、三方合并和 create-only 引用验证结论。
此 SDK 的公开 worktree 创建接口要求分支，故用私有临时分支桥接，创建后 detach；
删除桥接引用时先锁引用并核对预期 OID，不把旧 Reference 句柄当作并发保护。

归属标记、检查顺序和 scheduler 的锁映射是本地设计，因为 SDK 不提供 DeepAgent 任务归属规则；
它们复用 Git 原生锁和现有调度边界，由真实仓库与无 Git 子进程测试验证。
超时是队列期限与 SDK 调用之间的协作检查，不宣称能中止一个正在运行的同步 libgit2 调用。
创建中途失败保留路径、引用或元数据以供恢复，不执行不确定的自动递归删除。
清理检查与文件删除不是针对所有外部编辑器的文件系统事务，不宣称能阻止外部程序在检查后写入。

## TDD 和验证

首轮 SDK 4 项在未实现入口失败；无 Git provider 的 2 项在旧 CLI 链路失败。
并发锁测试另先复现立即失败，再验证等待解锁成功和有期限拒绝。
测试涵盖独立修改合并、冲突、菱形依赖、索引保持、重复/符号引用、归属、忽略文件、
独立暂存版本、发布后修改、已提交密钥、运行/取消保护、重开 provider、队列及 SDK 截止时间。
无 Git 测试在独立子进程清空 PATH，并实际断言不能启动 git。
父进程 Git CLI 仅为部分测试建立夹具和提供独立对照，不是生产依赖。

构建、临时仓库与日志均在 D 盘。最终验证结果随本轮交付记录；未更改 Tauri command、前端 DTO 或 UI，
未重打包桌面 EXE，未运行真实桌面或 macOS/Linux 验收。

已执行：

- `cargo test -p deepagent-workspace -p deepagent-subagents --offline -j 1`：84 通过、1 项原有忽略。
- 上述两个 crate 的 `cargo clippy --all-targets --offline -j 1 -- -D warnings`：通过。
- `cargo fmt --all -- --check`：通过。
- 最终 `cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_`：
  36 个测试程序正常退出，48 通过、0 失败。
- 最终同工作区 `dag_ --no-fail-fast`：36 个测试程序正常退出，14 通过、0 失败，
  包含检查点恢复、真实工具派发、数据库重开、恢复后文件保留和明确清理。
  仍排除 P1 已记录 Windows DLL 加载问题的宏包；这些是过滤回归，不是所有工作区测试。
- Tauri 的 `cargo metadata --offline --locked --filter-platform x86_64-pc-windows-msvc`：通过；
  未限定平台的离线解析缺少本机未缓存的 ahash 0.4.8，未宣称其他平台依赖验收通过。

早期 AppCore 回归复现了旧“恢复后新增文件仍可清理”的断言失败；最终测试改为验证拒绝清理、
保留文件及数据库归属；最终过滤回归通过，不能视为工作区全量测试。
另一个 DAG 用例单独复测稳定失败：它预期总共只有一个检查点，但现有
`CheckpointManager::new`（已有提交 `50c48c4b`）会先持久化父轮次的空锚点。
本轮只修正验收：验证父记录无文件备份、子记录有且仅有两份文件备份，并选择子记录恢复；
没有修改生产检查点数量、持久化或恢复实现。

## P2 剩余

生产 fetch/pull/push、凭据管理和 SSH 实连仍未迁移。
普通会话 `enter_worktree` / `exit_worktree` 仍有目标环境 CLI 路径，不能直接删除。
旧 worktree 的显式迁移、取消锁恢复入口、成果引用回收、完整故障恢复和最终主分支集成队列仍待完成。
三方合并成功只说明文本层可组合，最终交付前仍须编译、测试与语义验收。
