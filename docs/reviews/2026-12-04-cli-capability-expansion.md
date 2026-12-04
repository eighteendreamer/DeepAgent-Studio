# CLI 目录扩展：建模、邮件与生产力

现有七种编程代理保留，新增十二种普通 CLI，总计十九种。每种新增 CLI 默认禁用，发现和状态读写继续使用 AgentCliService、SQLite 快照和既有事件。没有新增数据库表、每轮环境扫描或后台模型循环。

| 领域 | 新增 CLI | 安装方式 |
| --- | --- | --- |
| 三维建模 | Blender、OpenSCAD | 官方安装页；本机 PATH 和常见安装位置发现 |
| 邮件与协作 | Himalaya、Google Workspace CLI（gws） | 官方仓库便携包，受管安装 |
| 开发协作 | GitHub CLI | 官方仓库便携包，受管安装 |
| 文档排版 | Pandoc、Typst | 官方仓库便携包，受管安装 |
| 图像影音 | ImageMagick、FFmpeg | 官方安装页；FFmpeg 复用按需资源中现有安装 |
| 云盘同步 | rclone | 官方仓库便携包，受管安装 |
| Office 办公 | LibreOffice CLI | 复用已有按需资源或本机安装，缺少时提供官方安装页 |
| 游戏开发 | Godot CLI | 官方安装页；使用本机命令行入口，导出依赖对应模板 |

Pandoc 同样优先识别用户本机与按需资源中的现有安装，避免重复下载。新增的 Program Files 探测只读取已知软件目录与有限的一级版本目录，不递归搜索磁盘。FFmpeg、ImageMagick 使用其上游要求的 `-version`，其他新增项目使用 `--version`。

LibreOffice 在 Windows 下优先使用 `soffice.com`，同一安装不重复显示 GUI／控制台两个实例。普通 CLI 的原生入口判断统一接受 exe/com，仍不把脚本交给隐式 shell 执行。Godot 的版本解析保留稳定版／开发版等点分标识。

## 安装弹窗与日志

弹窗分为预览、执行、结果状态。预览只显示版本和必要的删除选择，路径、来源与兼容提示可展开查看；执行中展示真实阶段、下载字节和滚动日志；完成后只显示结果与版本，详细路径和日志默认收起，预览警告与结果备注去重。失败原因保持可见。

日志复用现有管理操作和 `agent-cli:changed` 通知，不另建终端、轮询器或日志数据库。服务端随操作快照累计最多 128 条、每条最多 2000 字符的有序脱敏日志；最终结果携带日志，避免快速阶段变化或事件合并丢失历史。记录下载来源、下载进度、解包完成、检测版本、协议／命令验证、程序 SHA-256、保存记录和完成状态。安装链路以 HTTP 下载和解包为主，没有伪造 npm 终端命令。

## 普通命令与代理协议

这些生产力 CLI 自身没有模型或 ACP 会话。目录通过 `protocol=command` 明确区分，页面显示“命令行”，并新增领域筛选。主模型用 `subagent_discover` 按能力选择，确认候选启用后，仍调用现有 `task`，指定 `cli_id`；`prompt` 使用 JSON 字符串，例如 `{"args":["--help"]}`，可附带 `stdin` 文本。先读取本机版本帮助，再构造实际命令。

命令使用原生进程参数数组，拒绝自定义程序、环境和未知 JSON 字段，不接受 shell 文本。保留既有本机 FullAccess／Direct／无显式隔离及无不可映射规则的准入条件；每次命令再进入现有审批回调。目录发现、启用或安装不能授权发送邮件、发布内容和同步删除等实际操作。

执行仍受已有 task 的启用检查、取消、撤销、任务记录、超时与 Windows ProcessJob 进程树管理。命令支持 stdin、stdout、stderr 和非零退出码。两个输出流各保留最多 256 KiB，并继续排空余量，结果明确标记截断。输出经过既有脱敏函数；任务进度不记录完整原始输入。

六种便携配方固定官方仓库、平台、资源名及可执行成员，只接受 GitHub Release 返回的该仓库 HTTPS 地址与 SHA-256 摘要；模型不能提交任意下载地址。受管安装继续复用资源安装器、预览票据和账本。普通 CLI 校验版本，不伪造 ACP 握手成功。新普通 CLI 的卸载保留用户数据；未验证的配置、OAuth 或密码库目录不能宣称可“完全删除”。

资源下载器同时补上固定应用 User-Agent；[GitHub 官方说明](https://docs.github.com/en/rest/using-the-rest-api/troubleshooting-the-rest-api) 要求该请求头，否则元数据接口会拒绝请求。没有修改全局代理、PATH 或用户版本管理器配置。

## 查证依据

- [Blender 命令行实现](https://github.com/blender/blender/blob/main/source/creator/creator_args.cc)、[OpenSCAD 命令行实现](https://github.com/openscad/openscad/blob/master/src/openscad.cc)。
- [Himalaya](https://github.com/pimalaya/himalaya) 支持统一邮件命令和结构化输出；[gws](https://github.com/googleworkspace/cli) README 已明确说明是社区项目，同时介绍了另一个官方 gwscli，不能混称。
- [GitHub CLI](https://github.com/cli/cli)、[Pandoc](https://github.com/jgm/pandoc)、[Typst](https://github.com/typst/typst)、[rclone](https://github.com/rclone/rclone) 官方源码、发行元数据及打包脚本。
- [ImageMagick 命令参数](https://imagemagick.org/script/command-line-options.php#version)、[FFmpeg 文档](https://ffmpeg.org/ffmpeg.html)。
- [LibreOffice 官方启动参数](https://help.libreoffice.org/latest/en-US/text/shared/guide/start_parameters.html)、[Godot 官方命令行说明](https://docs.godotengine.org/en/stable/tutorials/editor/command_line_tutorial.html)。

“用 task.prompt 的 JSON 承载普通 CLI 参数”是本地契约设计：复用现有任务记录和权限链，不新增第二套执行工具或调度器。新增字段有默认值，旧七类 CLI 和原快照保持兼容。

## 验收边界

新增目录回归先失败于缺少 Blender，安装日志与 Office／游戏条目也先补失败回归，再补正式实现。最终 CLI 单元回归 32 项通过、1 项既有发行版入口忽略，覆盖日志有界保留、Office 控制台入口优先；真实合成原生程序覆盖参数、stdin、非零退出、审批拒绝、输出截断、取消和超时回收。另用当天保存的六组真实官方发行元数据验证资源选择和校验摘要解析。

生产 React 组件结合官方 IPC mock 的浏览器测试通过，覆盖十九张卡片、十九个本地 Logo、领域筛选、官网入口、安装后仍禁用、安装阶段日志、简洁成功态、详情去重、更新预览、保留数据卸载和未验证共享数据删除限制；1280／800／390 宽度卡片无溢出，浅色／深色截图均已检查，pageerror 为空。测试数据不写入用户数据库。完整前端构建通过。

最终相关集成 31 项通过（目录 6、执行 5、管理 7、查询 13），原有实机发现入口忽略；管理测试同时验证最终结果保留阶段日志并脱敏。内置 task 单元 12 项及 CLI 选择／权限契约 2 项通过。TypeScript 检查和最终 Vite 打包通过，完整前端门禁累计 947 项通过；Rust 格式检查通过。

Tauri 完整构建最初被正在运行的旧 exe 文件锁阻塞。最新十九种 CLI 与安装日志后端构建前，再次只读确认未结束运行数为 0、CLI 管理锁空闲，备份并停止指定旧桌面进程；单 job 离线构建成功（8 分 14 秒），恢复普通新版启动。未启用调试端口，本机 9223 无监听。其他软件未停止。

本轮真实官方发行元数据可访问，发行包下载遇到连接重置、超时，备用本机代理也未运行，停止继续尝试。不能将合成夹具或元数据检查描述为六种真实安装全部验收通过。没有代为登录、访问真实邮箱、发送邮件或同步用户云盘。

全仓离线测试已执行，仍被既有的 `crates/deepagent-app-core/tests/computer_control_all_apps.rs` 九项编译错误阻塞（`use super`、`Fixture`、`CountingGate` 等未解析）；该文件未在本轮修改。
