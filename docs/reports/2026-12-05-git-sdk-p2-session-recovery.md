# Git SDK P2：会话 worktree 绑定与重启恢复

日期：2026-12-05。接续 [普通会话工具迁移](2026-12-05-git-sdk-p2-session-worktrees.md)。

## 本轮行为

主会话与 workflow 的原生 worktree 工具将绑定持久化到现有 DocumentStore。
关闭数据库、销毁工具注册表后重新打开，同一会话仍可退出原 worktree；其他会话不能取得该绑定。
选择 keep 或完成 remove 后，精确 CAS 删除绑定，下次构建工具不会重新绑定已退出的目录。
工具名称、参数和前端/Tauri 契约不变，没有新增工具、运行存储或调度器。

持久化是惰性的：创建注册表不读取数据库、不扫描目录、不执行 Git。
只有调用 worktree 工具时才读取单个有 16 KiB 上限的绑定文档。
数据库操作进入有并发上限的 blocking worker，许可跟随实际 worker 持有；Git 仍使用现有写执行器。
新增文档类型复用 documents 表，不新增数据库 schema migration。

## 绑定状态与故障恢复

绑定文档含 version、原 workspace 和 Creating / Active / Removing 状态。
它只描述 worktree 绑定，不替代现有 RunStore、run_events、运行终态、审批或取消机制。
变更均使用 DocumentStore 原有 compare-and-swap，拒绝并发覆盖；新建绑定前要求会话存在。

- Creating 在创建目录前写入，保存已选名称和独立操作 owner。
- SDK 把 owner 写入现有 Git 元数据归属标记。创建完成但回复丢失时，重复请求只恢复同 owner 的目录，
  不创建第二份、不认领别人创建的 worktree；未提供名称的重试也复用待完成名称。
- Active 记录完整身份。退出前核对目录归属、分支、初始提交、owner 和锁；工作目录变化或标记被替换时保留绑定并报错。
- Removing 在实际删除前写入，保留当次 discard 选择。重启后只有相同选择可重试删除；
  keep 不会覆盖一个可能仍在运行的删除操作，也不能把普通删除重试自动升级为丢弃授权。
- 目录与 Git worktree 元数据都已不存在时，拥有 owner 的重复删除只确认结果；若分支仍存在，明确提示保留它，不再删分支。
- 创建未完成时，keep 可以释放待完成绑定并保留所有文件，避免名称冲突或前置校验失败永久阻塞后续使用。

目录、Git 引用和 SQLite 不存在跨系统原子事务，采用“先记意图、后做操作、再确认”的本地设计。
不宣称所有故障都自动恢复：创建在归属标记写入前中断、元数据损坏或路径被移动时不会自动认领/清理。
数据库确认失败仍保留待完成状态供重试；不会以重新创建目录或延长超时掩盖未知状态。

## 作用域与权限

主聊天准备器显式传入当前 SessionId；workflow 使用同一入口。
子代理基础注册表和独立 registry 默认不传入父会话的绑定，以免继承父 worktree 的退出权。
所有原生恢复请求仍通过现有 CommandExecutor::write_git 和 SandboxBackend 的路由，
只有明确 native Git 的宿主执行器读写此绑定。远程或受限模式不查询宿主绑定来替代目标环境。
工作区完全匹配、owner 和原有元数据检查继续保留；owner 缺失的持久记录拒绝恢复。
旧未持久化的普通会话不会通过扫描目录自动迁入本会话。

## 依据与测试

参考 Claude Code 的 saveWorktreeState / worktreeSession 恢复设计；本系统复用自己的会话主键、
DocumentStore CAS 和 SDK 归属标记，没有复制其 transcript 存储实现。
owner 字段以 optional/default 扩展现有标记，旧 DAG 和非持久调用继续兼容。
SDK 所需 repo/reference/worktree API 沿用已查证的固定 git2 0.21.0 / libgit2 1.9.7。

TDD：先以独立测试复现工具注册表/数据库重开后无法退出；SDK 的 owned session 恢复测试先在 stub 失败。
随后覆盖真实数据库重开、不同会话隔离、keep/remove 后不复活、owner 替换、工作区切换、
两个独立 registry 的竞争、创建/删除完成但回复丢失、无名称重试和 pending keep。
故障夹具在 SDK 完成后主动丢失回复，不请求模型、真实远程服务或用户数据。
无 Git 验证在独立子进程清空 PATH，并断言 git 无法启动。
上层增加主 registry 重建恢复、子 registry 不能退出父绑定的集成验证。

构建、日志和临时仓库均在 D 盘。本轮没有修改用户数据库或全局 Git 配置。
测试重开的是测试数据库，不把它表述为桌面 EXE 的真实重启验收。

已执行验证：

- SDK 与子代理全套：91 通过、1 项原有忽略。
- 会话 worktree 工具集成：9 通过，包括清空 PATH 的数据库重开与故障恢复。
- SDK、子代理和 builtins 的 all-target Clippy 通过；builtins 保留既有 unused dependency manifest 提示。
- `cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 worktree --no-fail-fast`：
  36 个测试程序正常退出，24 通过、0 失败，包含主会话/子代理绑定隔离。
- 最终同工作区 `git_` 过滤回归：36 个测试程序正常退出，49 通过、0 失败。
  排除 P1 已记录 Windows DLL 加载问题的宏包；不宣称完整工作区全量通过。
- 最后调整 pending remove 的 keep 保护后，工具集成再次 9 通过，builtins all-target Clippy 再次通过。
- 根工作区 `cargo fmt --all -- --check`：通过。

## 尚未完成

生产网络认证、凭据管理、SSH 实连和最终主分支合并队列仍需推进。
DAG 取消后的保护锁恢复、旧目录显式迁移、残留成果引用回收及更广泛故障恢复尚未完成。
未做 Tauri 桌面实机、macOS/Linux 或大型仓库性能验收；本轮没有修改前端 UI。
