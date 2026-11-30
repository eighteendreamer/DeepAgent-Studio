# MCP npx 冷启动超时与安装恢复

## 问题与复现

本地 stdio MCP 使用 `cmd.exe /d /c npx -y <package>` 时，首次启动包含 npm
依赖安装。原有统一 30 秒期限可能在安装结束前终止所属进程树，留下未写出根
`package.json` 的 `_npx` 安装目录。立即重试可能等待 npm 的残留锁；锁失效后，
主包已解压而根元数据缺失，又会报 `ENOENT -4058 / 0xfffff026`。

修复前，用真实包 `@benborla29/mcp-server-mysql@2.0.9` 的已下载元数据和原始
tarball 建立本地 HTTP 夹具，只延迟 `inherits` 下载 40 秒，复现了以上完整链路。
同样条件允许 180 秒启动时约 47 秒连接成功，完整安装再次连接约 4 秒。
该实验确认当前策略能够制造同类故障，不等于还原原事故全部历史。

## 修改边界

- `McpServerConfig::startup_timeout()` 统一启动预算：明确的 npx argv 默认 180 秒，
  其他服务器仍为 30 秒。现有环境字段支持
  `DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS`，范围为 1–3600 的整数字符串。
- 连接测试、后台启动、重连采用该策略；不新增 UI DTO、工具注册表或运行链路。
- `McpService` 在内存配置中指定本应用数据根目录下的 `cache/mcp-npx`。
  现有本机运行时优先、内部运行时降级规则继续复用。
- stdio 传输为隐式 npx 安装分配独立目录，通过现有 `fs2` 文件锁持有其租约。
  SDK 初始化成功后才发布可复用标记；复用前重新撤下标记，避免中断写入被当成完整安装。
- 并发连接不修改其他连接正在使用的安装。未发布目录不复用；异常退出后遗留的
  本应用目录按所有权标记恢复清理。未知目录、符号链接和用户显式指定的 npm 缓存
  不在删除范围内。
- 先终止并等待原有进程树退出，再撤下失败安装目录；大量文件的清理由独立文件系统
  任务完成，不延长进程关闭期限。遗留目录仍带所有权标记，可供后续清理。
- Windows 对外传递普通路径前核对其规范化后的物理身份。真实 npm 11.16 的
  Arborist 对 `\\?\` 根路径存在递归报错，本次加入针对性验证。
- 保留官方 SDK、权限、取消、脱敏、响应预算和“不重放业务调用”的现有边界。

缓存事务与环境变量扩展属于本地设计，依据仓库已有的暂存目录、完成标记和文件锁
模式；不是 MCP 协议要求。官方 Rust SDK 本身支持通过子进程执行 npx：
[官方示例](https://github.com/modelcontextprotocol/rust-sdk#build-a-client)。

## 兼容性与使用

原来的 MySQL JSON 配置可以继续使用，不需要删除、重建服务器条目。
默认启动将避开旧共享 npm 缓存，不删除或迁移其中的数据。若用户明确提供
`NPM_CONFIG_CACHE`，继续由用户管理该目录。

需要更长启动时间时，在现有 `env` 中设置：

```json
"DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS": "300"
```

更改生效需要重新编译并重启桌面程序。没有数据迁移或权限配置变更。

## 验证

已执行：

- `cargo fmt --all -- --check`：通过。
- `cargo check --offline -j 2 -p deepagent-app-core --lib`：通过。
- `cargo clippy --offline -j 1 -p deepagent-mcp --all-targets --all-features -- -D warnings`：通过。
- `cargo test --offline -p deepagent-mcp --all-features --lib --tests`：通过，包含
  HTTP/SSE、stdio、进程树清理、取消、重连、不重放业务调用和新增安装恢复测试。
- 应用层 `mcp_npx_startup`、`mcp_environment`、`mcp_stdio_dispatch`、
  `runtime_environment` 四个集成目标通过；一个仅供子进程调用的 helper 忽略。
  运行时集成覆盖八种真实子进程环境选择场景。
- `node --test scripts/check-mcp-json-import.test.cjs`：6/6 通过。
- `cargo test --workspace --offline --lib -j 1 --config profile.test.debug=0`：
  未通过，既有 `crates/deepagent-app-core/src/subagent_runner/subagent_resume_tests.rs:449`
  构造 `TrackedSubagent` 时缺少 `view` 字段（E0063）。未扩范围修改该测试；
  另有既有重复 `#[path]` 属性及安装器未使用依赖警告。

修复后的真实包慢下载回归：

| 场景 | 耗时 | 结果 |
| --- | ---: | --- |
| 强制 30 秒期限中断安装 | 30.085 秒 | 超时，close_ok=true，失败目录已撤下 |
| 相同配置按默认期限直接重试 | 48.938 秒 | 连接成功，发现 mysql_query |
| 完整安装再次连接 | 4.683 秒 | 连接成功，复用同一安装 |

真实包夹具的最终断言全部通过。用户原缓存未改动，未调用 SQL 工具。

应用层初次编译测试库时受 Windows 页面文件不足（1455）阻塞，随后仅在测试命令中
使用 `-j 1 --config profile.test.debug=0`，四个集成目标全部通过。没有修改仓库构建
配置、系统分页文件或用户正在运行的桌面实例。链接器存在既有 LIBCMT 冲突警告
LNK4098，测试仍成功运行。

本轮没有修改 Tauri/前端类型或 UI；未重建、重启桌面程序进行实际界面验收。

测试包含取消/超时后的安装恢复、成功安装复用、并发租约、自定义缓存保护、
异常退出恢复、Windows 路径兼容，以及连接测试与正式后台启动的同链路验证。
真实包验证仅运行 initialize 与 tools/list，未调用 SQL 工具；包自身会进行数据库连接认证。
