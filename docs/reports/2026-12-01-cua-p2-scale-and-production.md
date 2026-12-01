# P2：完整缩放矩阵与生产资源接入

## 范围与产物

继续固定发行候选的 P2 验收。使用的实际 Driver 为先前 ZIP 解压的 runtime/cua-driver.exe，SHA-256 为 8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896；ZIP SHA-256 仍为 59b2f7c6014788815d5b0a47365461ddd2e822992a06d62337c4112768ad7b98。未重新构建或替换候选。

## 缩放的真实核验

经用户明确授权，在 Windows 设置界面临时切换两块屏幕为 100%、150%、200%；原值是主屏 150%、副屏 125%。使用 computer-use 技能的受支持 JS API 操作系统设置，没有改注册表、调用未公开的缩放接口、注销或重启。测试结束已在设置界面分别确认恢复 150% / 125%。某些已有应用弹出建议重启自身的提示，未重启这些应用。

测试夹具新增 GetDpiForWindow 的只读采样。依据 [Microsoft 官方文档](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getdpiforwindow)，per-monitor-aware 窗口返回所在显示器的 DPI，unaware 窗口返回 96；因此只在 permonitor/aware 两种模式上断言系统缩放对应的 DPI，不把 legacy 固定返回的 96 当成系统缩放证据。测试环境变量 DEEPAGENT_CUA_EXPECTED_SCALE_PERCENT 仅用于显式验收，限制为 100、150、200；默认不改变现有候选测试。

先以系统实际 150% / 125% 而预期 100% 运行红灯验证，测试在 permonitor 第一屏断言失败，actual=144、expected=96，明确报 system scale did not take effect。没有把配置标签写进日志就当测试生效，也没有放宽像素误差、前台或鼠标断言。

| 系统设置（两屏相同） | 实际 per-monitor DPI（两屏） | 结果 | 耗时 | 日志 |
| --- | --- | --- | --- | --- |
| 100% | 96 / 96 | 通过 | 94.51 秒 | target/cua-p2-scale-100.log |
| 150% | 144 / 144 | 通过 | 104.68 秒 | target/cua-p2-scale-150.log |
| 200% | 192 / 192 | 通过 | 96.59 秒 | target/cua-p2-scale-200.log |

每档覆盖四种 DPI awareness（legacy、system、permonitor、aware）、两屏、遮挡/无遮挡：共 16 张窗口图像、16 次基于 capture_id 的后台坐标点击；另逐种 awareness 验证最小化不返回图像或 capture_id。合计 48 次像素和点击对照、12 次最小化检查。所有前后台及鼠标不变断言通过，同名邻窗未收到点击。图像仅包含自有合成测试窗口，位于 target/cua-p2-scale-{100,150,200}-evidence/，不提交产物或日志。

验收 runner 仍按上一轮记录，以原测试的依赖 fingerprint 精确匹配并复用 551 份产物，使用 rustc 1.100.0 编译当前测试源码；日志 target/cua-p2-scale-runner-build.log。保留测试 runner 既有的 LNK4098 链接警告，没有添加忽略默认库参数。这不是本轮完整重建 AppCore 的证据。

## 生产资源接入基线

直接把新 ZIP 交给当前生产 RuntimeService / ComputerControlService 集成测试，实际在安装阶段被旧归档 pin 拒绝：expected=5c15c75b…9299088、actual=59b2f7c6…68ad7b98。日志 target/cua-p2-production-resource-red.log。这证明旧生产配置不会自动接受派生 exe，也说明新版本必须显式更新归档、安装布局、全部运行文件与授权版本身份。

待接入运行目录为 runtime/，仅包含 Driver、cursor theme、UIA worker 三个已校验 exe；notices/、sources/ 和 provenance.json 随 ZIP 保留，不能把整个归档根当成可执行目录。新版本身份必须区别于官方 0.69.0，防止旧授权跨版本复用。是否放开旧式 DPI 视觉限制，应以此次完整矩阵及新受管产物身份为前提，不能对旧官方二进制解除限制。

## 发布与生产切换

用户已明确允许将指定 ZIP 和来源清单发布到指定仓库及标签，并接入生产。通过现有 GitHub 凭据确认仓库写权限后，先创建 draft release，上传 ZIP 和 artifact-manifest.json，分别核对 GitHub 返回的 asset digest/size，再公开为 prerelease，make_latest=false。没有推送代码；标签目标为当时远端 main 的 13058a37273aa82d0845579f4e8f66a710075860，不把本地未推送的代码提交伪装为远端来源。Cua 来源、两份补丁、锁文件和依赖材料由归档自身的 provenance/notices/sources 提供。

实际资源：[GitHub Release](https://github.com/eighteendreamer/DeepAgent-Studio/releases/tag/cua-driver-deepagent-v0.69.0-p2.1)。以公开下载地址匿名回下载，最终 25,897,656 字节与审阅 ZIP 的 SHA-256 完全一致。单连接下载在本机网络较慢，停止本任务自己的下载进程并保留已下载前缀；确认服务器支持 HTTP 206、精确 Content-Range 后，用六段补齐剩余字节并对最终完整文件重新 hash。没有把 Range 下载器加进产品或修改现有 HTTP 下载逻辑；日志 target/cua-p2-release-redownload.log，完整文件 target/cua-p2-release-range-verified.zip。

resource.rs 更新为版本 0.69.0+deepagent.p2.1、已验证公开 URL、固定归档 hash、独立安装目录 computer-control/cua-0.69.0-deepagent-p2.1，以及 runtime/cua-driver.exe 探针；运行目录严格校验三份 exe，拒绝额外 DLL、目录项或任一文件 hash 变化。归档中的 notices/sources 保持在执行目录之外。仍不采用 PATH 或首次下载信任。

保留稳定资源 ID cua-driver-0.69.0，因为设置页安装/取消入口已经使用此键；版本身份由 RuntimeEntry.version 和 ComputerGrant.provider_version 表达。增加前端/后端资源 ID 一致性回归，避免升级后设置页仍下载旧键或找不到资源。旧的官方安装目录未删除；旧 0.69.0 授权无法用于新版本，已缓存的工具实例也必须在调用时拒绝不匹配的持久化授权。用户安装新版本后需重新授权。

完整缩放矩阵通过后，仅随这个已固定 hash 的 WGC 版本移除旧的“必须 per-monitor-aware”限制；validate_visual_window 仍检查 HWND/PID 精确归属，调用前仍校验 Driver、应用 hash、权限、授权 revision 和有效期。新鲜 capture_id、最小化拒绝和 background-only 均继续由现有链路执行。模型工具说明同步为真实能力，不再提示已解除的旧式 DPI 限制。

## 接入 TDD 与回归

新资源注册先在隔离的已提交 AppCore 源码中编译，复用原验收基线对应的 Rust 依赖 fingerprint，不带入其他任务的 AppCore/MCP/SSH/模型 WIP。最初缺少两个 include_str 的插件目录清单，补全相同提交的编译资源后成功。测试夹具的 CARGO_MANIFEST_DIR 指向同一隔离源，使 include_bytes 的插件信任标记和实际复制给测试的 manifest 字节一致；没有绕过插件信任检查。

先运行新宿主视觉用例，旧 guard 实际报 computer_visual_target_unsupported，日志 target/cua-p2-host-wgc-red.log；确认是残留宿主资格规则后才修改正式代码。host 像素测试现在对独立的原生 physical geometry 和实际附件图像比较，像素中心误差从旧用例 12 收紧到候选验证一致的 2；分别验证 legacy 和 per-monitor 目标，另保留“文本观察不能授权 unverified capture_id”的拒绝用例。

| 验证 | 结果 | 证据 |
| --- | --- | --- |
| 新归档经 RuntimeService 安装、私有 run 隔离、停用/撤销/取消 | 通过，14.11 秒 | cua-p2-production-resource-green.log |
| 三份运行文件逐个篡改、额外 DLL、旧版本授权与缓存工具拒绝 | 通过，12.53 秒 | cua-p2-production-resource-hardening.log |
| 使用 GitHub 实际回下载包重复安装/完整性/授权检查 | 通过，9.95 秒 | cua-p2-production-downloaded-resource.log |
| 宿主回归（不含 UAC、候选直连及人工并行项） | 首轮 14 通过、2 项鼠标断言失败；用户确认期间操作过鼠标 | cua-p2-production-final-host.log，213.42 秒 |
| 同名窗口文字/按钮的鼠标不变补测 | 通过，15.76 秒，未放宽断言 | cua-p2-host-pointer-input-recheck.log |
| 双聊天排队取消的鼠标不变补测 | 通过，18.94 秒，未放宽断言 | cua-p2-host-pointer-queue-recheck.log |
| 前端资源 ID、设置状态/审批、资源可用性和插件完整性 | 11 通过 | cua-p2-production-frontend-tests.log |

16 个宿主用例均取得通过记录；原失败日志保留，不把首轮写为全绿。管理员 UAC、真实计算器和人工并行输入没有在本轮重新执行，此前已有对应 P2 验收；本轮没有提升 Driver 或放宽管理员边界。发布包 unsigned，不能将 UIA helper 说成官方签名 helper。

前端测试使用应用自带 Node 执行器；用户默认 Node shim 仍提示 v24.18.1 未安装，本轮未修改用户全局环境。没有改 Tauri DTO、事件、前端组件或审批/运行链路，未运行完整前端构建。本轮没有运行全 workspace 或全量 clippy。

## 最终源码收口

保留稳定资源 ID 后再次编译最终 AppCore 库及测试 runner；逐字节核对 resource.rs、native.rs、execution.rs 与主工作区实际改动一致，未仅复用旧库冒充最终源码验证。构建日志 target/cua-p2-production-final-source-build.log，保留测试 runner 的既有 LNK4098 链接警告，没有改变链接器默认库规则。最终默认测试 2 通过、23 显式忽略；资源完整性/旧授权测试 1 通过（10.49 秒），私有运行/停用/撤销/取消 1 通过（15.46 秒）。日志为 target/cua-p2-final-source-{default,resource,lifecycle}.log。

补充真实记事本的完整宿主链路时，夹具曾在输入前拒绝就绪：旧夹具要求“自有见证窗口必须是前台”，而测试实际只要求“目标不在前台”；用户使用其他应用时 Windows 可以拒绝见证窗口的激活。夹具现仅在首次 ready 前、目标确实在前台时尝试一次自有见证窗口，随后检查目标是否仍在前台；用独立 backgroundReady 标志保证后续不再纠正焦点，绝不会掩盖 Driver 的输入/观察抢焦点。没有增加延时、激活重试或放宽输入期间断言。原失败 target/cua-p2-final-source-notepad.log 保留。

修正后真实经典记事本空文档/已有文本两场景均经最终宿主工具完成中文及换行追加、独立全文读回，分别有 188/112 次前台采样，目标始终在后台；回执 synthetic_events / unverifiable 如实保留，测试以独立内容确认实际结果。应用及 Driver 均回收，1 通过、34.59 秒，日志 target/cua-p2-final-source-notepad-background.log。测试自有新实例与用户原记事本相互隔离。

本轮两个剩余目标——生产受管资源接入和完整系统缩放矩阵——均已完成。实际运行的软件没有被重启或替换；下一次构建启动新版软件后，可通过既有设置页安装新资源并重新授权。旧安装未删除，旧授权不会跨版本自动生效。P3 尚未开始。
