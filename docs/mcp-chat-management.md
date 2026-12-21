# 在主聊天里管理 MCP

在本地直接执行模式下，可以用以下说法发起操作。只读环境、远程会话、Windows Sandbox、Sandboxie 和子代理不提供这组管理工具。安装和更新需要可用的 Node.js、npx 以及可访问的 npm 源或已有缓存。

| 输入示例 | 预期行为 |
| --- | --- |
| 帮我安装一个 MCP | 模型用 `MCP` 搜索时，展示目录里的四个候选和作用域选择 |
| 帮我配置浏览器 MCP | 模型用“浏览器”搜索时，在 Playwright 和 Chrome DevTools 之间询问 |
| 只在当前项目安装 Context7 | 检查项目是否可信，审批通过后启动并验证服务 |
| 看看全局的 playwright 配了什么 | 显示来源、作用域、传输方式和启用状态。匹配内置模板时还能看到包名和版本 |
| 测试全局的 playwright | 单独审批，临时连接并执行 `initialize` 和 `tools/list` |
| 更新全局的 playwright | 显示目标版本，审批后验证并替换整条配置。原参数、环境变量和请求头会被覆盖 |
| 移除当前项目的 context7 | 单独审批后移除该作用域的配置，保留全局同名服务和 npm 缓存 |

## 搜索与审批

模型根据请求选择工具。`self_mcp_search` 接收公开名称或简短用途，支持自动安装的目录包含 Playwright、Chrome DevTools、Context7 和 Sequential Thinking。在线核对 npm 包名、代码仓库和版本。元数据请求不可达时，审批会标明本地固定版本尚未在线核对。HTTP 错误、身份不匹配、弃用或非法版本都会停止安装。其他名称可查询 MCP Registry，结果仅供参考。

`self_mcp_resolve` 遇到多候选或缺少作用域时，使用已有的问答界面。拒绝选择后不会生成计划。选择项目范围需要已经信任该项目，失败时不会改成全局安装。新增、更新、测试和移除都要单次审批，完全访问模式也一样。

## 生效和恢复

全局配置沿用设置页的用户配置。项目配置保存在应用数据库中，按项目的规范路径区分，可通过主聊天中的 `self_mcp_list` 和 `self_mcp_inspect` 查看。移动项目后路径会变化。启用的项目条目优先于同名全局条目，即使项目服务仍在启动，也不会转用同名全局连接。

新增和更新只有在握手成功、能列出工具、配置仍符合审批时的版本后才会保存。当前对话轮次继续使用原来的工具快照。下一轮可使用已就绪的服务，重启后项目服务在首次进入该项目的本地主聊天时后台连接。

## 验证

在仓库根目录运行 `cargo test -p deepagent-app-core --lib --test kernel_v2_e2e -- self_mcp self_management`，覆盖询问、单次审批、权限、项目隔离、并发编辑和失败恢复。主聊天用例模拟模型与 npm 元数据，连接测试使用真实 Node.js 进程。

另可运行 `cargo test -p deepagent-app-core --lib -- live_npm_install_and_remove --ignored`。该用例会通过 npx 下载并运行 Playwright MCP，在临时数据目录中完成新增、测试、更新和移除。
