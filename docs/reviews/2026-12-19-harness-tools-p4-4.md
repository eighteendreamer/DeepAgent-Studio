# Harness P4.4 中英文发现与规划工具按需加载

2026-12-19。对照 [P4.3](2026-12-19-harness-tools-p4-3.md) 的 `c564df3a`。本轮沿用同一套工具注册、权限检查、BM25 索引和三协议适配。未改动模型接入、执行循环、审批、沙箱或持久化格式。

## 检索结果

[四项对照用例](../../crates/deepagent-app-core/tests/harness_registry_run/first_input.rs)使用 SDK Responses 捕获的工具名称、说明和参数，把候选项与已有延迟工具组成同一测试目录。测试目录没有额外的来源标签，便于单独检查检索词的影响。下表的命中指 `loaded` 中的首项正确。

| 查询方式 | P4.3 | P4.4 |
| --- | ---: | ---: |
| 中文关键词 | 0/4 | 4/4 |
| 英文关键词 | 4/4 | 4/4 |
| 精确名称 select | 4/4 | 4/4 |

改动前将结果改为断言，首个失败样本是“创建工作树”。旧词表能提取 create，缺少 worktree。针对“退出工作树”“搜索历史会话”“规划子任务”也补齐了中英文对应词。在修改工具可见性之前，原目录三种查询就已全部命中。

[通用发现索引](../../crates/deepagent-builtins/src/discovery_index.rs)在原有相邻汉字和英文检索词基础上增加 13 个中文词条，同时用于索引文档和查询。未硬编码工具 ID 到查询结果。`+` 必选词仍按原始文档字面过滤，`select:` 仍按精确名称加载。词表只覆盖已列举的概念，不提供任意自然语言翻译。

[工具检索测试](../../crates/deepagent-builtins/src/tool_search.rs)补充了中英混合、相反动作、未命中和必选词过滤。[Skill 测试](../../crates/deepagent-builtins/src/skill_tool.rs)使用同一搜索实例依次允许、撤销、恢复访问，验证无权项和技能正文不会出现在返回值里。[原离线规模矩阵](../../crates/deepagent-app-core/src/tests/harness_scale_tests/mod.rs)中，10,000 个 MCP 工具的首位命中为 13/13，10,000 个 Skill 为 12/12，两组各两个负例均无误报。上述样本用于开发与回归，无法代表线上模型选择准确率。

## 加载边界

本地设计只把宿主的 `plan_execute` 加入[已有延迟加载列表](../../crates/deepagent-app-core/src/tool_manifest.rs)。当工具搜索实际启用时，首轮提示可用来源“Multi-agent planning / 子任务规划”。模型用 `tool_search` 检索后，下一次请求再附带规划工具的完整定义。Disabled 仍直接发送，Auto 沿用可延迟工具总字符数阈值。增加候选会使阈值附近的目录更容易启用搜索。

- 保留 `task`、`session_search`、`enter_worktree`、`exit_worktree` 常驻。会话检索存在首轮可见性契约，工作树创建与退出配套使用，保留收尾入口。
- 权限测试检查可见性、发现前后工具定义一致、参数校验、风险等级、并发和超时语义。已发现的规划工具对缺少 Subagent 能力的只读权限集仍不可见，也不能靠审批标志补足缺失权限。
- 三种协议的 SDK 回环测试模拟模型发出“规划子任务”搜索，核对第二个请求仅新增 `plan_execute`。不执行规划任务，也不启动子代理。涉及规划的任务可能增加一次模型往返，前缀变化可能影响缓存命中。

## 首轮成本

[首轮测试](../../crates/deepagent-app-core/tests/harness_registry_run/first_input.rs)通过 ChatService 和实际 SDK 向本机回环服务发送合成请求。三种协议各 7 组、两种编译配置共 42 组。30 组减少 283 Token，12 组无变化。下表为启用 web 和 runtimes 的公共预算估算，扩展配置包括知识库、项目地图、定时任务及 Office。

| 配置 | 首轮工具数 | 主请求输入估算 |
| --- | ---: | ---: |
| 扩展 Auto 或 Enabled | 35 → 34 | 9,291 → 9,008 |
| 扩展 Disabled | 53 → 53 | 11,508 → 11,508 |
| 基础 Auto | 39 → 39 | 9,077 → 9,077 |
| 基础 Enabled | 33 → 32 | 8,851 → 8,568 |

扩展 Auto 下工具定义从 7,401 降到 7,106，动态上下文因来源提示从 782 增至 794，首轮净降约 3.0%。按协议独立估算工具数组时，Responses 为 7,287 → 6,995，Chat Completions 为 7,401 → 7,106，Messages 为 7,147 → 6,859。没有付费请求或供应商实测用量。以上估算限于首轮，不能推算完整任务账单。

## 复现

```powershell
cargo test --offline -p deepagent-app-core --features web,runtimes --test harness_registry_run -- --include-ignored --nocapture --test-threads=3
cargo test --offline -p deepagent-app-core --features web --test harness_registry_run first_input:: -- --include-ignored --nocapture --test-threads=1
cargo test --offline -p deepagent-app-core --features web,runtimes --test kernel_v2_e2e -- approval mcp_discovery_restore native_search_history session_search_visibility tool_search
cargo test --offline --workspace --lib harness_scale_tests::offline_matrix -- --exact --ignored --nocapture --test-threads=1
cargo test --offline --workspace --lib --no-fail-fast
cargo check --offline --workspace --tests
```

## 验证记录

- 注册表与协议集成测试 17 项通过，仅 web 的首轮测试 3 项通过。审批、MCP 发现恢复、原生工具搜索历史及会话搜索可见性测试共 11 项通过。内置工具 8 个集成测试目标共 40 项通过。
- 工作区测试目标编译检查通过。35 个库共 4,789 项通过、65 项忽略、3 项失败。与 P4.3 相同，失败均在创建 Windows 符号链接夹具时返回系统错误 1314。构建盘剩余约 6 GB，独立集成测试只运行相关目标。SSH 测试使用 Git Bash，构建复用本机 OpenSSL 静态库，链接器仍报告调试符号缺失和默认库冲突警告。
- 本轮改动文件通过 rustfmt 与 git diff --check。全工作区格式检查仍有 17 个既有文件不符。
