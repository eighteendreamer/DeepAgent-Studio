# P2：静置回归、WPF 拒绝与人工并行输入

## 本轮验收范围

用户明确补充：上一轮失败时正在使用鼠标。因此旧的全局 cursor/foreground 前后相等断言受到人工输入干扰，不能直接据此判断驱动移动了鼠标，也不能把旧失败改记为通过。本轮分别验证无人工输入与人工同时使用电脑的两个契约。

本轮仅扩展原生验收夹具与测试、更新报告。未修改生产权限、工具、MCP 实现、受管 Driver hash、UI 或用户设置。

## 静置宿主回归

用户明确确认可暂停鼠标/点击/窗口切换后，运行已提交的宿主验收：

    cargo test -p deepagent-app-core --test computer_control --offline -j 1 -- --include-ignored --skip candidate_capture --nocapture --test-threads=1

使用固定官方 0.69.0 ZIP；结果为 **15 通过、0 失败、1 候选过滤，205.80 秒**。包括中文/换行、同名窗口、stale/wrong-window token、遮挡/最小化、窗口关闭、已派发输入取消、Driver 崩溃、撤销/停用/取消、双聊天排队取消、旧式 DPI 视觉拒绝、双屏像素点击和进程回收。

日志：忽略目录 target/cua-p2-idle-regression.log。通过后立即通知用户可以恢复鼠标操作。没有修改或放宽上述全局相等断言。

## 实际 WPF 兼容性目标

新增 test-only 的 computer_wpf_fixture.cs，用本机现有 .NET Framework/WPF 程序集编译。窗口 ShowActivated=false；仅包含自有文本框与合成文本，通过原生 WPF 事件计数记录文本变化、键盘事件和窗口激活次数。没有系统级输入注入、桌面复制或用户文档访问。

选择 WPF 的依据是固定 Driver 的 platform-windows/src/input/delivery.rs：未索引的 WPF type_text 不能依赖后台 WM_CHAR；后台快捷键也有明确拒绝，元素 ValuePattern 则是可工作的另一条后台路径。这是实际框架兼容测试，而非伪造窗口类名触发特判。

测试先观察真实窗口，然后分别尝试无 element_token 的文本和 Ctrl+A，要求结构化 code=background_unavailable、effect=refused，文本、键盘事件和激活计数均不变；宿主 schema 继续拒绝 delivery_mode=foreground。另一个新鲜运行重新观察并使用 element_token 输入中文，要求独立文本回读正确、键盘事件为零、目标激活次数不增加，最后关闭私有 Driver 并核对退出。

首次实连在未修改生产代码时已通过：证明现有后台拒绝和元素路由满足所测试的 WPF 契约。未人为破坏生产实现制造 TDD 红灯。

## 人工同时使用电脑

人工并行测试是单独 opt-in 项，要求用户事先明确配合，并设置 DEEPAGENT_CUA_MANUAL_COEXISTENCE=1；普通 CI 不运行。用户在其他应用正常移动鼠标、点击或切换窗口，不点击合成窗口。

测试在约 20 秒内重复观察新鲜元素与后台输入，同时独立采样 cursor/foreground 变化。判据不再要求全局位置相等，而是要求：至少三次实际写入且文本回读准确、至少观察到一次并行活动、目标激活计数不增加、目标没有原生键盘事件、私有 Driver 被回收。不出现并行活动时不能记作通过。该测试只证明所测应用在并行活动下仍可按元素投递，不证明全系统输入来源归因或自动接管能力。

实际通过：4 次后台输入，111 个鼠标/前台变化样本，目标未激活；含 Driver 准备和回收共 35.99 秒。日志在 target/cua-p2-human-coexistence.log。先由用户明确同意正常使用鼠标，编译完成后再次通知开始；没有通过人工静置伪造并行测试。

新增人工测试后，非人工批量验收必须显式排除它，例如：

    cargo test -p deepagent-app-core --test computer_control --offline -j 1 -- --include-ignored --skip candidate_capture --skip human_mouse_activity --skip manual_admin_target --nocapture --test-threads=1

其中全局鼠标/焦点相等项仍要求用户静置；人工并行测试单独运行，不能放进无人值守验收自动计绿。

## 环境与边界

新增并行测试首次编译报 E0786，底层明示 Windows 错误 1455（页面文件太小，rlib 无法 mmap），不能据此判断缓存损坏。本轮仅通过命令降低测试包调试信息后重试；未清缓存、终止用户应用或修改页面文件。

成功重试使用 --config 'profile.test.package.deepagent-app-core.debug=0'，仅作用于本次命令，未修改 Cargo 配置。相关原生集成测试实际编译并运行；全 workspace、全 crate lib tests、全量 clippy、前端构建本轮未重跑。

最终验证记录：

| 验证 | 实际结果 |
| --- | --- |
| 用户静置的原宿主验收 | 15 通过；205.80 秒；target/cua-p2-idle-regression.log |
| WPF 拒绝及元素输入测试 | 首次通过后收紧结构化字段断言；最终 1 通过；26.90 秒；target/cua-p2-wpf-final.log |
| 人工并行输入 | 1 通过；4 次写入，111 个活动样本；35.99 秒；target/cua-p2-human-coexistence.log |
| 默认集成测试 | 2 通过、16 显式忽略；target/cua-p2-default-idle-coexistence.log |
| cargo fmt --all -- --check | 通过 |

新加入的 WPF/人工项目分别实连验证，没有把未重新整体执行的 18 项套件写成全量通过。测试及采样日志没有输出用户应用正文、输入文本或截图 base64。

收口检查 fixture-editor、cua-driver、cua-driver-uia 进程残留为 0，借鉴/cua 工作树未修改。编译仍有已有的 LNK4098 链接器警告，本轮未通过忽略链接库或修改全局编译配置掩盖它。

正式 WGC 分发接入、真实系统记事本/计算器、管理员窗口拒绝、100%/150%/200% 完整系统显示矩阵仍属于未完成的 P2 验收。未因合成 WPF 测试通过而解除旧式 DPI 生产保护。
