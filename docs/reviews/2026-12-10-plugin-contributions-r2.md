# 插件贡献接入 R2

R2 整理全部 12 个内置插件，使内置包和以后安装的插件共用主 manifest 导入、来源标记、数据库目录和启停路径。需要 DeepAgent 宿主扩展能力的插件通过版本化 `extensions` 声明贡献；REA 和 Wedecode 继续用主 manifest 的标准 MCP、Skill 和命令字段，不需要空的扩展声明。右侧工作区页面已从 8 个独立 `.app.json` 文件迁入各自主 manifest 的 `extensions` 页面贡献。旧插件的 `.app.json` 仍可读取，兼容安装包不会因升级消失。

所有当前内置页面现在都声明在主 manifest。电脑控制插件声明三项贡献：

- computer-control.tools 宿主工具绑定；
- computer-control.settings 设置页宿主组件绑定；
- Cua Driver 平台制品及 SHA-256、归档、大小和 probe。

宿主绑定只标识可调用的宿主实现。工具和设置组件通过统一绑定入口注册，贡献声明匹配所属插件后才能使用。包内的其他信息由 manifest 提供。

运行资源目录由当前启用插件的 runtime projection 刷新。禁用或卸载插件后，其下载资源从可安装资源列表移除；已有的 RuntimeService 下载、校验、取消、安装 ledger 和卸载流程继续负责物理文件。Cua Driver 不再静态注册在 default_registry。

设置侧栏的页面入口来自 list_plugins 返回的已启用贡献。宿主只将受信任的 computer-control.settings 页面绑定映射到现有 ComputerSettings 组件。插件禁用后入口隐藏，已访问的页面也从设置视图中卸载。

插件详情的“提供的能力”区域读取 manifest 解析结果，并按贡献类型显示工具、页面和资源信息。

8 个右侧工作区的 `.app.json` 已合并到各自的主 manifest，电脑操控和子代理设置页也按插件页面声明生成导航和详情入口。右侧组件仍从通用 host component registry 中解析，插件身份不再决定组件。

桌面、CLI 和 GPUI host 都把插件信息快照和启停状态写入同一主 SQLite 数据库的 `plugin_catalog` collection。信息行保留原始 manifest 文本和解析后的结构。个人插件安装沿用现有 install ledger；安装成功后导入 manifest，卸载按 ledger 回滚文件并删除对应目录记录。迁移时将旧 `plugins/state.json` 导入数据库，保留源文件以便回查。技能、MCP、Hooks 和命令仍使用 manifest 原有标准字段，未创建第二份声明。

插件声明的 `host_component` 由宿主组件注册表解析。新插件如需自带脚本式页面，当前协议中的 `settings_schema` 还没有通用设置表单渲染器；R2 完成的是内置插件迁移和已支持宿主组件页面。

## 验证

- cargo check -p deepagent-app-core --offline
- cargo test -p deepagent-app-core --offline --test plugin_real_fixtures
- cargo check --manifest-path apps/cli/Cargo.toml --offline
- cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline
- cd apps/desktop && pnpm exec tsc --noEmit
- cd apps/desktop && pnpm build
- cd apps/desktop && node --test scripts/check-agent-cli.test.cjs scripts/check-workspace-placeholders.test.cjs scripts/check-plugin-page-lifecycle.test.cjs scripts/check-plugin-contribution-settings.test.cjs scripts/check-runtime-resource-lifecycle.test.cjs

## 限制

- 声明式 `settings_schema` 表单的通用渲染尚未接通。当前内置设置页使用受信任的 host component 声明。
- 旧 Cua Driver 安装的跨版本目录迁移未在本轮实现；新资源按插件声明的资源身份报告。
