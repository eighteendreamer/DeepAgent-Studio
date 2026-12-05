# Git SDK P2：凭据、SSH、恢复与最终集成

## 范围与入口

接续 `e8d41cc7` 的原生安全快进 pull，本批实现 Git 设置中的仓库身份、
HTTPS／SSH 凭据、主机指纹确认、合并队列与恢复治理。只涉及 Tauri，未修改 GPUI。

标准本机 Git 操作仍复用 `deepagent-workspace::git_sdk`，不要求安装 Git CLI。
用户已有 Git 分层配置仍由 libgit2 读取，身份保存到仓库配置，秘密保存在现有
`SqliteSecretStore`，不写入 Git URL、Git 配置、队列文档、日志或命令参数。
无受管凭据时保留此前的可选 Git CLI 认证兼容路径，不把失败的受管凭据换成另一身份。

主要入口：

- 设置 → Git → 身份与认证：仓库身份；各 remote 的拉取／推送认证。
- 设置 → Git → 合并与恢复：按顺序生成候选、查看差异、人工确认指定版本合并。
- 同一区域：中断 checkout、失去执行者的 DAG 锁、旧 detached worktree 迁移、
  已发布成果目录清理与已合并引用回收。

## SSH 的实际兼容问题

固定版本为 git2-rs 0.21.0、libgit2 1.9.7、libssh2-sys 0.3.4。
本地源码证实 Windows 默认 WinCNG 后端的 `LIBSSH2_ED25519` 为 0。
真实 Ed25519 服务器验收先在主机密钥协商处失败，随后切换到静态 OpenSSL 后端，
相同验收通过。HTTPS 仍使用 Windows 原有 TLS 校验路径。

Windows 源码构建因此需要完整 Perl 和 MSVC；构建产物静态携带加密库，
终端用户不需要 Git、Perl 或单独的 OpenSSL 安装。本机验收先编译 OpenSSL 3.6.3，
后续构建复用 D 盘相同静态产物，未修改全局 PATH 或用户 Git 配置。

`git_ssh_acceptance` 使用随机 Ed25519 host/user key、回环 russh 服务端及独立的
Windows named pipe Agent。只有参考服务端使用绝对路径 Git 来提供 Git wire protocol；
生产网络 worker 的 PATH 为空。验收覆盖：

1. 观察主机指纹，不认证、不执行远程命令。
2. 错误指纹在认证／命令前被拒绝。
3. 私钥认证后实际 push／fetch。
4. Agent 模式实际向独立管道请求签名并完成 fetch，不触碰系统 Agent。

凭据按 common Git dir、remote 名与完整 endpoint 隔离。旧 HTTP JSON 可读取；
保存时空秘密保留原值，但换用户名、endpoint、私钥或认证模式不会任意复用秘密。
从存储加载的 SSH 配置在传给 transport 前再次验证，主机指纹不匹配不走认证回退。

## 合并边界（本地设计）

Git SDK 提供对象、引用、三方合并与 checkout；它不提供本项目的 DAG 交付状态机。
因此队列是对现有 DocumentStore 的有界业务投影，不新建 RunStore、运行事件表、
审批中心或命令执行器。

- DAG 全部成功后将不可变输出版本入队，不改主目录；失败时保留源目录与版本。
- 每个仓库用 OS 锁串行处理交付；DocumentStore CAS 防止覆盖并发更新。
- 活跃队列最多 128 项，每项最多 128 个输入、16 次候选准备；读取有 1 MiB 上限。
- 以当前工作分支的精确 HEAD 为基线，在独立 detached worktree 三方合并输出。
  同文件不同位置可以组合；同位置冲突保留两边，并返回最多 32 个文件路径。
- 分支变化后旧候选失效，需重新生成、审阅。候选新增文件、内容或暂存变化也拒绝合并。
- 人工确认绑定一个完整 commit OID；模型没有可自行批准合并的工具。
  候选更新主分支复用 pull 的同一安全快进 checkout 边界。
- 准备意图、候选名称与 `merging` 状态在文件操作前持久化。引用更新与数据库更新之间
  崩溃时，可根据持久候选及实际可达性核对，避免再次盲目合并。
- 已完成项可清理候选，再以原子 CAS 归档；源输出引用不会因归档被删除。

**人工审阅不是自动编译／测试的证明。** 队列没有新增绕过权限／沙箱的测试进程入口，
也不接受前端 `passed=true` 当验证证据。业务语义仍需项目本身的测试与审阅；
文本无冲突不等于语义正确，界面和模型返回文本均明确区分。

## 恢复与清理（本地设计）

pull 与集成共用写前 journal。journal 存在时普通 SDK 写操作停止；恢复只核对完整旧态
或完整新态，不 reset 用户文件。混合 checkout、用户新增编辑、未知 Git 操作保留现场。

除了异常返回，还用子进程直接退出、不执行析构，分别复现 journal 后、checkout 后、
引用提交后的中断。这个测试揭示了真实崩溃残留 `HEAD.lock` 的问题。
Windows 恢复记录并校验本次引用锁的 volume/file ID 与创建时间，通过独占于写入／替换的
文件 handle 删除同一对象；替换成同内容的新锁也必须拒绝。不会按文件名或锁龄批量删除。
该恢复还包括 pull 持有的 upstream 锁。

不在已记录边界内的未知／部分写入锁、损坏 journal、仍活跃的外部 Git 操作需人工检查。
非 Windows 平台尚未实机验收，残留引用锁采取保留策略，不宣称已覆盖其自动崩溃恢复。

DAG 执行使用 OS lease 加原有 durable worktree 锁。进程退出后 lease 释放，durable 锁仍保护
目录；恢复既核对存储中的活跃子代理，也尝试取得 lease。用户自设锁不被解锁。
旧 worktree 仅在显式选中后核对路径、common dir、detached HEAD 与指定版本，再写归属标记；
不扫描认领其他目录、不修改文件或 index。

成果引用回收要求源目录已安全移除、当前分支仍可达该精确输出，并在引用事务锁内 CAS 删除。
未合并输出、独立暂存、ignored 数据、发布后新编辑都会保留。候选清理失败与合并结果分开显示。

## 验证记录

本轮 TDD 失败证据与构建日志位于 `D:/DeepAgent-TestTemp/git-p2-completion/`，不提交。
浏览器截图位于 `apps/desktop/target/git-settings/`，不提交。

- SSH 配置、连接设置、候选集成、执行锁恢复、旧目录迁移：先验证 API／行为缺失，再实现。
- 进程直接退出验收先复现残留 HEAD.lock 阻塞，再复测恢复与外来锁保留。
- SDK 完整测试：97 通过、2 默认忽略；其中公开 HTTPS 另行显式执行。
- 真实 SSH：主机观察、错误 pin 拒绝、Ed25519 key、Agent 签名、push/fetch 通过。
- React/shadcn 浏览器交互：身份刷新、秘密不回显、空秘密保留、指纹确认、取消审阅、
  指定 OID 合并、720px 布局无页面横向溢出，通过。
- `pnpm build` 完整门禁与 Vite 生产打包通过；使用现有可用 Node，未替换项目依赖。
- Tauri Rust `cargo check` 通过。
- `cargo check -p deepagent-app-core --tests` 的正常库编译通过，但整条命令被已有独立测试
  `tests/computer_control_all_apps.rs` 缺少 Fixture／CountingGate／PermissionPreset 等导入阻塞。
  未修改该非 Git 测试文件，不能把此项报告成全量通过。

最终补充验证：

- `cargo test --workspace --lib --exclude async-openai-macros --offline -j 1 git_ --no-fail-fast`：
  36 个测试程序、55 通过、0 失败。这是 Git 过滤回归，不是 workspace 全量通过。
- 最终 `cargo test -p deepagent-app-core --lib --offline -j 1 git_`：28 通过，0 失败。
- 最终队列生产源码还以独立测试 manifest 直接 `#[path]` 引用执行：1 通过。
  同一测试覆盖跨进程读取候选并合并、引用更新后数据库恢复、冲突路径、归档与归档后重放去重。
- `cargo test -p deepagent-persistence --lib`：261 通过；随后 Windows 路径归一化更改，
  以 `subagent_store` 定向复测 4 通过（含大小写、正反斜线、extended path 的活跃执行检测）。
- 子代理 crate 全套 `cargo test -p deepagent-subagents --lib --offline -j 1`：25 通过。
- 最终 CLI `cargo check -p deepagent-cli --offline -j 1` 通过。
- SDK `cargo clippy --all-targets --all-features -- -D warnings` 通过；最终队列源码独立
  acceptance manifest 的严格 Clippy 同样通过。
- `cargo fmt --all -- --check` 通过；Tauri `lib.rs` 保留了不属于本任务的原有格式，
  没有为了格式门禁提交其无关区域变动。
- 最终 Tauri `cargo check` 通过；桌面 debug 可执行文件构建通过。
- 最终前端完整 `pnpm build` 通过；最后的审阅提示／成果入队改动再次经 TypeScript、Vite
  打包与真实组件浏览器交互通过。预览截断、非 Git 目录空状态均有先失败后通过的测试。
- computer-use 实机启动／重启现有数据的 Tauri，进入设置 → Git，复现并验证非 Git
  项目空状态；未在真实用户仓库写凭据、初始化、合并或删除。真实有凭据仓库的 UI
  写入操作由合成数据浏览器用例与 Rust 真实加密存储／SSH 测试分层覆盖，不称作生产账号验收。

构建提示保留：静态 OpenSSL 调试符号路径出现 LNK4099，部分既有测试出现 LNK4098，
以及原有重复 `#[path]` 属性警告；本批命令均按实际退出结果记录，没有隐藏这些警告。

P2 的本轮功能实现与 Windows 标准仓库验收已交付。以下仍是明确能力边界，不能称为完成：
自动为任意项目签发构建／语义验证证据；真实用户生产远端账号验收；非 Windows 平台实机矩阵；
LFS／external filters／submodule 等此前已明确拒绝的操作。最终集成采用人工审阅策略，
没有以延长超时、强制 checkout 或自动选边来掩盖冲突。
