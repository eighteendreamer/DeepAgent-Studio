# 原版设置逐页迁移核对表

目标：迁移全部 20 个分类的内容、交互与已有后端契约；保留旧前端作为回退。每页独立目录，总路由挂载。禁止以 JSON 编辑器、禁用按钮合集或通用占位页代替原页面。

更新：2026-11-28。以下是源码盘点，不能据此认定迁移或联调完成。

当前已有内容实现：Usage、General、Config、Models、Personalize、Git、Browser、Archive、Computer、Worktree、ProjectMapDebug、About；各页仍有精确布局/动效、消费端或原生验收缺项。Appearance 已进入功能验证阶段（见 R014），精确动效与消费端仍有缺项；Shortcuts、Resources、MCP、Hooks、Connections、Env 本批内容与服务接入及预览验证见 R015，原生消费端、联网及精确交互缺项继续保留，Pet 暂缓。细项及证据以各批台账为准。

## 验收规则

- 对照源页面及其子组件逐项核对字段、列表、弹窗、加载、错误、保存、重试、快捷键、导入/导出和危险操作。
- 已有 Rust 服务直接复用；Tauri 壳层校验/副作用必须显式保留或下沉到公共服务。
- 原来仅 localStorage/内存实现的偏好单列；不能把原版未实现的能力写成后端已接通。
- 验证使用隔离数据根；不读取真实凭据或自动改生产设置，不启动模型、SSH、PTY 或安装器。
- 编译、回归与原生窗口结果写入迁移台账；未验证项保留未完成。

## UsageSettings

- R018：修复模型明细固定 850px 留白及普通纵向滚轮被映射为横向的问题；宽屏列按比例铺满，窄屏维持最小列宽，滚动轴受限且表头固定。Shift 对应横向事件与宽屏无横向溢出的回归见本批台账。

- R017：公共设置子树缓存、按数据/筛选失效的统计投影、单遍模型累计与 Kit Base 日历格已进入性能验证；同机统计强制帧较快一轮 p50 107.54 → 15.36ms，最后一轮 37.30ms，存在明显运行波动；侧栏动画 p95 37.828ms 的慢帧仍保留。完整测量与范围见 `gpui-settings-performance.md`，不代表 GPU FPS 或正式切换。

- R016：按旧版恢复宽内容区、横排指标/年度热力图、左日期详情/右趋势与模型明细；模型表改为独立数值列与固定表头，趋势补右侧刻度。内容宽度响应式布局与原服务/过滤/日历键盘链路见迁移台账。
- 保留缺项：旧热力图 350ms 逐格入场、共享 tooltip 弹簧跟随、图例键盘聚焦预览、跨 DPI/高对比度和逐像素验收；正式入口未切换。

- 原版：`apps/desktop/src/components/settings/UsageSettings.tsx`（223 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../theme/ThemeProvider → { useThemeContext }`
  - `../../api → { getUsageStatistics }`
  - `../chat-timeline/format → { formatUsd, formatTokens }`
  - `./UsageTrendChart → { UsageTrendChart }`
  - `./usageStatistics → { dailyUsage, localUsageDate, shiftUsageDate, sumUsage, usageRange, usageTrend, type UsageDay, type UsagePeriod, }`

## GeneralSettings

- 原版：`apps/desktop/src/components/settings/GeneralSettings.tsx`（1001 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../openTargets → { OPEN_TARGET_OPTIONS }`
  - `../sidebarPreferences → { changeSidebarPreferences, loadSidebarPreferences, useSidebarPreferences }`
  - `../../api → { getSettings, getPermissionRules, setPermissionRules, setTerminalShell as persistTerminalShell, getPermissionPresetVisibility, setPermissionPresetVisibility, setExecutionFeatures, setOutputStyle as persistOutputStyle, listTrustedProjects, setProjectTrust, }`
  - `../../api → type { OutputStyle }`
  - `../../types → type { ExecutionFeatures }`
- 含浏览器本地存储：需要偏好数据兼容核对。

## AppearanceSettings

- R023：三个入口固定为有边框的紧凑 Arc 图标文字按钮；独立保存方案 Dialog（名称/重名校验、实际字体和透明侧栏快照），独立导入 Dialog（多行输入、本地解析预览、导入并应用）；保存失败回滚并保留输入供重试，仍走原 Controller / DocumentStore。详情与验证见 R023 台账。

- R022：按用户纠正恢复紧凑圆角矩形按钮/下拉、三个独立浮层选色（含颜色输入），保留 Arc 源码内核与动效；整块上传、点击大图预览及图内替换/删除；移除 1 MB 编码和 10 MB 输入文件配额。图片像素解码仍有资源边界，渲染最长边自动下采样到 2560px。保存去重、主题/窗口材质只在实际变化时更新，不因后台保存禁用整页。验证与剩余项见 R022 台账。

- R021：本页按钮、主题/字体 MorphSelect、选色、开关、分段选择与强度/对比度 Slider 改用锁定源码提交的 Arc-rs 组件；原尺寸/圆角/动效由 Arc 负责，原主题 Controller 继续管理数据和保存。来源/接口/本地适配见 `gpui-arc-controls.md`，实际验证见 R021 台账。Arc 控件的鼠标样式沿用上游；不将“指针偏好已保存”视为统一光标策略完成。
- R020：按旧版整理背景图一体式上传/原图预览/替换/删除、全宽强度滑块、内嵌主题配置卡与固定宽字体选择；移除说明小字、无动作翻页和常驻重新加载。字号改为可编辑并接入 Kit 根字号/等宽字号，减少动效使用 Kit 显式偏好 API，底部选项写入同一主题文档。指针目前接入本页已调整的按钮/开关；差异标记保存完成，真实差异视图尚未迁移，不认定消费端完成。验证结果见 R020 台账。
- R014：原目录独立挂载真实页面。已接主题三模式、17 套方案、三色编辑、字体、透明侧栏、对比度、普通方案 Dialog、旧分享格式、本地壁纸及统一主题持久化。
- 保留边界：预览翻页原本无动作，R020 已移除；指针尚未覆盖其他页面及所有 Kit 内部交互控件，差异视图消费端仍待迁移；桌宠不在本轮范围。
- 未完成：480ms 圆形揭示/180ms 颜色过渡、精确语法配色/多层材质、旧 WebView localStorage 导入及跨 DPI/IME 验收。系统减少动效在窗口激活时重新读取，未增加定时轮询，不宣称 Windows 前台持续实时监听已完成。

- 原版：`apps/desktop/src/components/settings/AppearanceSettings.tsx`（17 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `./AppearanceThemeSection → { AppearanceThemeSection }`
  - `./AppearanceBackgroundSection → { AppearanceBackgroundSection }`

## PetSettings

- **暂缓**：2026-11-28 用户明确先不处理桌宠。本轮不迁移其服务、资源和窗口，也不删除旧实现。

- 原版：`apps/desktop/src/components/settings/PetSettings.tsx`（173 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../pet/api → { getPet, isPetAwake, listenPet, nativePet, petAsset, resetPet, resolveAction, updatePet, type Character, type PetSnapshot, type Preferences }`

## ConfigSettings

- 原版：`apps/desktop/src/components/settings/ConfigSettings.tsx`（872 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { getSettings, listActiveHarnessModels, setSandboxMode, type SandboxMode, getToolSearchMode, setToolSearchMode, type ToolSearchMode, getToolSearchThreshold, setToolSearchThreshold, getAnySearchApiKeyInfo, setAnySearchApiKey, clearAnySearchApiKey, testWebSearchEngine, openExternalUrl, getSkillCatalogEnabled, setSkillCatalogEnabled, getSkillCatalogCharBudget, setSkillCatalogCharBudget, getSkillInstallAiReviewEnabled, setSkillInstallAiReviewEnabled, getSkillInstallAiReviewModel, setSkillInstallAiReviewModel, }`
  - `../../types → type { WebSearchSettings, WebSearchEngineId }`
  - `../../../package.json → packageJson`
  - `./useWebSearchSettings → { useWebSearchSettings }`

## ModelsSettings

- 原版：`apps/desktop/src/components/settings/ModelsSettings.tsx`（278 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `./HarnessModelEditor → { HarnessModelEditor }`
  - `./HarnessProviderEditor → { HarnessProviderEditor, PROTOCOL_LABEL }`
  - `./ProviderLogo → { ProviderLogo }`
  - `../../api → { openExternalUrl }`
  - `../../harnessModelsApi → { fetchHarnessModels, listHarnessModels, listHarnessProviders, removeHarnessProvider, saveHarnessProvider, saveHarnessModel, setHarnessModelActive, type HarnessModelView, type HarnessProviderInput, type HarnessProviderView, }`

## PersonalizeSettings

- 原版：`apps/desktop/src/components/settings/PersonalizeSettings.tsx`（271 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { getPersonalization, getWelcomeName, isTauri, resetConversationMemories, setWelcomeName, updatePersonalization, type PersonalizationSettings, }`
- 含浏览器本地存储：需要偏好数据兼容核对。

## ShortcutsSettings

- R015：完整列表从原定义构建，6 个原生公共动作支持录入/冲突/清除/默认/保存；其余消费端与旧 localStorage 导入待迁移。

- 原版：`apps/desktop/src/components/settings/ShortcutsSettings.tsx`（57 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `./shortcutsData → { getShortcutsData }`
  - `../../keyboardShortcutDefaults → { isAppShortcut }`
  - `../../keyboardShortcuts → { saveKeyboardBinding, useKeyboardBindings }`

## RuntimeResourceSettings

- R026：按旧版重排标题/迁移/刷新、分列资源概况、左侧状态筛选与右侧搜索、分组紧凑资源行；下载直接启动，按钮原位显示百分比（未知总量显示省略号），安装成功回执后才切换为“定位文件”和更多菜单，卸载收进菜单并使用居中普通 Dialog。实际验证与边界见 R026 台账。

- R015：原图标、分组、筛选、搜索、统计、下载/取消/重试/定位/卸载及迁移已接原服务；真实安装器与长时下载尚未验收。

- 原版：`apps/desktop/src/components/settings/RuntimeResourceSettings.tsx`（400 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { runtimeCancel, runtimeInstall, runtimeList, runtimeMigrateResources, runtimeProgressSubscribe, runtimeRoots, runtimeUninstall, }`
  - `../../types → type { RuntimeProgress, RuntimeRoots, RuntimeStatus }`

## MCPSettings

- R015：列表/来源/只读/冲突、编辑/开关/删除、动态参数/环境变量、测试/状态/工具展开已接原服务；联网联调未进行。

- 原版：`apps/desktop/src/components/settings/MCPSettings.tsx`（584 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../types → type { McpServer, McpConnectionStatus }`
  - `../../api → { listMcpServers, saveMcpServer, removeMcpServer, setMcpServerEnabled, testMcpServer, mcpConnectionStatus, }`

## HooksSettings

- R015：追加式草稿、JSON 校验/格式化、用户分组删除、插件只读和生产调度测试入口；原 stdout/stderr 完整视图、内置计数与精确展示仍有缺项。

- 原版：`apps/desktop/src/components/settings/HooksSettings.tsx`（548 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { getHooksJson, listEffectiveHooks, setHooksJson, testHookCommand, type EffectiveHookGroup, type TestHookCommandResult, }`

## ConnectionsSettings

- R015：独立目录已接完整认证/路由/时序/高级表单、SSH config 导入、原 challenge 协议与信任管理。凭据通过共享原适配器保存；真实 SSH/Agent/X11/密钥轮换尚未验收。

- 原版：`apps/desktop/src/components/settings/ConnectionsSettings.tsx`（469 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../remote/SshTimingFields → { sshTimingFromDto, sshTimingRequest }`
  - `../remote/SshAuthenticationFields → { authenticationFactorRequests, authenticationFactorsFromDto, canSaveSshConnection }`
  - `../remote/SshProxyFields → { sshProxyFromDto, sshProxyRequest }`
  - `../remote/SshJumpFields → { sshJumpFromDto, sshJumpRequest }`
  - `../remote/SshConnectionDialog → { emptySshConnectionForm as emptyForm, SshConnectionDialog, SshImportDialog, type SshConnectionForm }`
  - `../remote/SshHostTrustManager → { SshHostTrustManager }`
  - `../remote/SshHostKeyPrompt → { useSshConnectionConfirmation }`
  - `../../api → { pickSshIdentityFile, sshCreateConnection, sshListConnections, sshRemoveConnection, sshExec, sshUpdateConnection, type SshConnection, type SshTestResult, }`

## GitSettings

- 原版：`apps/desktop/src/components/settings/GitSettings.tsx`（120 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../git/gitSettings → { DEFAULT_GIT_UI_SETTINGS, getGitUiSettings, saveGitUiSettings, type GitUiSettings, }`

## EnvSettings

- R015：列表/详情/编辑与分平台脚本在进程内保留；原版无保存或执行接口，相关按钮明确禁用，不伪造后端。

- 原版：`apps/desktop/src/components/settings/EnvSettings.tsx`（230 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
- 含原版演示/无后端动作：保留明确边界，不伪造调用成功。

## WorktreeSettings

- 原版：`apps/desktop/src/components/settings/WorktreeSettings.tsx`（26 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
- 含原版演示/无后端动作：保留明确边界，不伪造调用成功。

## BrowserSettings

- 原版：`apps/desktop/src/components/settings/BrowserSettings.tsx`（108 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { getBrowserSettings, setBrowserSettings, type WorkspaceBrowserSettings }`

## ComputerSettings

- 原版：`apps/desktop/src/components/settings/ComputerSettings.tsx`（134 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
- 含原版演示/无后端动作：保留明确边界，不伪造调用成功。

## ProjectMapDebugSettings

- 原版：`apps/desktop/src/components/settings/ProjectMapDebugSettings.tsx`（80 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../project-map/ProjectMapDebugView → { readProjectMapDebugButtonVisible, writeProjectMapDebugButtonVisible, writeProjectMapDebugEnabled, }`

## ArchiveSettings

- 原版：`apps/desktop/src/components/settings/ArchiveSettings.tsx`（139 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { ARCHIVE_CHANGED_EVENT, deleteAllArchivedConversations, deleteArchivedConversation, listArchivedConversations, unarchiveConversation, }`
  - `../../types → type { ArchivedConversation }`

## AboutSettings

- 原版：`apps/desktop/src/components/settings/AboutSettings.tsx`（264 行）。
- 状态：待逐项验收；具体已验证内容以 `gpui-migration-progress.md` 为准。
- 调用与子组件：
  - `../../api → { openExternalUrl }`
