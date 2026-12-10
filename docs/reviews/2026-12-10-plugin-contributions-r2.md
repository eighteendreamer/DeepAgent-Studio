# 插件贡献接入 R2

R2 将电脑控制接入 R1 的统一插件贡献快照。内置插件和以后安装的插件继续使用同一份版本化清单、解析器、来源标记和启用状态。

电脑控制插件声明三项贡献：

- computer-control.tools 宿主工具绑定；
- computer-control.settings 设置页宿主组件绑定；
- Cua Driver 平台制品及 SHA-256、归档、大小和 probe。

这些字符串是宿主接口名，不是执行权限。工具工厂和设置渲染器仍要求匹配宿主白名单中的插件 ID 与来源。普通已安装插件不能借用第一方绑定获得电脑操作权限。

运行资源目录由当前启用插件的 runtime projection 刷新。禁用或卸载插件后，其下载资源从可安装资源列表移除；已有的 RuntimeService 下载、校验、取消、安装 ledger 和卸载流程继续负责物理文件。Cua Driver 不再静态注册在 default_registry。

设置侧栏的页面入口来自 list_plugins 返回的已启用贡献。宿主只将受信任的 computer-control.settings 页面绑定映射到现有 ComputerSettings 组件。插件禁用后入口隐藏，已访问的页面也从设置视图中卸载。

插件详情的“提供的能力”区域直接读取插件清单解析出的贡献数据，并由统一组件按贡献类型显示工具绑定、页面入口和资源元数据。普通插件的说明、标题、版本、平台和资源信息无需在详情组件里逐个配置。宿主组件绑定仍需由宿主注册，因为它指向可执行的宿主 UI 代码。

## 验证

- cargo check -p deepagent-app-core --offline
- cargo test -p deepagent-app-core --offline --test plugin_real_fixtures
- cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline
- pnpm exec tsc --noEmit
- node --test scripts/check-agent-cli.test.cjs scripts/check-plugin-page-lifecycle.test.cjs scripts/check-plugin-contribution-settings.test.cjs
- node --test scripts/check-agent-cli.test.cjs scripts/check-plugin-page-lifecycle.test.cjs

## 限制

- settings_schema 声明的动态表单尚未渲染；R2 只接入宿主组件绑定。
- 安装第三方可执行代码和动态页面代码仍未开放。
- 旧 Cua Driver 安装的跨版本目录迁移未在 R2 实现；新资源按插件声明的资源身份报告。
