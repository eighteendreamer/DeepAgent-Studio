# P5 后续：命令输出采集边界

本次继续处理 P5 清单第一项。独立画布与原有未提交改动不参与修改。SDK 夹具迁移、Session 并发锁、环境类失败仍是后续工作，不能用本次输出采集回归代替。

## 根因与复现

旧 `SystemExecutor::run_process_controlled` 在两个 `Arc<Mutex<Vec<u8>>>` 中完整累积 stdout/stderr；命令返回后工具预算再次序列化完整结果。因此，即使模型上下文最终只见预览，执行阶段内存仍然随输出增长。

先新增 4MB 真实 PowerShell 输出回归：要求保留 HEAD / TAIL，返回 stdout 小于 70KB。旧实现实际失败，日志 `target/p5-capture-baseline.log` 报 `stdout grew with command output`。没有通过放宽阈值或跳过测试来修复。

## 设计边界

- 参考本地 Codex `utils/head-tail-buffer` 的稳定头部 / 滚动尾部设计。本地实现独立编写；原文落盘与发布方式属于本地设计，原因是现有 artifact 需要完整结果。
- 每个本机直接执行流保留的原始字节最多 64KiB（一半 head、一半 tail），另有定长 I/O 缓冲和省略标记。这是执行采集上限，与模型 token 预算分离，不新增 UI 配置。
- 完整原始字节持续写入拥有生命周期的临时文件；结束时用有界缓冲转写为 UTF-8 JSON，处理跨块多字节字符及无效字节，语义与原来的 lossy UTF-8 一致。
- JSON artifact 保持多行格式，使按行读取执行事实不会被单行完整输出吞没。完整 stdout/stderr、exit_code、timeout/cancel 事实保留；命令参数仍由原有 tool call 历史持有。
- `CapturedCommand` 在原有执行器上携带有界结果与暂存文件。默认实现保持自定义 / 远程执行器原有隔离策略；没有绕过选定后端。
- `ToolOutput.staged_output` 是非序列化的宿主所有权，不是任意 JSON 中的 `saved_path`。runtime 通过已有发布和索引路径复制、计算 SHA-256，不把原文重新读入内存。
- runtime 环境包装器和 Direct sandbox adapter 显式转交所有权。普通工具的预算转换仍使用同一个 bounded preview renderer；既有 artifact GC 不变。
- 原文暂存文件随最后一个所有者回收；进程 future 被丢弃时会中止其管道 reader。索引失败时清空 artifact_id / saved_path，不能给模型悬空引用。
- `ToolOutput` 增加了 Rust 源码字段，仓内构造点同步；序列化边界跳过该字段，UI / 模型 / 客体 JSON 不增加文件路径或原文。复用仓内既有 tempfile 版本，没有新增外部库版本。

## 当前验证

| 范围 | 已观察结果 |
| --- | --- |
| 旧实现 4MB 回归 | 实际失败，证明内存返回面随输出增长 |
| 首轮 bash / capture 专项 | 32 通过，含实际进程、head/tail、UTF-8、取消、超时、后台子进程、reader 回收 |
| 首轮 runtime / tools 库回归 | runtime 536 通过、3 原忽略；tools 32 通过 |
| AppCore 生产库检查（keychain / web） | 通过 |
| 首轮 AppCore P5 | 2 通过、1 失败；定位为暂存 JSON 单行破坏 range read，已恢复多行，保留原断言复测 |
| 最终 bash / capture 专项 | 33 通过；新增超时后完整输出与结构化事实回读 |
| 最终 AppCore P5 | 3 通过，真实工具经 RuntimeCommandExecutor / Direct adapter / pipeline，包含原文 artifact 与范围读取 |
| 相关四 crate 严格 Clippy | 通过，没有放宽 lint |
| tools 暂存文件所有权回归 | 最终 33 通过；验证最后一个所有者释放后回收临时文件 |
| Tauri 桌面后端 `check --bin deepagent-desktop --offline -j 1` | 通过；使用包级 debug=0，未运行新桌面二进制 |
| workspace 库回归 `test --workspace --lib --offline --no-fail-fast -j 1` | 35 个目标，4,594 通过、72 失败、65 原忽略，exit 101 |

这次 workspace **仅运行库测试**，不能与此前 310 个完整目标的 402 项失败直接比较。72 项包括 AppCore 68 项、builtins 的 3 项符号链接权限失败及 SSH 的 1 项本地 Bash 失败；runtime 536 通过、3 原忽略，tools 33 通过。Session 本次 27 项通过，但并发锁根因未修，不能认定已经解决。未重跑全部集成测试、三协议真实 API 矩阵或新桌面的实机交互。

扩大并发回归时，P5 的短命令进入执行器后撞到既有 10 秒预算，实际返回约 18 秒。测试把 RuntimeBroker 的 Node / Python / Java 环境探测算入了命令执行计时，且未隔离 probe cache。随后仅调整测试准备：使用临时运行时候选目录和独立 state root，在启动采集计时前预热环境；不修改生产超时，也不放宽原 10 秒执行预算、15 秒返回断言或 20 秒超时命令。预热耗时 5,278ms，最终 P5 专项 3 项通过，17.14 秒。

最后重新运行完整 AppCore 库测试（包含并发测试，未包括后续的旧 SDK 夹具迁移）：1,758 通过、66 失败、44 原忽略，329 秒，exit 101。真实命令 P5 用例在这次全库回归中通过；其余失败仍需处理。不能以专项通过替换原失败记录，也不能用这次单 crate 结果回写前述 workspace 计数。

脱敏证据保留在 `target/p5-capture-*.log` 和 workspace summary JSON；截图、数据库、完整命令输出和临时文件不提交。

## 明确未覆盖的执行路径

本次根因修复针对本机 `SystemExecutor` 及其正式 Direct 调用链。Sandboxie / Windows Sandbox 的文件收集和 SSH 底层采集仍有各自边界，默认适配保持现有行为；本次不能宣称所有远程和沙箱输出都已完成同等内存验收。旧 `CommandOutcome` 调用方得到的是有省略标记的有界文本，完整结果由新的 `run_captured` 工具调用路径发布。

取消 / 超时在 `SystemExecutor` 内产生的结果包含结构化事实和已捕获原文；上层强制丢弃整个工具 future 的既有终态协议并没有在本次重写。
