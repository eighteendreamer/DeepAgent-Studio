# 子代理管理 P3：真实发行版与桌面验收

本轮在用户授权下，将五类 CLI 临时下载到 D 盘 `target/agent-cli-p3-accept/`，不进行全局安装、不改变系统 PATH。只运行版本查询、ACP initialize 和 session/new，不发送 session/prompt、不执行模型任务、不代为登录。`session/new` 成功只证明会话初始化能力，不代表模型账户、余额或工具执行已经验收。

## 真实发行版

| CLI | 验收版本 | ACP v1 initialize | session/new |
| --- | --- | --- | --- |
| Gemini CLI | 0.72.0 | 通过 | 需要认证，`-32000` |
| Qwen Code | 0.29.3 | 通过 | 需要认证，`-32000` |
| Kimi Code | 2.9.0 | 通过 | 需要认证，`-32000` |
| Grok Build | 1.0.100 | 通过 | 需要认证，`-32000` |
| MiMo Code | 0.1.18 | 通过 | 通过；声明 model/mode 配置选项 |

五类发行版随后使用 `protocols/release_tests.rs` 再次验收：固定的生产 launch recipe、同一个受限 JSONL transport、官方 Rust SDK 和 Windows ProcessJob，全部通过。验收用例明确忽略默认执行，只有设置 `DEEPAGENT_ACP_RELEASE_ROOT` 并显式选择该测试才启动下载的 CLI；没有 session/prompt 或 authenticate 分支。

来源：Gemini、Qwen、Kimi 使用上游仓库 package.json 确认的官方 npm 包；Grok、MiMo 使用官方安装脚本中的版本指针和 Windows 下载 URL。没有执行全局安装脚本。只把下载校验值和机器路径保留在忽略的 target 中，不把账户信息或日志提交仓库。

## 发现与修复

官方默认安装位置与旧规则不一致：Grok 使用 `~/.grok/bin`，当前 Kimi 使用 `~/.kimi-code/bin`，MiMo 使用 `~/.mimocode/bin`。旧规则缺少这三处，安装后未加入当前进程 PATH 时会漏探测。

先将目录发现逻辑拆成可传入目录列表的同一实现，加入真实目录结构回归；红阶段得到空结果，期望为三类 CLI，证明确有遗漏。随后补齐目录，保留原有兼容目录、canonicalize 去重、候选数量与探测并发上限，不新增后台扫描入口，也不自动启用任何 CLI。

进一步用临时 PATH 调用生产发现器时，Gemini 0.72.0 的安装文件被找到，但 3 秒版本探测没有通过。直接测量 Node 启动约 2.52 秒，npm cmd 启动约 2.26 秒，尚未包含生产发现器使用的 PowerShell 与并发冷启动开销。这不是认证／ACP 连接错误：版本查询本身需要加载整个 agent CLI。将此管理操作的单项预算调整为 8 秒，仍保留 30 秒总截止、四路并发及取消回收，不改 node/python 等基础运行时的探测预算，也不增加模型热路径探测。发行版发现验收增加显式的期望 CLI 列表断言，避免仅打印“探测失败”却把整个验收判为通过。

## 并发测试

原有并发回归再次复现同样五项失败；剔除大型 tokenizer 测试后仍有四项，因此没有把原因简单归为某一个大用例。

这些测试通过短暂的真实时间限制判断取消／恢复的执行顺序，容易把并发 fixture 准备的墙钟耗时当作被测 deadline。五项测试改用 Tokio 的暂停时钟，保留原时间预算及终态断言；CLI fake backend 的启动等待改为 Notify，避免暂停时钟下用 yield 循环导致时钟永不前进。只在 AppCore dev-dependencies 开启 `tokio/test-util`，不修改生产超时或运行权限。

依据为锁定的 Tokio 源码 `time/clock.rs`：暂停时间仅控制 Tokio Instant；runtime 空闲时会推进到下一计时器，而 spawn_blocking 运行期间会抑制自动推进。真实子进程回收验收继续使用真实时钟。

修改后默认并发的完整 subagent_runner 两轮均为 60 通过、0 失败、1 原有 H-114 忽略，约 47.68 秒／46.27 秒。第一轮还与另一份 Rust 编译重叠。没有通过串行运行、扩大既有用例时间预算或删除断言使结果变绿。

## 桌面

在现有数据库和现有 Tauri 上运行 Playwright 验收，未创建对话或调用模型。首轮确认：七张 CLI 卡片、名称搜索、已安装筛选、开关写入及恢复均正常；开关完成约 116ms，连续三轮页面切换合计约 645ms，没有触发 agent_cli_status 或 agent_cli_refresh。手动刷新约 6.02 秒，完成后界面自动更新，全部开关保持原值，无 pageerror。

普通桌面自动化工具初始化两次失败（运行目录错误），改用仓库既有的 WebView2／Playwright 验收方式。用户明确允许临时重启与本机调试端口；截图、诊断和脚本只存 target。

修复后的新 Tauri 可执行文件已通过 `cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 构建。最后一次“带本机调试端口启动新程序并复测”被自动审批审查拒绝，仅返回 `blocked by policy`，没有更具体原因，因此不声称新二进制的最后一轮界面复测完成。随后已恢复不带调试参数的普通启动。首轮真实界面验收通过，前端本轮未修改。

## 底层验证结果

- CLI 底层 19 项通过；新增官方发行版测试默认忽略，显式启动后五类 CLI 全通过。
- subagent_runner 默认并发完整回归 60 项通过、1 项既有 H-114 忽略；两轮通过，重复不计数。
- 目录／查询／执行集成 22 项通过；本机发现用例显式运行通过，加入临时 PATH 的五类发行版全部通过版本探测，所有 CLI 保持禁用。
- 合成 CLI 进程验收 2 项通过，覆盖七种启动配方及取消／超时／future 丢弃后的进程树退出；仍使用真实时钟。
- 共 105 项不同的相关 Rust 测试通过。另有前端状态／路由测试 6 项通过；`cargo fmt --all -- --check`、暂存 diff 检查通过。

测试和构建使用单 job。曾因同时编译两个图导致可用提交内存降至约 5.5GiB，主动终止本轮自己的 Tauri 构建、保留已完成产物，改为测试结束后再恢复；没有终止用户其他应用。全仓 workspace、全特性 clippy 本轮没有执行，不声明全仓门禁通过。

## 验收边界

真实账号的模型响应、工具审批、真实任务取消与模型选择仍需相应 CLI 登录／配置后验证。本轮用户选择先验证版本和握手，所以没有继续发送模型请求。安装／卸载管理、非 Windows 执行后端和 CLI 原生恢复仍属于后续阶段。
