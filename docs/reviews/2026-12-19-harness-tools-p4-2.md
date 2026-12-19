# Harness P4.2 首轮工具与标题请求审计

2026-12-19，生产代码基线 `a62da883`。扩展配置在 Auto 模式下，首轮请求的本地预算为 **10,688 Token**，其中工具定义占 **8,798 Token（82.3%）**。前五个工具占 Responses 工具数组估算的 47.9%。单独切换到 Enabled 无进一步收益。

## 样本和口径

[离线用例](../../crates/deepagent-app-core/tests/harness_registry_run/first_input.rs)从 ChatService 开始，使用项目注册表、真实工具注册、运行时和协议 SDK。三个协议各跑 7 组，两种编译配置共 42 组。每组使用独立临时工作区、合成凭据与数据库，新建空会话，输入“你好”。本机回环服务模拟模型的 SSE 回复。主请求完成后显式调用一次会话标题入口。未调用外部模型、执行工具或使用真实项目与会话数据。

- 基础配置启用 web，提供一个合成 Skill、一条自定义指令和一个文件名标记。扩展配置另挂载知识库、项目地图、定时任务，在 runtimes 构建下还挂载 Office。未挂载外部 MCP、远端执行和桌面端专有服务。
- 主表取模型回复前第一条含工具且无历史 Usage 的 ContextUsage。按[公共分项计量](../../crates/deepagent-context/src/meter.rs)统计相同的逻辑请求。运行环境和路径变化可使估算小幅浮动。
- 工具明细按实际发到回环服务的各协议 JSON 分别计量。使用[混合文本估算器](../../crates/deepagent-context/src/tokenizer.rs)对紧凑 JSON 计数。单项独立取整，求和与整数组估算存在细微差异。标题也按紧凑请求体估算，包含协议字段。以上数字均不能当作供应商账单，不能与旧会话的实际 Usage 直接相减来计算优化幅度。
- [P4.1](2026-12-19-harness-tools-p4-1.md) 的大目录基准使用合成工具集和短指令，适合比较目录随规模增长的增量。这里测的是包括宿主内置工具在内的首轮开销。

## 首轮分解

除标明外使用 developer 配置，三协议的公共预算一致。以下扩展配置包含 Office。

| 环境 | 搜索 | 首轮工具数 | 工具定义 | 固定指令 | 动态上下文 | 消息区 | 合计 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 扩展 | Auto 或 Enabled | 35 | 8,798 | 1,096 | 782 | 12 | 10,688 |
| 扩展 | Disabled | 53 | 11,230 | 1,096 | 567 | 12 | 12,905 |
| 基础 | Auto | 39 | 8,799 | 1,096 | 567 | 12 | 10,474 |
| 基础 | Enabled | 33 | 8,376 | 1,096 | 764 | 12 | 10,248 |
| 扩展，read_only | Auto | 35 | 8,798 | 1,096 | 837 | 12 | 10,743 |

[Auto 判定](../../crates/deepagent-app-core/src/tool_manifest.rs)对权限范围内可延迟的工具累计名称、说明、参数 JSON 的字符数，使用[默认阈值](../../crates/deepagent-app-core/src/settings.rs) 8,000 字符。该阈值与 Token 数是两个单位。

- 扩展配置延迟 19 项，增加 1 个 tool_search 入口。相比关闭搜索，工具定义减少 2,432 Token，动态说明增加 215，首轮净减少 2,217（17.2%）。去掉 Office 后，Auto 为 10,683，关闭为 12,245。
- 基础配置下 Auto 直接发送 7 个代码图谱工具。强制开启后，扣除发现入口和动态说明的开销，净减少 226。若实际任务需要检索，额外请求可能抵消节省。
- read_only 与 developer 在样本中暴露相同的 35 项定义。[主运行的工具可见性](../../crates/deepagent-app-core/src/tool_runtime.rs)以 developer 权限集为起点。执行时另有审批和沙箱检查。本用例仅验证可见性，不能据此判断写入能否执行。
- 自定义指令、快照、Skill 目录结束标签、合成技能 ID 和用户输入在主请求中各出现一次。技能正文、目录树标记文件、工作区结构段均未出现。[工作区上下文](../../crates/deepagent-app-core/src/system_context.rs)在历史出现探索工具调用后才具备注入条件。[Skill 工具说明](../../crates/deepagent-builtins/src/skill_tool.rs)还引用了两次目录起始标签，只数起始标签会误报重复。

## 独立的标题请求

[标题生成](../../crates/deepagent-app-core/src/session_title.rs)从[文本历史](../../crates/deepagent-app-core/src/input_runtime.rs)读取用户和助手消息，遇到第 3 条非空用户消息后停止。当前没有逐条长度或总输入长度上限。48 Token 只限制标题输出。以下两组的主请求相同，仅改变模拟助手回复。

| 助手回复 | Responses | Chat Completions | Messages |
| --- | ---: | ---: | ---: |
| 13 个 ASCII 字符 | 138 | 149 | 144 |
| 12,800 个 ASCII 字符 | 3,335 | 3,346 | 3,341 |

长回复的 3,200 组四字符标记完整进入标题。三协议的标题请求均没有工具定义、自定义指令、运行快照或合成技能 ID。此实验说明长文本能放大标题请求，不能单独证明旧会话标题开销的原因。

## 逐项工具估算

扩展配置下的首轮工具数组整体估算依次为 8,684、8,798、8,544 Token。最右列按解码后的顶层 description 正文单独估算，已包含在工具定义中。其余部分包括参数、字段说明、名称及协议封装。

| 工具 | Responses | Chat Completions | Messages | 其中说明正文 |
| --- | ---: | ---: | ---: | ---: |
| `task` | 1467 | 1470 | 1463 | 831 |
| `bash` | 1109 | 1112 | 1105 | 878 |
| `todo_write` | 710 | 713 | 706 | 515 |
| `skill` | 451 | 454 | 447 | 336 |
| `read_file` | 423 | 426 | 419 | 339 |
| `ask_user_question` | 363 | 367 | 359 | 96 |
| `plan_execute` | 292 | 295 | 288 | 220 |
| `memory_write` | 276 | 279 | 272 | 94 |
| `grep` | 263 | 266 | 259 | 68 |
| `edit_file` | 242 | 245 | 238 | 153 |
| `snip_history` | 224 | 227 | 220 | 124 |
| `multi_edit` | 220 | 223 | 216 | 133 |
| `move_path` | 180 | 183 | 176 | 112 |
| `web_search` | 178 | 181 | 174 | 65 |
| `exit_worktree` | 176 | 180 | 172 | 69 |
| `tool_search` | 172 | 176 | 168 | 81 |
| `exec_command` | 157 | 160 | 153 | 68 |
| `apply_patch` | 153 | 156 | 149 | 88 |
| `session_search` | 153 | 157 | 149 | 38 |
| `write_stdin` | 143 | 146 | 139 | 52 |
| `write_file` | 142 | 145 | 138 | 95 |
| `memory_recall` | 140 | 143 | 136 | 53 |
| `enter_worktree` | 132 | 136 | 128 | 71 |
| `delete_path` | 126 | 129 | 122 | 70 |
| `read_process` | 119 | 122 | 115 | 39 |
| `skill_search` | 111 | 114 | 107 | 44 |
| `git_commit` | 91 | 94 | 87 | 20 |
| `git_diff` | 79 | 82 | 75 | 17 |
| `stop_process` | 77 | 81 | 73 | 30 |
| `git_log` | 63 | 66 | 59 | 18 |
| `web_fetch` | 63 | 66 | 59 | 27 |
| `glob` | 53 | 57 | 49 | 17 |
| `task_list` | 50 | 53 | 46 | 25 |
| `list_dir` | 49 | 52 | 45 | 18 |
| `git_status` | 42 | 45 | 38 | 16 |

### 关闭搜索后额外发送的 19 项

同一配置下关闭搜索会移除 tool_search。工具数组整体估算依次为 11,057、11,230、10,845。

| 工具 | Responses | Chat Completions | Messages | 其中说明正文 |
| --- | ---: | ---: | ---: | ---: |
| `office_read` | 263 | 267 | 259 | 118 |
| `cron_create` | 251 | 254 | 247 | 109 |
| `knowledge_write` | 251 | 254 | 247 | 98 |
| `knowledge_search` | 235 | 238 | 231 | 105 |
| `office_xlsx_create` | 198 | 201 | 194 | 63 |
| `office_docx_create` | 189 | 192 | 185 | 71 |
| `cron_delete` | 145 | 148 | 141 | 47 |
| `codegraph_search` | 110 | 113 | 106 | 34 |
| `code_map_search` | 108 | 111 | 104 | 44 |
| `codegraph_explore` | 105 | 109 | 101 | 37 |
| `codegraph_locate` | 99 | 102 | 95 | 44 |
| `code_map_refresh` | 96 | 99 | 92 | 68 |
| `code_map_neighbors` | 90 | 93 | 86 | 35 |
| `code_map_impact` | 83 | 86 | 79 | 35 |
| `codegraph_callees` | 68 | 71 | 64 | 16 |
| `codegraph_callers` | 68 | 71 | 64 | 16 |
| `codegraph_impact` | 68 | 71 | 64 | 16 |
| `code_map_overview` | 63 | 66 | 59 | 35 |
| `codegraph_node` | 58 | 61 | 54 | 19 |

## 下一步建议（本地设计，尚未实施）

1. 先压缩 task、bash、todo_write 的示例与重复指导。三个工具仅顶层说明就估算为 2,224 Token。保留参数、权限提示、执行约束和取消语义，复测并行任务、命令和清单的选择与参数正确性。这个数是说明总量，不能全部计作可节省量。
2. 保留读取、查找、编辑、命令、提问及工具和技能发现入口。skill、skill_search、tool_search 有显式常驻约定。优先评估成组延迟工作树管理、跨会话检索及规划工具的可行性。保留已启动任务和进程的查询、停止入口。以完整任务总输入、成功率和额外轮次评估，不能只按第一轮排名移除工具。
3. 对标题单独设置输入预算，优先保留用户目标，限制助手摘录。用多语言长输入、手工改名、预算不足和失败重试验证，不改变单独记账与父运行归属。

## 复现

```powershell
cargo test --offline -p deepagent-app-core --features web,runtimes --test harness_registry_run
cargo test --offline -p deepagent-app-core --features web,runtimes --test harness_registry_run p42_first_input_matrix -- --ignored --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web --test harness_registry_run p42_ -- --include-ignored --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web,runtimes --test kernel_v2_e2e session_title_usage
```

每条 P42 记录的 tools 值依次为整项和顶层说明估算。常规注册表集成测试 15 项通过，单独执行的矩阵通过，仅 web 的两个 P4.2 用例通过，标题与账本测试 16 项通过。Windows 构建使用已有的本地 OpenSSL 静态库，链接器报告缺失调试符号与默认库冲突警告。工作区格式检查仍有 17 个既有文件未通过。
