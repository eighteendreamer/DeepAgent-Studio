# Tauri 桌面设置修复记录（2026-11-30）

本轮返回 `apps/desktop` 的 Tauri / React 桌面端。GPUI 迁移仍暂停于远程连接 R050，未继续修改 GPUI。

## 听写

原“设置”按钮、词典和历史记录只有静态界面。现在由独立 `dictation/` 桌面适配模块接通全局按住 / 切换快捷键，复用 AppCore 的 `RecordingService`、`SpeechService` 和按需加载的 `whisper-cli`、`whisper-base`，不新建录音或模型下载链路。

- 快捷键默认关闭，可用既有 Arc ShortcutRecorder 在 Dialog 中录入或清除；保存时检查重复组合、普通字符误注册和系统占用。失败保留原设置。
- 词典通过 whisper.cpp CLI 的 `--prompt` 作为识别上下文，最多 100 项。
- Windows 用现有 windows-sys 绑定调用 Unicode `SendInput`，不更改剪贴板、不切换焦点。窗口已改变、快捷键修饰键未松开或系统拒绝输入时，保留文本供复制，不自动重试输入。
- 本地保留最近 20 条文字记录，可展开、复制、清空。临时录音与转写文件会在处理后清理；状态事件和审计日志不含转写正文。
- 单次录音最长 120 秒。后台线程负责录音和转写，主窗口显示录音 / 识别状态。
- 官方快捷键插件持注册表锁调用回调；回调仅投递原始按键事件，后台线程再解析设置，避免保存设置重新注册快捷键时发生锁顺序反转。
- 全局光标输入目前仅实现 Windows；其他平台明确禁用快捷键设置。

另修复现有 cpal 服务的生命周期竞态：原来 `stop()` 只发送停止消息就返回，转写可能在 WAV 完成写入之前开始。现在等待录音线程结束、WAV finalize 完成，并上报 finalize 失败；启动也改为在 `stream.play()` 成功后才报告就绪。

## 通知

原三项设置只存在于 React 临时 state。现在使用稳定枚举并保存到统一数据根的 `desktop-notifications.json`，接入现有普通聊天 / 工作流完成、审批、提问回调。

- 轮次完成：始终 / 仅应用失焦 / 从不。
- 权限通知独立控制审批提醒；问题通知控制提问和失败提醒。取消运行不发送完成提醒。
- 多窗口中任一应用主窗口或会话窗口聚焦即视为应用聚焦。
- 操作系统通知由 Tauri notification 插件投递，不包含提示词、工具参数或错误原文。投递失败进入既有运行日志。
- 修复新通知下拉控件首次挂载时可能显示内部枚举值的展示问题。

## 连接布局

“主机信任”移动到状态 / 测试 / 编辑 / 删除同一操作行；新建 SSH / 导入 OpenSSH 移到列表标题右侧。窄窗口允许换行，继续复用现有主机信任、创建、导入弹窗和接口。

## Git

原分支前缀、上传前确认、批量自动暂存已有消费者，保留既有 GitService 行为。补齐以下缺口：

- Git 设置类型规范化、分支前缀校验、保存失败提示；存储失败不显示“已保存”。
- 批量面板订阅设置变化，上传时读取最新确认偏好。
- 单项目及批量上传确认改用已有 Dialog / Button 组件，取消或关闭不会继续上传，保留原风险检查。
- 原“提交说明”仅作为输入框占位符。现在传入 `git_commit_message_draft` 的可选 `instructions`，通过现有 ChatService 模型调用约束生成草稿；空偏好保留原只读本地草稿逻辑。只发送变更文件名 / 状态和既有草稿，不发送源文件内容或原始 diff。
- 批量面板新增生成草稿入口，各项目独立生成并保留各自说明。模型失败明确展示错误，不偷偷改成其他内容。
- 生成草稿不会创建提交或上传。模型调用需要已配置的可用模型，可能产生常规模型用量。

## 边界与依据

桌面偏好和历史 JSON 是本地设计，限定在桌面适配模块，使用统一数据根、原子替换和应用窗口来源检查；没有修改 RunStore、审批、取消、SSH 信任或沙箱契约。新注册的插件不向前端开放任意全局快捷键或通知调用权限，只提供上述限定命令。

新增 Rust 依赖：`tauri-plugin-global-shortcut = 2.3.2`、`tauri-plugin-notification = 2.4.0`（官方插件，Apache-2.0 / MIT，支持项目声明的 Rust 版本）；Windows 直接使用已锁定体系的 `windows-sys 0.59`。

依据为现有 AppCore 服务 / Git 设置消费者，以及官方源码：

- [Tauri global-shortcut](https://github.com/tauri-apps/plugins-workspace/tree/v2/plugins/global-shortcut)
- [Tauri notification](https://github.com/tauri-apps/plugins-workspace/tree/v2/plugins/notification)
- [whisper.cpp CLI](https://github.com/ggml-org/whisper.cpp/blob/v1.9.1/examples/cli/cli.cpp)
- [Microsoft SendInput](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendinput)

## 验证

- TypeScript `tsc --noEmit` 通过。
- 设置、完成错误、审批、问题隔离、SSH 信任相关 Node 回归：78 项通过。
- Tauri `cargo test --lib --no-default-features -j 1`：43 项通过、1 项忽略。
- `cargo test -p deepagent-app-core --test recording_service_contract --features audio --offline -j 1`：7 项通过，包括真实夹具 WAV 的 finalize 等待 / 失败传播，未打开物理麦克风。独立目标直接加载生产录音模块，避免其他模块的单元测试编译错误阻挡这些测试。
- 浏览器使用真实生产 React 组件与 API 序列化、替换原生 IPC 的隔离夹具，验证通知重载保留、快捷键弹窗和录入、词典、历史、Git 偏好进入生成接口、上传确认 / 取消 / 关闭确认偏好后的调用，以及主机信任同行与顶部操作栏。截图输出在忽略目录 `apps/desktop/target/desktop-settings-audit/`。
- Vite 生产构建通过；当前环境须限制 Node 堆内存，避免 Windows 页面文件耗尽。系统 Node 管理器的 pnpm shim 报 Node v24.18.1 不存在，验证改用应用附带的 Node 24.22.3 执行本地脚本，未修改项目或系统 Node 配置。
- 完整 `pnpm build` 已执行，仍被已有的插件清单断言阻挡：实际 9 项、期望 10 项；没有绕过或改写该断言。
- AppCore 整体单元测试编译仍存在本轮以外的错误：`subagent_runner/subagent_resume_tests.rs:449` 初始化 `TrackedSubagent` 缺少 `view` 字段，未改动该代码。

未实机验证：物理麦克风识别、系统通知实际可见性、全局快捷键的真实 OS 冲突、跨应用输入及系统权限弹窗、真实模型生成偏好、真实 Git 上传。浏览器 IPC 夹具通过不等同于这些实机验证通过。
