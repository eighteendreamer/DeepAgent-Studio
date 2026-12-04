# Browser 插件与内置浏览器统一准入

## 范围与根因

仅修复 `browser@builtin`、右侧内置 WebView 和 `workspace_browser`；不修改 CUA `computer_browser`。原先插件状态只约束 launcher/命令，宿主工具工厂、已有标签、网址及快捷键未使用该状态。

## 实现

- 复用 `PluginService::list_apps` 作为可用性依据，公开既有访问 revision 订阅。宿主在阻塞池加载授权快照，导航和工具调用只检查内存。插件变更立即使旧快照失效，缺失或读取失败拒绝访问。
- 插件管理及变更订阅同步授权，禁用时先移除标签记录，再关闭原生 WebView，发送跨窗口事件。新建结束后复查，避免创建期间禁用留下标签；关闭已撤销标签是幂等操作。
- 工具工厂、旧工具执行、导航及截图回查使用同一准入；已有系统权限、截图和域名策略继续生效。重新启用不能恢复已删除的标签引用。
- 前端同步刷新入口并移除已禁用 Browser 标签；消息网址和浏览器快捷键在打开前检查。异步查询带请求代次，过期响应不会恢复禁用标签。浏览器设置与插件状态分别持久化，不互相覆盖。

## 实际验证

1. TDD：新增组件回归在原实现上失败，插件关闭、设置开启时仍创建了 1 个原生标签；修复后通过。测试还覆盖禁用回收、旧查询晚到及 sidebar 初次加载不误删。
2. `node --test scripts/check-browser-plugin-access.test.cjs scripts/check-message-targets.test.cjs scripts/check-plugin-toggle-refresh.test.cjs`：17 项通过。
3. `cargo test --lib workspace_browser --offline -j1`：5 项通过；带 `--features custom-protocol` 的最终源码复测同样 5 项通过，包含真实 PluginService 状态切换、缺失插件、坏状态文件及恢复。
4. `pnpm build`：38 批测试无失败，TypeScript 和 Vite 打包通过。额外 `tsc --noEmit` 通过。原有包大小、Browserslist 及文件预览依赖 externalization 提示仍存在。
5. `cargo rustc --bin deepagent-desktop --features custom-protocol --offline -j1 -- -o <D盘临时验收程序>` 构建通过；`-o` 引起的产物命名/out-dir 提示不影响构建。未替换当前运行的用户程序。
6. 原生 `check-workspace-browser.cjs` 通过：本机夹具模型在工具已注册后关闭插件，旧工具调用被拒绝；全部原生标签回收；直接新建 IPC、旧标签导航和 Ctrl+T 被拒绝；重新启用产生新标签且设置原样保留。另通过导航、快照、填写、点击、滚动、截图字节一致性、9 次浏览器审批、域名阻止、全局 deny、截图关闭、浏览器设置关闭和历史回放。脚本在独立 D 盘夹具数据中运行，不访问用户会话或真实模型。
7. Rust 格式及相关 diff whitespace 检查通过。未运行全 workspace 测试或 macOS/Linux 实机验收。

原生证据位于忽略目录 `target/browser-plugin-acceptance/native-evidence.json`；验证脚本和回归已纳入仓库。复用了并修正原生脚本的相对路径及标签重建等待，最终原生回归成功退出。
