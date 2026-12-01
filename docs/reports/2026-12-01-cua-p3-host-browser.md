# P3：隔离浏览器宿主后端

日期：2026-12-01。本轮完成可单独调用和测试的宿主授权、最小浏览器工具与资源回收；尚未接入设置页、Tauri command、聊天工具装配或当前模型。不能据此把完整 P3 标记为完成。

## 实现与边界

复用 `ComputerControlService` 的同一审批入口、授权锁、generation、停止机制、缓存投影、运行租约、硬件调度、MCP owner/slot 和取消树。新增 `ResourceGrant` 在同一实现中区分桌面与浏览器范围；共用装配门禁及 `SettingsService` 的文档读写，不增加审批中心或运行链。

浏览器授权记录为 `settings/computer_browser_v1`，与既有桌面记录 `computer_control_v1` 分开，沿用现有数据库，不需要 SQL migration。`BrowserGrant` 固定 `isolated_new`、精确规范化 origins、浏览器可执行文件路径/hash、主机与 Driver 版本身份、观察/控制权限、8 小时有效期和 revision。拒绝空列表、通配、路径、凭证、query/fragment 和非 http(s) 范围。桌面授权不会授权浏览器；总撤销清除两种授权，总停止保留授权但终止运行。旧版本授权和已缓存工具仍在执行前拒绝。

`authorize_browser` 继续使用 `computer_control_authorize` 与统一 ApprovalGate，AlwaysAsk 在进入审批前就拒绝。`computer_browser` 只提供 single_call 审批作用域，工具要求 `ComputerObserve`、`Network`，控制授权另要求 `ComputerControl`。只有本地 AutoReview/FullAccess 的缓存就绪状态能够生成工具；装配不扫描环境、下载、握手或轮询。

工具只接受 `navigate`、`observe`、`click`、`type`、`end`。PID、HWND、session、profile、target、tab、脚本、坐标、截图和前台投递字段均不开放。首次导航由固定 hash Driver 创建隔离 Profile，宿主验证创建副作用及临时生命周期，再持有进程 handle、确认镜像与已授权 hash，通过仅该 PID 的窗口做 exact bind，并固定唯一 tab。后续不再重新绑定或自动切 tab；每次调用校验授权、版本、进程存活及精确 HWND/PID。Driver 选择的平台受信安装若与授权 executable 不同，宿主拒绝并清理，不另用用户进程或自定义启动命令兜底。

浏览器 manifest 仅包含必要 typed browser/session 工具、精确 origins、启动用 `about:blank` 与 native bind 所需的浏览器 executable，`desktop.display=false`。普通桌面工具仍拒绝浏览器。模型既不能指定任意 bind，也不能访问私有 MCP registry；运行实例不进入全局 ready registry。

第一批只返回 `semantic_v2` 文字树；不接模型图像协议。DOM click 显式使用 `dom_event`，保留 effect 回执并要求独立观察；不承诺所有站点接受合成事件。`browser_type` 按固定版本实际 schema 使用其文本输入路径，不发送不存在的 `delivery_mode` 字段。拒绝和未知结果不自动重放，不采用通用桌面或前台回退。

停止与正常 end 共用原租约关闭链，关闭持有私有进程树的 MCP transport，再回收自有临时目录；目录清理放在 blocking worker，避免临时浏览器 Profile 的大量文件拖住异步执行线程。没有终止用户浏览器，没有读取、复制或恢复用户登录 Profile。

## TDD 与实际复现

先增加宿主契约测试，编译实际报缺少 `authorize_browser` / `browser_tool_for_run` / `browser_grant`；前一轮固定发行 Driver 的隔离浏览器探针已证明底层可行，再写本轮正式宿主实现。日志 `target/cua-p3-host-contract-red.log`。

第一轮宿主实测跑到文本输入，schema 对照发现 `browser_type` 不包含 `delivery_mode`；按固定源码修正映射，没有放宽 schema 检查。日志 `target/cua-p3-host-live-first.log`。

随后真实双运行测试复现引用碰撞：两个独立 Driver 的首屏 action ref 都可能是 `p1:0`，仅缓存原字符串会把其他运行的旧引用当作本地引用，实际断言失败。日志 `target/cua-p3-host-cross-run-red.log`。宿主现按每次观察生成独立 ref，将 action ref 映射保存在所属租约内，文字树与结构化行使用同一组宿主 ref；输入消耗这次观察的引用，导航和重新观察使旧引用失效。原跨运行拒绝断言保留，复测通过。

另用合成页面的独立 reload 控制制造“宿主尚持有 ref，但真实页面已经刷新”：Driver 实际返回 `isError=false`、`effect=refused`、`error.code=browser_ref_stale`，宿主 `ToolOutput.ok` 正确为 false，页面计数保持 0。不是只测试宿主在发送前拒绝旧字符串。

有一轮遇到 fixture 未在原 10 秒内上报 ready，日志 `target/cua-p3-host-cross-run-green.log` 实际为失败日志，文件名不能当作结果。该轮只有初始 oracle 状态，原因尚未确定。补充阶段与请求计数诊断后，单独复测及后续最终源码复测通过；没有增加超时、重试导航或削弱断言。此记录保留为后续冷启动稳定性排查线索。

## 已执行验证

继续使用 P2 的隔离 AppCore 源码及精确依赖 fingerprint 构建，避免把其他任务的 AppCore/MCP/SSH 等 WIP 混入本轮。同步本轮全部 computer-control 源和 approval scope 后重新编译库及当前工作区 integration tests；不能将此构建称为整个当前工作区构建成功。测试 runner 保留既有 LNK4098，没有修改链接器规则或发行 Driver。

| 检查 | 已取得结果 |
| --- | --- |
| 默认 integration target | 4 通过、26 显式忽略，0.73 秒 |
| 观察权限、调用前取消、旧版本授权与缓存工具拒绝 | 1 通过，6.76 秒，不启动浏览器 |
| 双私有运行：文字树、中文/emoji、刷新后 Driver 拒绝、跨运行 ref、总停止 | 1 通过，57.66 秒；两个浏览器主进程、Driver 与临时目录均回收 |
| 原固定 Driver 原始探针 | 1 通过，9.77 秒 |
| P2 资源 hash、额外代码、旧授权回归 | 1 通过，10.95 秒 |
| P2 私有运行/停用/撤销/取消生命周期回归 | 1 通过，14.63 秒 |
| 设置状态、审批卡片及资源可用性脚本 | 15 通过 |
| `cargo fmt --all -- --check`、本轮 diff 检查 | 通过 |

上表对应 `target/cua-p3-final-source-{default,guards,host,probe,p2-resource,p2-lifecycle}.log`。最后将 Profile 清理统一移至 blocking worker 后，另编译并复测交付源码，记录在 `target/cua-p3-host-delivery-build.log` 与 delivery 前缀日志；最终交付以这些结果及源码字节一致性检查为准。

交付源码复测：默认 4 通过、26 忽略（0.67 秒），双私有浏览器宿主验收 1 通过（50.69 秒），P2 生命周期 1 通过（13.18 秒）；15 份本轮所属源码文件与已编译的隔离源码逐字节一致。最终格式和 diff 检查通过。双运行验收持有精确浏览器进程 handle，结束确认两个主进程及自有 Driver 均退出，临时目录为 0；没有按进程名清理用户浏览器。

本轮没有修改前端/Tauri DTO，没有运行完整前端构建、全 workspace 测试或全量 clippy。没有重跑 P2 的真实 DPI/UAC/人工并行矩阵，也没有把本轮结果当作严格鼠标/焦点不变验收。

## 后续准入

下一步接入设置页与聊天工具装配，使浏览器授权状态可查看、可申请、可撤销；状态仍从现有缓存和事件投影读取。随后补齐 iframe、其他 tab、新窗口、断连重连、执行中取消/撤销、冷启动与后台兼容矩阵，以及当前配置模型的文字树工具调用。已有 Profile 和视觉模型能力仍未开放。完整矩阵验证前，不把这个后端 API 提前挂入生产聊天工具列表。

origin 授权约束控制与观察，不是浏览器网络防火墙。沿用前一轮“允许站点重定向至未授权站点后拒绝观察”的底层证据，本轮不声称已经验收所有子资源或 iframe 的 origin 边界。
