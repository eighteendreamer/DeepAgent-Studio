# 子代理管理 P1

日期：2026-12-03。范围为能力目录查询、需求筛选、启用条件检查和结构化缺口计划。外部 CLI 的实际执行、协议握手、登录、安装和卸载仍属于后续阶段。

## 设计依据与接入

- 参考本地 `借鉴/Tianshu-harness/src/tools/capability-index.ts` 的能力声明、文本索引和 preflight 思路；只参考设计，不复制其执行或安装链路。
- 继续使用 P0 的 `AgentCliService`、数据库快照、用户开关和统一 `Tool`／`ToolRegistry`。不新增数据库表、Tauri command、执行中心或每轮环境探测。
- 以下筛选和计划语义为本地设计：一个只读工具 `subagent_discover`，通过 `search`、`inspect`、`plan` 查询同一目录。后两项要求明确的 `cli_id`。
- 目录唯一来源仍为 `agent_cli/catalog.json`；按现有描述增加基础声明 `read_files`、`edit_files`、`run_commands`。这些是产品能力声明，不是本机运行验收。其他能力返回“未声明／待验证”，不能推断为支持或不支持。
- 桌面端把现有管理服务注入 `ChatService`。正常主运行在最终工具 manifest 生成前注册该工具；插件关闭或远程运行不暴露本机目录。子运行不自动继承。
- 插件变更后重新同步启用状态；关闭、卸载或状态读取失败后，已持有的旧工具也会拒绝查询。权威状态仍在现有插件服务。

## 筛选及缺口语义

- 根据 ID、名称、命令、描述、关键词和能力声明检索；名称归一化可匹配 `GrokBuild`、`Claude Code` 等。精确指定某个 CLI 时不改荐其他品牌。
- 所需能力全部有声明后才进入匹配候选；优先已启用、版本探测通过的项。没有已启用匹配项时返回替代项；`include_disabled` 可以显式查看更多候选。不另发模型请求进行分类，不编造品牌质量排名。
- `recommended_cli` 只是元数据推荐；只有已启用、能力匹配且版本探测通过的项才可能被推荐。探测中或上次探测失败时不推荐，保留快照并标记可能过期。
- 所有结果均为 `can_execute=false`、`selection_is_authorization=false`。缺口包括执行适配器尚未接入、认证未验证、执行权限未验证。
- 尚未扫描先规划刷新；已扫描未发现才规划定位现有安装或安装；发现文件但版本失败先规划修复环境和刷新。手动禁用与默认禁用分开返回，启用必须由用户选择，不改写偏好。
- 计划只返回动作标识和条件，不返回任意 shell 安装命令，不执行任何步骤。`requires_user_choice` 描述是否需要用户选择启用；它不是安装或执行审批的豁免。
- 返回快照时间、匹配数、返回数和截断标志。`total_matches` 为文本／ID 匹配数量；默认隐藏的非优先项不算结果截断，超过 `limit` 才算截断。
- 输出不包含安装绝对路径、CLI 原始输出或探测错误原文。查询不读取凭据、不调用 CLI，不启动网络、扫描或写库。
- SQLite 读取放在阻塞工作池；使用现有调用上下文的取消与超时。取消后的只读工作可能等待数据库锁释放后收尾，不会产生迟到的写入或安装动作。
- 激活状态只保留一个原子值，由宿主管理操作在现有状态锁内更新；注册工具时无锁读取，不等待管理锁、数据库或环境探测。

## 调用示例

```json
{"action":"search","query":"代码","required_capabilities":["edit_files","run_commands"]}
```

```json
{"action":"inspect","cli_id":"codex"}
```

```json
{"action":"plan","cli_id":"claude-code"}
```

## 验证

TDD 已先验证缺少工具时编译失败，再在未补能力声明时复现真实筛选失败：首轮 9 项通过、1 项失败，无法推荐缺少能力声明的 Codex。随后补齐目录声明并验证行为。

- `cargo test -p deepagent-app-core --test agent_cli_query --test agent_cli_catalog --offline -j 1`：查询 12 项和 P0 回归 5 项通过；本机扫描用例 1 项保留忽略，不需要重复启动本机 CLI。
- `cargo test -p deepagent-app-core --lib agent_cli --offline -j 1`：3 项通过，包括先复现管理锁等待、改为原子开关后的回归。
- `h219_real_main_registry_can_prepare_without_model_credentials_admission_or_execution`：正常主运行注册和 manifest 测试通过；工具仅注册一次，延迟工具搜索开启后仍可见，子运行不继承，远程／插件关闭不提供工具，旧工具被撤销。通过现有 registry 实际查询，不启动模型或外部 CLI。
- Tauri `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 通过。
- 前端完整 `pnpm build` 通过：947 项检查、TypeScript 和 Vite；`declared_capabilities` 的 Rust／TypeScript 字段同步。
- `cargo fmt --all -- --check`、本轮 Tauri 子模块格式检查、暂存 diff 检查通过。

本轮没有前端交互改动，未做新的桌面截图或真实模型／CLI 执行验收，也未重新运行 P0 已记录存在失败的完整 workspace 门禁。不能据此宣称全仓库通过。编译仍有现有重复属性及 Windows LNK4098 警告，前端仍有大 chunk 等构建提示。

测试日志均在 D 盘 `target/agent-cli-p1-*.log`，不提交。正式用户数据库、CLI 开关和插件开关未被本轮测试修改。
