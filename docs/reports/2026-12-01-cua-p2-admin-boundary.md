# P2：管理员目标拒绝边界

## 问题与范围

前序静置宿主 15 项及 WPF/人工并行验收已通过，但原生产目标检查仅验证可执行文件身份与 HWND/DPI，没有独立拒绝提升权限/高完整性目标的规则。不能把 Windows UIA/UIPI 自身可能拒绝访问当作宿主已落实此规则。

修复限定在既有 computer_control 原生目标身份边界，不新增权限模式、审批中心、工具、设置轮询或宽权限 Driver。指定 PID 调用与应用实例发现共用同一个 process_path 资格检查，不能让同一个已授权 exe 的管理员实例进入普通实例允许集。

打开查询句柄后，在同一进程句柄有效期内读取 TokenElevation 与 TokenIntegrityLevel；提升权限或完整性高于 Medium 的目标返回 computer_elevated_target_unsupported，安全信息无法读取/长度不合法时返回 computer_target_security_unavailable。对齐存储在读取 SID/RID 期间保持有效，进程和令牌均用 OwnedHandle 自动回收。普通用户的 Low/Medium 实例继续使用原有可执行路径、hash、资源授权及 HWND 检查。

新增的是已锁定 windows-sys 0.59 的 SystemServices feature（用于官方 RID 常量），未引入新依赖或版本。所有调用仍位于原有 spawn_blocking 身份检查路径，不进入设置页挂载或模型请求装配。

实现依据是当前仓库的 Windows OwnedHandle/令牌检查方式，以及本地 Codex 的 app-server-daemon/backend/windows.rs、uds/windows_peer.rs 和固定 Cua browser_standard_user.rs 中的 TokenElevation/TokenIntegrityLevel 检查。微软定义见 [GetTokenInformation](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation) 与 [TOKEN_INFORMATION_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ne-winnt-token_information_class)。这里的桌面目标资格规则为本地设计，不声称上游 Driver 已提供相同宿主策略。

## 真实管理员测试的边界

用户明确同意 TDD 红灯与修复复测各一次 UAC。测试仅把新建临时目录中的 fixture-editor.exe 合成窗口提升权限，不提升测试运行器、DeepAgent 或 Driver，不访问用户应用/文档。

标准权限启动器以 Windows runas 请求启动同一个夹具，等待其退出；管理员子进程自行核对实际管理员身份，发布自身 PID、HWND 和合成文本。它接受自有目录的停止标记，并设 120 秒退出上限。取消 UAC 则明确记录启动错误，不伪装成管理员验收通过。

回归要求首先对真实高权限 PID 发起文字观察，并在宿主拒绝时验证尚未创建 Driver 控制目录、诊断码明确。然后新建运行进行窗口发现，要求管理员窗口被过滤；只有无窗口的普通启动器可留在进程允许集。结束时核对 Driver/helper 退出、管理员夹具的关闭标记及普通启动器确实等到子进程退出后结束。

TDD 实际记录：

- 红灯：修复前真实管理员目标仍触发 Driver 启动，测试在“控制目录不得存在”断言失败；日志 target/cua-p2-admin-red.log，14.23 秒。夹具权限和编译均正常，失败不是 UAC 被拒或配置错误。
- 绿灯：修复后同一回归 1 通过，返回 computer_elevated_target_unsupported；窗口发现返回空列表，提升目标没有被观察或输入，Driver/helper、启动器与管理员子进程均退出；日志 target/cua-p2-admin-green.log，14.87 秒。

测试默认 ignore，且必须显式设置 DEEPAGENT_CUA_ADMIN_ACCEPTANCE=1。非人工批量验收应同时排除 manual_admin_target 与 human_mouse_activity，避免无人值守时弹出 UAC 或误计人工项目。

## 环境记录

本轮测试编译两次遇到 Windows 错误 1455（页面文件太小，rlib 无法 mmap）。没有清缓存、关闭用户应用或修改页面文件；改用单 job、整个测试 profile 的 debug=0 构建。此选项只作用于命令，未更改仓库全局编译配置。

该精简构建起初仍在 deepagent-runtime 处因 memory allocation of 2728 bytes failed 退出；不能把随后 0xc0000409 的崩溃终态误报成已定位的源码越界。读取到的系统可用提交内存一度只有约 29MB，失败后约 1GB；当时停止重试、保留未验证状态，未用 C# 夹具单独编译成功冒充 Rust 集成通过。

后续经用户明确授权，先核对主类、启动时间与父进程后结束 8 个旧的重复 Java 实例，保留当前 IDE 的服务及 Gradle。清理后系统提交用量从约 63.4GB 降至 47.7GB，可用提交额度约 12GB，已恢复同一精简构建。只将脱敏环境摘要写入报告，进程 PID/启动明细留在忽略的 target 目录。

恢复后 Rust 集成目标实际构建成功，再完成上述两次 UAC 红绿验证。没有修改系统页面文件或恢复已结束的重复服务。

正式 WGC 分发还需要独立处理：本机执行 rustc +1.97.1 --version 明确失败，提示固定工具链缺失 manifest；当前已验证候选使用可用的 stable 1.100.0。没有将 stable 开发候选冒充上游固定工具链的正式产物，也没有替换生产固定官方 ZIP。

## 验证命令与发布边界

使用已有校验通过的官方 ZIP 设置 DEEPAGENT_CUA_TEST_ARCHIVE；仅在用户同意 UAC 后设置 DEEPAGENT_CUA_ADMIN_ACCEPTANCE=1，再运行管理员项。全部构建只使用命令级 debug=0：

    cargo test -p deepagent-app-core --test computer_control --offline -j 1 --config profile.test.debug=0 manual_admin_target -- --ignored --nocapture
    cargo test -p deepagent-app-core --lib --offline -j 1 --config profile.test.debug=0 computer_control:: -- --nocapture

管理员项实际从红灯转为绿灯；普通权限 WPF 回归另用本轮刚构建的同一集成 exe 执行，1 项通过（23.48 秒，target/cua-p2-security-normal-regression.log）。同一 exe 默认运行 2 项通过、17 显式忽略（target/cua-p2-security-default.log），不会打开 UAC/原生窗口。cargo fmt --all -- --check 已通过。

相关单元测试 9 项通过（target/cua-p2-security-unit.log）：除既有调度、取消、截止时间与精确窗口观察约束外，新增验证提升标志和完整性级别独立拒绝、真实本进程令牌可读、无效进程句柄必须失败。测试没有用默认模拟值代替实际令牌查询成功。

最终汇总：管理员 TDD 1 红灯→1 绿灯、普通 WPF 1 通过、相关单元 9 通过、默认集成 2 通过/17 忽略、格式与本轮 diff 检查通过。收口时 fixture-editor、cua-driver、cua-driver-uia 无残留，借鉴/cua 工作树未修改。

本轮没有前端契约修改，未重跑前端构建、全工作区测试或全量 clippy；原有 LNK4098 链接警告和 lib-test 重复属性/未使用导入警告未在本轮处理。前轮静置 15 项与人工并行结果仍保留其原始时间范围，本轮未重复请求用户静置并将它们冒充为修改后的全量原生回归。

管理员拒绝通过不表示整个 P2 完成。仍需正式 WGC 资源构建/分发接入、真实系统应用以及完整显示缩放矩阵验收。
