# git2-rs 是否依赖用户安装 Git：研究与验证

日期：2026-12-05。范围：源码查证与独立测试；**不改生产实现，不删除现有 Git 链路。**

## 结论

用户的方向成立：本机仓库的初始化、暂存、提交、分支、历史、diff、标签、worktree 和
三方合并，可以由内置 `git2-rs / libgit2` 完成，不要求用户安装 `git.exe`。
SDK 操作标准 Git 仓库、索引、对象和引用，不另外创建一套 SDK 专属版本数据库。

SDK 也能读取用户 Git 配置：全局、XDG、系统、仓库级，以及启用后的 worktree 级配置。
这与“所有 Git 配置都会被自动执行”“所有 Git CLI 行为完全一致”是不同的结论。
当前生产迁移只覆盖部分本地只读入口，**尚不能删除剩余命令执行实现**。

最终架构应保留已有 Git 工具、UI、权限、缓存和会话入口，把本机仓库操作逐步收敛到
同一个 SDK 服务；对应功能迁移并验收后，删除原来的 CLI 实现，而非长期维护两套本机逻辑。

## 用户的哪些信息会被复用

| 信息 | 结论与证据 |
| --- | --- |
| `.git` 的提交、分支、索引、对象 | 同一套标准 Git 数据；SDK 创建的对象和引用可被 Git CLI 读取，P0 与本次回归均通过 |
| `user.name`、`user.email` | `Repository::signature()` 从合并后的配置读取；本次实际提交断言作者身份来自配置 |
| 全局与仓库级配置 | 本次验证 global 覆盖 XDG/system，local 再覆盖 global；写 local 没有改 global |
| `include`、条件配置 | 验证相对路径 include 和 `includeIf "onbranch:feature"`；未宣称覆盖 Git 的所有条件形式 |
| `config.worktree` | 验证 `extensions.worktreeConfig=true` 时，子 worktree 的身份覆盖共享仓库身份 |
| 当前电脑的配置 | 对当前项目只读对照 `user.name`、`user.email`、`core.autocrlf`，SDK 与 CLI 一致；不输出值 |
| 环境身份 | `signature()` 不应用作者环境变量；需要明确选择 `author_from_env()` / `committer_from_env()` 或显式构造签名 |
| GitHub 等平台登录 | 不等同于作者姓名/邮箱；令牌、SSH agent、凭据助手需要另行接入与验收 |

配置文件存在即可读取，不要求有 Git 可执行文件。新电脑既没有 Git、也没有姓名/邮箱配置时，
仍可初始化仓库、查看状态；需要提交时应提示填写身份，优先保存到该仓库或使用明确授权的
身份设置，不应默默冒用测试身份或修改用户全局配置。

系统配置的默认查找位置、不同 Git 发行版、其他配置条件和环境注入不保证完全一致。
本机三项实际对照通过，不代表所有机器、所有 Git 配置都有相同语义。

## 独立验证

固定依赖与生产只读迁移一致：`git2=0.21.0`、libgit2 1.9.7；关闭默认特性，启用
`vendored-libgit2`。沿用 `tools/git-sdk-probe` 的独立 workspace 与缓存，不改主工程锁文件。

新增 `tests/without_git.rs`，每个 SDK 场景启动独立子进程：

- 子进程 `PATH` 为空，并实际断言启动 `git --version` 得到 `NotFound`。
- 配置场景使用临时 system/global/XDG/program-data 查找目录，避免读取或写入用户配置。
  libgit2 查找路径设置只发生在单测试线程的新进程，退出后消失。
- 初始化和修改仓库的每一步都使用 SDK；测试目录、临时文件和构建缓存均在 D 盘。
- 真实用户配置对照只读当前仓库与三项指定配置；前后核对索引、HEAD 和找到的配置文件字节。
  用户值不进入日志或断言失败输出。

| 新增测试 | 验证结果 |
| --- | --- |
| 本地版本管理 | 无 Git 可执行文件时初始化、添加、提交、diff、历史、标签、分支检出、取消暂存及重开均成功 |
| 配置与提交身份 | 分层优先级、include、onbranch 条件和最终提交作者身份符合预期 |
| 未配置身份 | 明确返回 NotFound；环境身份与配置身份使用不同 API |
| linked worktree | 共享对象和仓库配置；工作文件、索引位置、HEAD 与 worktree 级身份独立 |
| 合并与发布 | 三方合并保留两方文件；错误预期 OID 的发布被拒绝，不覆盖既有成果 |
| 本地远程 | 无 Git 时 SDK push 到临时 bare 仓库、clone、fetch 成功；fetch 不擅自改当前工作分支 |
| 签名配置边界 | 读取到 `commit.gpgsign=true` 且签名程序不存在时，原始 SDK commit 仍成功生成未签名提交 |
| 当前电脑 | 三项真实配置与 Git CLI 一致，原配置和索引字节不变 |

实际运行：

```powershell
./tools/git-sdk-probe/run.ps1
```

结果：格式通过，Clippy `-D warnings` 通过，**19 项既有 + 8 项新增 = 27 passed，0 failed，0 ignored**。
最终两组测试分别约 2.2 秒和 1.1 秒，不含编译；日志在 `target/git-sdk-probe/`，不提交日志。

本轮没有真的卸载电脑上的 Git。通过受控子进程证明 SDK 路径在 Git 无法解析时仍可工作，
再结合固定版本源码直接调用 libgit2 的证据判断依赖关系。父进程仍使用 Git 做独立对照，
所以整个验收脚本本身目前仍要求开发机有 Git；这不等于被测 SDK 操作依赖 Git。

## 测试发现的调用边界

首次执行新增测试为 6 通过、2 失败，失败日志保存在
`target/git-sdk-probe/without-git-initial-failures.log`；没有改生产代码或放宽关键断言。

1. 测试辅助函数先 `set_head` 再 safe `checkout_head` 时，切回 main 后文件仍为 feature 的内容。
   这不是“Git 不存在导致检出失败”，而是 SDK 原语组合顺序不等同于 `git switch`。
   改为先基于旧 HEAD 安全 `checkout_tree(target)`，成功后再 `set_head`，原文件内容断言通过。
   该辅助函数只用于测试；生产实现仍需脏文件、占用分支、失败恢复和并发保护。
2. 固定版本 Rust `author_from_env()` 实际同时请求 libgit2 解析 author 与 committer。
   没有默认身份时，仅设置作者环境变量仍失败；同时设置两类身份后通过。
   此项核对了 Rust wrapper 与 C 实现，避免只按方法名称推测语义。

原 P0 的 hooks 用例本轮再次通过：同一个 pre-commit hook 对 Git CLI 生效，但原始 SDK
commit 不自动运行。新签名用例进一步证明“配置可读”不代表“约束已执行”。

## 当前系统剩余 CLI 依赖

| 位置 | 当前用途 | 后续处理 |
| --- | --- | --- |
| AppCore `git_service.rs` | stage、unstage、hunk apply、分支切换/创建、commit、push、fetch、pull 与批量写入 | 本地写操作迁移到共享 SDK 边界后删除对应 CLI runner；保留 DTO、权限、风险检查及缓存失效 |
| builtins `git_tools.rs` | `git_commit` 的 add、提交前 patch 检查和 commit 仍是命令 | 保留工具名，整体迁移执行及暂存后扫描，不只替换最后一条 commit |
| builtins `worktree_tools.rs` | 会话 worktree 创建、状态检查、退出和清理 | 改为 SDK 原语并保留租约、归属、脏文件与未交付提交保护 |
| subagents `worktree.rs` | 子代理 worktree、临时索引快照、merge-tree、commit-tree、update-ref 与清理 | 复用既有 WorktreeProvider，迁移并验收完整流程，不增加第二个生命周期服务 |
| codegraph `lib.rs::git_head_commit` | 仍用 `git rev-parse HEAD` 记录索引版本 | 改为 SDK 查询，消除这一剩余本地只读依赖 |
| AppCore `doctor.rs::check_git` | 检查 git.exe 并建议安装 Git | 分离“原生仓库能力”和可选外部 Git 能力，避免无 Git 时把已可用的 SDK 判成缺失 |
| 远程/受限执行器的 `read_git` 兼容路径 | 在目标执行环境中运行 Git，保持远程与沙箱视图 | 不能直接删除并改读宿主机；需目标环境 SDK 执行能力或明确保留兼容执行 |

搜索还找到大量测试夹具和权限分类里的 Git 字符串；它们不等于重复的生产后端。
`ReadRequest::display_command()` 目前只是展示，宿主 SDK 不会执行该字符串。
GitHub `gh`、任意 bash 里的 `git ...` 也不因 SDK 接入就自动变成 SDK 操作。

## 建议迁移顺序（方案，尚未实现）

1. 保留 `git_status`、`git_diff`、`git_log`、`git_commit` 等工具入口；本地入口逐步统一
   调用已有 SDK 服务。模型应获知本机可用的是原生 Git 工具，避免没有 git.exe 时继续写 bash git 命令。
2. 优先补齐本地指定文件暂存/取消、提交、分支和 checkout；复用现有审批、secret guard、
   GitContextMutation 与 UI DTO。明确作者/提交者来源，不再依赖拼接 shell 字符串。
3. hooks、提交签名、自定义 filters/LFS 等要有明确能力策略：已支持的执行，未支持的说明原因并阻止
   声称等价的操作，不静默跳过。外部 hook、签名程序或凭据助手也可能需要单独安装，不能承诺全都零依赖。
4. 统一普通会话和子代理 worktree 的 SDK 实现，保留隔离、恢复及集成队列设计；消除 codegraph/doctor
   的剩余依赖。各功能验收通过后删除对应 CLI 实现，而不是设置一个兜底命令服务掩盖能力缺口。
5. 再启用并验收 HTTPS/SSH、凭据存储、证书、代理、agent 和取消等网络能力。
   本轮 `Version::https()`、`Version::ssh()` 实测均为 false；本地 bare 传输成功不代表已支持 GitHub 登录和公网 push。

最终可实现的承诺是：**用户未安装 Git，也能用本系统的原生能力管理本地标准 Git 仓库。**
远程服务器、沙箱、第三方 CLI 和高级外部工具需要各自明确的能力边界，不应扩大成“系统所有 Git 场景都已零依赖”。

## 查证来源与未验收范围

- [libgit2 v1.9.7 README](https://github.com/libgit2/libgit2/blob/v1.9.7/README.md)：Git 核心方法的可链接实现。
- [固定版本 Repository API](https://docs.rs/git2/0.21.0/git2/struct.Repository.html)：config、signature、commit、checkout、worktree 等原语。
- [固定版本 Config API](https://docs.rs/git2/0.21.0/git2/struct.Config.html)：配置查找与优先级。
- [固定版本 Cred API](https://docs.rs/git2/0.21.0/git2/struct.Cred.html)：凭据回调/助手与本地仓库身份是不同能力。
- 已下载源码 `git2-0.21.0/src/{repo,config,signature,cred,opts,version}.rs`；
  vendored libgit2 的 `repository.c`、`config_file.c`、`signature.c`。
  其中命名 credential helper 的实现可拼接 `git credential-...` 并启动外部命令，不能视作纯内置能力。
- 搜索服务两次返回 503，随后直接 HTTPS 获取官方 libgit2 README、官方指南与 docs.rs 页面成功；
  原始页面仅存 D 盘 `target/git-sdk-probe/research/`。

未验收 macOS/Linux、公网 SSH/HTTPS、真实签名器、GCM、LFS、自定义过滤器、全部系统配置位置及完整
生产迁移。没有运行生产 workspace/Tauri 构建：本轮未改变其源码、接口或依赖，独立测试工程已编译和回归。
