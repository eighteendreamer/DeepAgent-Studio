# Harness P4.3 首轮工具说明与标题输入预算

2026-12-19。对照 [P4.2 审计](2026-12-19-harness-tools-p4-2.md)（`955243f9`），复用相同的[本地 SDK 回环测试](../../crates/deepagent-app-core/tests/harness_registry_run/first_input.rs)。模型响应由合成 SSE 提供，未连接外部模型。两种构建、三种协议各 7 个场景，共 42 组。逐组对照后，工具名称集合相同，主请求的公共预算估算均下降 1,397 Token。

## 工具说明

扩展配置挂载知识库、项目地图、定时任务、Office 和一个合成 Skill。开发者权限、Auto 搜索、新会话输入“你好”时，首轮 35 项工具保持可见。主请求估算 **10,688 → 9,291**，下降 13.1%。其中工具定义 **8,798 → 7,401**，下降 15.9%。固定指令 1,096、动态上下文 782、消息区 12 均未变。真实桌面插件、技能目录、工作区配置和模型计量口径会改变结果。

| 项目 | Responses | Chat Completions | Messages |
| --- | ---: | ---: | ---: |
| 整个工具数组 | 8,684 → 7,287 | 8,798 → 7,401 | 8,544 → 7,147 |
| [task](../../crates/deepagent-builtins/src/task_tool.rs) | 1,467 → 1,023 | 1,470 → 1,027 | 1,463 → 1,019 |
| [bash](../../crates/deepagent-builtins/src/bash_tool.rs) | 1,109 → 512 | 1,112 → 515 | 1,105 → 508 |
| [todo_write](../../crates/deepagent-builtins/src/todo_tool.rs) | 710 → 353 | 713 → 356 | 706 → 349 |

表中按协议对紧凑 JSON 使用项目混合文本估算器。整数组独立计量，逐项取整后会有差异。三项顶层说明正文合计从 2,224 降到 854。合成角色列表下的回归测试要求三项正文合计不超过 1,300，给后续说明调整预留空间。实际角色列表可更长，运行时不会截断工具说明。

保留任务委派边界、并行与取消、外部 CLI 审批、Git 安全、Windows 命令、待办状态机和用户明确要求跳过验证时的处理。远程交互终端说明、参数定义、执行与权限代码未改。模型可见说明发生变化，已有会话可能遇到工具前缀更新和缓存重新建立。自动化测试未测量真实模型选择率。

## 按需加载评估

用 Responses 关闭搜索时捕获的定义，将当前延迟项与下列四个候选组成测试目录。用现有 ToolSearchTool 对名称、说明、参数建立索引，不额外附加来源标签。按 loaded 第一项评估，未调用候选工具。

| 候选 | 英文命中 | 中文未命中首位 |
| --- | --- | --- |
| enter_worktree | create isolated worktree | 创建工作树 |
| exit_worktree | end worktree session | 退出工作树 |
| session_search | search prior sessions | 搜索历史会话 |
| plan_execute | plan subtasks | 规划子任务 |

在带和不带 Office 的目录中，按精确名称 select 均命中四项。这四个定义在 Responses 中合计约 753 Token，尚未扣除新增目录说明和发现轮次。中文直搜存在漏选风险，工作树退出还承担活动会话的收尾操作。因此保留当前可见性和 Auto 门槛。样本只说明这些具体查询的结果，无法推广到所有模型或语言。

## 标题调用

[标题生成](../../crates/deepagent-app-core/src/session_title.rs)沿用原有的前三条非空用户消息范围，从[文本历史](../../crates/deepagent-app-core/src/input_runtime.rs)借用内容，避免另行复制完整会话。事件存储仍读取会话，导出仍使用全量文本。标题只使用用户及助手文本，排除首条用户消息前的助手内容。

本地设计按 Unicode 标量值限制摘录，每条用户消息各保留至多 240 个字符，助手摘录合计最多 128 个字符（含助手角色标签和换行）。截断标记占用相应额度。即使首个助手回答很长，后续两条用户目标仍有独立空间。长消息末尾的具体目标可能丢失。这是摘录长度限制，无法承诺不同分词器下的固定 Token 数。标题输出上限仍为 48 Token，主请求输入、输出、账本和手动改名优先级保持原有逻辑。

| 助手样本 | Responses | Chat Completions | Messages |
| --- | ---: | ---: | ---: |
| 13 个 ASCII 字符 | 138 → 138 | 149 → 149 | 144 → 144 |
| 12,800 个 ASCII 字符 | 3,335 → 164 | 3,346 → 175 | 3,341 → 170 |

长回答样本先在旧实现触发预算断言，改后均低于样本回归阈值 220。表内统计独立标题请求的紧凑 JSON 估算，不计入主请求，也不能直接用于计费。

## 复现

```powershell
cargo test --offline -p deepagent-app-core --features web,runtimes --test harness_registry_run -- --include-ignored --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web --test harness_registry_run p42_ -- --include-ignored --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web,runtimes --test kernel_v2_e2e -- approval session_title_usage tool_search
cargo check --offline --workspace --tests
cargo test --offline --workspace --lib --no-fail-fast
```

常规与矩阵注册表测试共 16 项通过，web 构建的两个 P4.2 测试通过，标题与审批等内核集成测试 19 项通过。Builtins 独立运行的 8 个集成测试目标共 40 项通过。Windows 本机使用已有的 OpenSSL 静态库，链接器报告缺失调试符号及默认库冲突警告。

工作区测试目标编译检查通过。35 个库的测试合计 4,786 项通过、65 项忽略、3 项失败。失败均为 Windows 创建符号链接夹具时缺少特权（系统错误 1314），与 [P4.1](2026-12-19-harness-tools-p4-1.md) 一致。SSH 测试使用 Git Bash。构建盘剩余约 6 GB，独立集成测试只执行本轮相关目标。改动文件通过 rustfmt 和 git diff --check，工作区格式检查仍有 17 个既有文件不符。
