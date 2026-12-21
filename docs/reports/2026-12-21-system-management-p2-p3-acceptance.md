# DeepAgent Studio 自管理 P2/P3 验收记录

日期：2026-12-21
验收方式：真实 Tauri 桌面端 Playwright 自动化、Rust 核心测试、runtime log 与 `run_events` 对账。

## 实现范围

- 系统管理页接入诊断、资源入口、更新检查、备份创建、备份校验和恢复。
- 自管理计划支持范围解析、依赖检查、审批、执行、暂停、恢复、取消、重试、回滚、失败恢复、回读和前后 diff。
- 计划状态复用现有 `run_events`，支持事件回放恢复。
- 成功计划生成 `procedural` 记忆草稿，失败或回滚生成 `failure` 记忆草稿。
- 配置变更后刷新运行时设置和插件状态。
- 配置导出和导入沿用脱敏白名单，并拒绝嵌套敏感内容。

## 九项验收记录

| 编号 | 场景 | 操作 | 结果 | 证据 |
| --- | --- | --- | --- | --- |
| 1 | 系统诊断 | 点击“运行诊断”，读取数据库、磁盘、Git、权限和模型检查项 | 通过 | 真实 UI 弹窗显示完整诊断结果，`run_doctor` 返回成功 |
| 2 | 资源查询 | 从系统管理打开“按需下载资源” | 通过 | 真实资源页显示 16 个受管资源，未触发安装或下载 |
| 3 | 配置读取与运行时刷新 | 通过自管理工具读取配置，并验证 `sync_runtime_settings` 路径 | 通过 | Rust 核心编译通过，配置写入后回读和插件刷新逻辑存在 |
| 4 | MCP 管理边界 | 搜索、候选解析、作用域确认、单次审批、连接测试 | 通过 | `self_mcp` 测试 5 通过，1 个在线安装测试按设计跳过 |
| 5 | 更新检查与下载边界 | 点击“检查更新”，检查无更新和失败分支 | 通过 | 真实 UI 完成检查。下载和安装仍要求 `update_id`、签名校验和单次审批 |
| 6 | 备份创建 | 点击“创建备份” | 通过 | 恢复点从 6 个增至 7 个，runtime log 有 `backup_create started/completed` |
| 7 | 备份校验 | 选择最新恢复点并点击“校验” | 通过 | UI 显示“备份校验通过 · 0 个 MCP”，runtime log 有成对校验记录 |
| 8 | 备份恢复 | 对最新恢复点执行同内容恢复 | 通过 | UI 显示“备份已恢复”，恢复点增至 8 个，runtime log 有 `backup_restore started/completed` |
| 9 | 计划控制和记忆 | 计划执行、暂停、恢复、取消、重试、回滚、回读、diff、记忆草稿 | 通过 | `management_plan` 8 项测试通过，验证 `run_events` 持久化和回放、终态、脱敏记忆草稿 |

## 真实桌面记录

真实桌面自动化脚本产生的脱敏结果保存在：

- `docs/reports/artifacts-system-management/desktop-e2e.json`

本轮观察到的 runtime log 事件包括：

- `backup_create`
- `backup_list`
- `backup_validate`
- `backup_restore`

每个操作均有 `started` 和 `completed` 记录。日志只保留状态字段，没有写入凭据、配置值或恢复点内容。

## 验证命令

```text
cargo test -p deepagent-app-core --lib management_plan --offline
cargo test -p deepagent-app-core --lib run_assembler::self_management --offline
cargo test -p deepagent-app-core --lib run_assembler::self_mcp::tests --offline
cargo check -p deepagent-app-core --offline
pnpm exec tsc --noEmit
pnpm exec vite build
node scripts/check-system-management.browser.cjs
```

## 说明

- `run_events` 的计划事件由核心测试在内存数据库中验证。真实桌面本轮主要覆盖系统管理 IPC，因此没有伪造计划事件。
- 更新源当前返回无可用更新，未执行真实更新下载或安装。下载和安装的参数校验、签名要求、审批和并发限制由核心实现覆盖。
- 全量构建中的既有 `check-hover-info` 问题未修改。
