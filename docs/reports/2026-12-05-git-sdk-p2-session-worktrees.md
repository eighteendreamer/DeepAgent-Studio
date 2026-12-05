# Git SDK P2：普通会话 worktree 工具

日期：2026-12-05，接续 [子代理 worktree 批次](2026-12-05-git-sdk-p2-worktrees.md)。

后续已接入主会话绑定持久化，见 [重启恢复批次](2026-12-05-git-sdk-p2-session-recovery.md)。
下文“尚未完成”保留本批次交付时的状态。

## 生产行为

宿主原生 `enter_worktree` / `exit_worktree` 使用现有 `CommandExecutor::write_git` 的
typed 请求进入共享 Git SDK，不再启动 Git 客户端。工具名、参数、`wt/<name>` 分支、
工作目录和返回字段继续沿用；`keep` 保留目录及分支，`remove` 检查修改和未合并提交，
有数据时仍要求已有的 `discard_changes: true` 参数。

没有新增运行链、工具注册表、权限系统或 Tauri command。
Box、Arc、RuntimeCommandExecutor 和 SandboxBackend 的原有转发边界继续使用。
只有明确支持 native Git 的宿主执行器选择 SDK；ReadOnly 与所选隔离/远程后端不得改用宿主机目录。

## 共用生命周期

上一批 `ManagedWorktrees` 的创建、路径与 reparse point 检查、Git metadata 归属、写锁、
checkout 策略和持久化标记扩展支持普通分支会话。DAG 与普通会话不各自实现一套这些规则。
`deepagent-managed.json` 增加可选 branch 字段；旧 DAG 标记按 None 读取，保持兼容。
DAG 仍使用 detached HEAD 与不可变成果，普通会话保留命名分支；两种操作互相拒绝错误类型的目录。

会话工具的共享状态改用 async Mutex，并跨异步操作持有，串行处理同一会话的进入、退出。
并发进入只能创建一个目录，失败退出保留活动记录；不再出现两个 enter 都创建成功后互相覆盖记录。
这是现有会话状态的收敛，没有新增第二套会话状态存储。
此 Rust 状态别名的锁操作改为 await；仓库内所有使用方已核对，模型和前端协议不变。

## 忽略规则和清理

原生创建将需要的忽略规则追加到 common gitdir 的 `info/exclude`，保留用户 `.gitignore` 原始字节。
规则路径相对于仓库根目录，嵌套工作目录中的空格和方括号按字面量转义。
只读取 exclude 的末尾字节来判断是否补换行，不全量加载该文件。
仍被上层规则显式取消忽略时拒绝创建，不默默覆盖用户规则。
实测发现固定 libgit2 会丢弃“正向规则位于 info/exclude、字面量否定规则位于 .gitignore”的否定规则；
Git CLI 对照确认了差异，上游 ignore.c 的 does_negate_rule 优化也提供了依据。
自动设置入口复用项目已有 `ignore 0.4.26`（Unlicense OR MIT）的 Gitignore 匹配器保护显式意图，
没有自行编写模式解析器，也不宣称复杂忽略规则与 Git CLI 全面等价。

删除前验证本会话记录与归属标记一致、当前分支和初始提交未被替换、无用户 worktree 锁、
无标准索引锁/损坏索引/未完成 Git 状态，也没有其他 worktree 使用该分支。
状态检查包含忽略文件；未合并提交只有在其他本地分支包含它们时才视为已保留。
显式 discard 只授权丢弃已核实的会话数据，不能绕过归属、锁和无法读取状态等错误。
分支引用在删除目录期间加锁，并核对预期 OID；不会因旧引用句柄而误删新提交。

目录与分支引用是两个提交步骤。若目录已删除但分支清理失败，返回真实的局部完成状态和 warning，
清除已结束的会话，不假装分支已删，也不再全局 prune 其他 worktree。
原有 Git cache invalidation、受限 blocking worker、许可持有与协作截止时间继续复用。

## 非原生后端

远程与受限后端保留在目标环境执行 Git 命令的兼容路径；此迁移不能用宿主 SDK 替代目标视图。
兼容路径不再通过 std::fs 修改宿主 `.gitignore`；目标目录未被忽略时返回明确错误，需先在目标后端配置。
状态、提交数量或包含分支查询失败，以及无法解析的提交数量，都按未知状态拒绝清理，不能默认成零。
删除后分支清理失败同样返回 warning，不静默吞掉。未在真实 SSH 服务器验收本轮兼容路径。

## 依据和 TDD

参考当前 Claude Code 的 EnterWorktreeTool / ExitWorktreeTool 及其未知状态拒绝清理约定，
并查证固定 git2 0.21.0 / libgit2 1.9.7 的 worktree、reference transaction、ignore 与提交图接口。
会话标记字段和本地 exclude 持久化属于本地设计：SDK 的内存 ignore API 不等于仓库本地持久化，
而现有工具需要保留分支和逐项丢弃授权，不能直接套用 DAG 的 detached/只保留成果策略。

工具层先复现 3 项失败：无 Git 进入、并发进入、目标状态出错后继续删除；SDK 先建立 5 项未实现失败。
随后实现，再补目标 history/ignore 查询失败、分支占用、分支锁、损坏索引、忽略文件、
未合并提交、嵌套字面量路径、生命周期类型隔离和沙箱路由回归。
无 Git 用例在独立子进程清空 PATH，并实际断言无法启动 git。
测试夹具与独立对照可使用开发机 Git，生产原生操作没有这个依赖。
另以失败测试复现并修正仓库外 base 的校验顺序：在创建目录前确认范围，不在拒绝后留下外部目录。

日志、构建和临时仓库均位于 D 盘。未修改用户数据库、Git 全局配置或真实远程仓库。

已执行验证：

- SDK 与子代理 crate 全套：90 通过、1 项原有忽略。
- SDK、子代理及 builtins 的 all-target Clippy：均通过；builtins 有既有 unused dependency manifest 提示。
- 最终工具集成：11 通过；原有 worktree 工具单元测试 7 通过。
- 最终 `cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 worktree --no-fail-fast`：
  36 个测试程序正常退出，23 通过、0 失败，包含普通子代理数据保留与沙箱相关入口。
- 最终同工作区 `git_`：36 个测试程序正常退出，48 通过、0 失败，包含受限 typed 请求拒绝和 SDK 路由。
  排除 P1 已记录 Windows DLL 加载问题的宏包；以上均为过滤回归，不等于全部工作区测试。
- Tauri Windows 的 locked/offline 依赖解析通过；未进行桌面重打包。
- 根工作区格式检查通过。

`worktree` 工作区过滤回归还定位了上一批遗留的旧测试预期：普通子代理产生未发布文件后应拒绝清理。
同步验收为保留文件和数据库目录归属，并继续验证原 runner 在主目录执行；未放宽生产清理策略。

## 尚未完成

普通会话工具的活动绑定仍为 run 内状态；本轮持久化了目录归属，不宣称软件重启自动恢复活动绑定。
取消中的目录/锁恢复、旧无标记目录迁移、最终主分支集成队列，以及生产网络认证、凭据管理和 SSH 实连仍待推进。
文件删除检查不是针对所有外部编辑器的文件系统事务，不能保证外部程序在检查后不写入。
未更改 UI 或桥接契约，未重打包或运行桌面实机，也未做 macOS/Linux 验收。
