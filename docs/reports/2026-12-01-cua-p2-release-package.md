# P2：固定工具链与 Windows 发行候选

## 目标与来源

本轮把已通过的 WGC/精确文本开发候选推进到 Windows x64 release 构建和可审阅分发包。沿用固定 Cua 提交 4faf963cb8744a104d920ad1a822a13d02a219d3、Cargo.lock SHA-256 293b1d2223226ea015c11d0a05d72ce5ebc4412e57c0d7f1ec32df5abf127da4，以及仓库已有两份补丁。借鉴/cua 只读，不把其 checkout 作为产品运行路径。

上轮开发 exe 用 stable 1.100.0 和 debug 编译，dumpbin 实际发现 VCRUNTIME140.dll 与 api-ms-win-crt-* 依赖，不能把它冒充无 VC Redistributable 前提的正式资源。上游发行工作流 cd-rust-cua-driver.yml 要求从 Driver workspace 构建 release，Windows 目标开启 +crt-static；本轮按这个契约准备。

rustup component list --toolchain 1.97.1 --installed 仍提示组件 manifest 不完整。本轮没有再次删除或重装工具链；先用实际 rustc 1.97.1 (8bab26f4f 2026-07-14) 针对 x86_64-pc-windows-msvc 静态编译并运行最小程序，再推进真实工程编译。Cargo 的实际版本为 1.97.1。命令可用不等于 rustup 元数据完全恢复，构建是否可用以实际编译和产物依赖检查为准。

## 构建与打包边界

build-cua-p2-candidate.ps1 增加显式 -ReleaseCandidate，要求 -Toolchain 1.97.1，拒绝与 -Baseline 一起使用。开发模式保留原路径；发行模式从新建隔离源码目录构建 cua-driver、cursor-theme-cli、cua-driver-uia 和 cua-driver-sdk，使用 --release --locked --target x86_64-pc-windows-msvc、单 job，不修改上游 release 的 fat LTO/codegen-units/strip 配置。

发行构建显式设置命令级 CARGO_ENCODED_RUSTFLAGS（-C 与 target-feature=+crt-static 两参数以 U+001F 分隔），并把 CARGO_TARGET_DIR 规范化为绝对路径；结束恢复原环境。静态标志仅作用于显式 target，宿主 proc macro/build script 仍正常构建。没有修改默认工具链或全局 Cargo 配置。

最初设置 RUSTFLAGS 后用 SetEnvironmentVariable(name, $null) 清除 encoded flags，在本机实际留下空环境变量。Cargo 按优先级采用该空值，导致 RUSTFLAGS 和上游 target.rustflags 同时失效；实际 fingerprint 的 rustflags=[]，ring/QuickJS/zstd 的原生库包含 /DEFAULTLIB:MSVCRT，SDK DLL 的 PE 依赖检查明确失败。已停止本任务这条错误构建链，保留失败日志，没有给链接器添加忽略默认库的补丁。依据 [Cargo 官方配置文档](https://doc.rust-lang.org/cargo/reference/config.html#buildrustflags)，encoded flags 是优先级最高的独立来源。

先用独立 Rust + cc 1.2.62 的真实最小工程复现：清空 encoded flags 后，build script 报告的 target features 不含 crt-static；显式非空 encoded flags 后，包含 crt-static，C 库变为 /DEFAULTLIB:LIBCMT，生成程序运行输出 42，PE 不再依赖 VC/UCRT。证据位于 target/cua-crt-flags-probe/{unset,encoded}.log。正式构建脚本随后使用相同的编码方式。恢复原环境时区分“不存在”和“存在但为空”，前者用环境 provider 删除；通过合成编译器故障实际验证 absent/empty/existing 三种环境均完整恢复。

check-cua-static-crt.ps1 读取真实 PE，要求 AMD64，并按上游相同规则拒绝 VCRUNTIME/MSVCP/CONCRT/UCRTBASE/api-ms-win-crt-* 依赖。四个 Rust 二进制/库分别记录 hash 和导入依赖；不只依赖构建参数声称静态 CRT。它实际拒绝旧开发 Driver，并接受固定工具链的静态预检 exe。

package-cua-release-candidate.ps1 只接受发行元数据，在创建输出目录前检查源码锁文件、补丁、二进制 hash 和实际 PE 依赖。旧开发元数据已被验证拒绝且不创建输出。输出只能位于本工作区 target 下的新目录，拒绝覆盖已有包，不安装或公开发布。

打包机制先以独立静态测试程序验证，不能把这份测试归档当成 Cua：真实固定源码的依赖清单包含 329 个唯一包，归档共 591 项、14 个经锁文件 checksum 核对的 .crate 源码包和 3 个测试 runtime 文件。多根 Cargo tree 输出中的两行空分隔曾导致解析预检失败，已只跳过空行，保留其他格式错误的拒绝。旧开发元数据、工作区外输出、覆盖已有目录、在有效 PE 尾部追加字节四项负向测试均正确拒绝；篡改用例未创建输出目录。测试归档 hash 与 JSON 的本机绝对路径泄露检查通过。实际 Cua 发行包仍需用真实产物重新执行。

当前宿主只走 MCP/stdio，因此待分发包的 runtime/ 目录仅包含 cua-driver.exe、cua-cursor-theme.exe、cua-driver-uia.exe；SDK DLL/Node runtime 不进入该运行目录。主程序仍包含其 Rust SDK 依赖，不能误称“移除 SDK 代码”。许可证、来源与补丁放在同一 ZIP 的 notices/、sources/ 和 provenance.json，便于以后由既有 RuntimeService 在归档 hash 校验后解析 runtime/cua-driver.exe。

候选尚未签名，provenance 明确 signed=false；不能将自编译的 UIAccess worker 称为上游已签名 helper，也不因打包而启用或提升它。既有普通用户、精确目标授权与管理员拒绝策略保留。

## 第三方材料

从同一固定源码运行 Cargo 官方 tree 格式 {p}|{l}|{r}，记录 Windows normal 依赖的名称、版本、声明许可证和仓库地址，去掉重复及本机路径。复制依赖顶层许可证/版权/NOTICE 文件；MPL 依赖和缺少顶层许可证材料的包附带原始 .crate 源码包，并逐个对照固定 Cargo.lock 中的归档 checksum。

实际清单包含 UniFFI 的 MPL-2.0 组件，不能仅复制 Cua 自身 MIT 文件就宣称第三方材料完整。MPL 正文来自 [Mozilla 官方文本](https://www.mozilla.org/media/MPL/2.0/index.txt)，仓库副本 docs/licenses/MPL-2.0.txt 的 SHA-256 为 3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04。包内同时附 Cua MIT、上游 THIRD_PARTY_NOTICES、锁文件和本地补丁。依赖清单保留原始声明，不把 SPDX 表达式简单归类成单一 MIT。

## 准入与验证记录

本轮先进行离线发行预检，明确缺少 bumpalo 3.20.2 缓存；随后保持 --locked，仅补取锁定依赖，使用命令级 HTTP 30 秒超时、1 次重试。该缓存缺失不是源码失败，也未通过升级依赖绕过。

.github/workflows/cua-release-candidate.yml 提供手动 workflow_dispatch：独立 checkout 主项目和固定 Cua 提交，使用上游同一 Rust action 固定提交及 1.97.1 工具链，直接调用上述两份脚本；只上传候选 ZIP 和不含本机路径的 artifact-manifest.json，保留 14 天。仓库权限为 contents:read，不签名、不自动公开发布、不更新生产 pin；构建和验证错误直接终止。YAML 已经 ruamel.yaml 实际解析，内嵌两段 PowerShell 均通过语法检查。尚未推送或运行 GitHub Actions，不能把这项配置视为已经取得远端 CI 验收证据。

已联网核对 [GitHub 官方 Windows 2025 runner 镜像清单](https://github.com/actions/runner-images/blob/main/images/windows/Windows2025-Readme.md)，其中包含 VC.Tools.x86.x64、ATL/ATLMFC 和 VC.Runtimes.x86.x64.Spectre；没有为尚未执行的 CI 猜写静默安装组件命令。远端最终可用性仍以实际 job 为准。

本地复现入口：

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target/cua-p2-release-target'
./scripts/build-cua-p2-candidate.ps1 -SourceRepository ./借鉴/cua -Toolchain 1.97.1 -ReleaseCandidate
./scripts/package-cua-release-candidate.ps1 -BuildMetadata <本次导出的build.json> -OutputDirectory target/cua-release-candidate -Dumpbin <本机dumpbin.exe>
```

源码 checkout 只需包含固定提交，所有补丁均在 target 新导出目录应用。打包输出要求新目录；不能以覆盖既有包代替新版本审阅。

正式发行编译已完成，Cargo 报告 35 分 32 秒；四个产物均通过实际 x64 PE 与静态 CRT 检查。ring、QuickJS、zstd 的新原生库同时核对了 /DEFAULTLIB:LIBCMT，动态 MSVCRT 指令计数均为零；不只凭环境变量声称静态链接。SDK 保留一条链接器“正在创建库”的输出警告，构建退出为 0。

| 产物 | SHA-256 |
| --- | --- |
| cua-driver.exe | 8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896 |
| cua-cursor-theme.exe | a049150f51ee1a16143e45e199534e59bb5b21df6fdb646612850f43193351a9 |
| cua-driver-uia.exe | f47d055f46eddc0356e6e0a53a3ec96bab9a1b002bcd57e302b04bafbfec7e40 |
| cua_driver_sdk.dll（不进入分发包） | 15a60a8deb1684feca1662dba74040fcd0b9c723245a3c33ea87bca47d67dc04 |

构建元数据位于 target/cua-p2-build-20ba9a8f2b854e54a25c52d318d711c7/build.json，完整日志为 target/cua-p2-release-static-build.log。CLI --version 实际运行返回 cua-driver 0.69.0，退出为 0；本地补丁身份由来源与 hash 表达，不改上游锁定版本。

实际 ZIP 为 target/cua-p2-release-candidate/deepagent-cua-driver-0.69.0-p2.1-windows-x64.zip，25,897,656 字节，SHA-256 为 59b2f7c6014788815d5b0a47365461ddd2e822992a06d62337c4112768ad7b98。重新校验归档 hash 后解压到 target/cua-p2-release-unpacked，逐个重新检查三份 runtime PE 与 provenance hash；591 个文件、329 个依赖、14 份源码包均与打包预检一致，JSON 未包含本机路径，MPL 正文字节 hash 未变。.gitattributes 固定这份许可证和两份补丁为 LF，实际补丁字节与当前已提交版本相同，没有为统一换行改写补丁内容。

产物身份与打包检查已经通过；桌面行为验收单独记录。首次从解压目录运行原宿主验收夹具：未知结果不重放通过，42 次前台采样；真实记事本在 type_text 之前的前台前提断言失败，未执行文字输入。日志 target/cua-p2-release-text-acceptance.log；该失败的根因及后续验收见下节，不能归因于 Driver 文字输入。

宿主预编译验收夹具的默认测试为 2 通过、22 显式忽略（target/cua-p2-release-host-default.log，0.71 秒）。没有重编带其他任务 WIP 的 AppCore，也没有运行全 workspace、clippy 或前端构建；本轮主项目生产 Rust/Tauri/前端契约均未改变。

当前活动资源注册仍指向已验证的官方 ZIP；没有把不存在的发布 URL、未审查的本地 exe 或“首次下载即信任”加入生产配置。新包的 downloadUrl=null、signed=false，未安装、未公开发布。正式生产接入仍需完成候选桌面验收与真实发布地址，再单独更新受管资源 pin 和完整文件验证契约。

## 静置复测与记事本测试前提修复

用户确认可暂停键鼠后，使用同一 ZIP 解压 exe 静置复测。截图用例通过，文字用例仍在输入前失败；不再将这次失败归因于人工操作，也不靠重复运行碰运气。随后把启动夹具单独编译并运行，完全不启动 Driver，分别对空文档和已有文本采样 88/90 次：从第一份状态起全部显示测试记事本已在前台，证明测试原来的“隐藏启动即保证后台”假设不成立。诊断只读测试自己的 state.json，没有读取用户应用内容。

本地测试设计：computer_system_app_fixture.cs 在自有经典记事本就绪后创建一个自有 WinForms 见证窗口，仅在发布 ready 前 Show/Activate 一次，并确认该窗口确为前台。后续不重复激活，测试期间通过消息循环维持该窗口响应，结束在 finally 中 Dispose。此举只建立后台操作测试的初始条件，不属于 Driver 的操作能力，也不能拿它证明应用启动全程不抢焦点。candidate_text.rs 增加 Driver 启动前的后台断言，保留原来观察之后及输入全程的前台检查、独立全文读回、native fallback route 与结果未知不重放断言。

先验证夹具修复：仍不启动 Driver，两场景首次样本均在后台，87/88 次采样中目标成为前台次数均为零；两次均正常回收。红绿日志分别为 target/cua-p2-notepad-launch-diagnostic.log 与 target/cua-p2-notepad-background-fixture.log。没有修改发行 Driver、重新打包、改变 hash 或放宽生产信任。

为避免编译其他任务的 AppCore WIP，本轮用 rustc 1.100.0 重编当前测试源码，逐项匹配原验收程序记录的依赖 fingerprint，复用 551 份对应编译产物。第一次链接诊断为缺少 Windows SDK 绑定的 windows.0.53.0.lib 搜索路径，补上实际 registry 原生库目录后成功；测试 runner 链接器保留一条 LNK4098 默认 CRT 库冲突警告，没有添加 /NODEFAULTLIB。此 runner 属于开发测试，不进入发行包；不能把手工重编记录冒充本轮 cargo test 或完整 AppCore 重建。日志 target/cua-p2-release-fixture-build.log，runner 为 target/cua-p2-release-fixture-acceptance.exe。

| 实际验证 | 结果 | 日志 |
| --- | --- | --- |
| 修复前静置文字 | 1 通过、1 在输入前失败，4.98 秒 | cua-p2-release-idle-text.log |
| release 截图/坐标/后台点击 | 1 通过，48.07 秒；4 种 DPI awareness × 2 屏 × 遮挡/无遮挡，共 16 帧/点击，另逐种检查最小化拒绝 | cua-p2-release-idle-capture.log |
| 修复夹具后的实际 release 文字 | 2 通过，16.96 秒；空文档/已有内容各追加两次，中文、换行、emoji 全文独立读回一致 | cua-p2-release-text-background-green.log |
| 重编 runner 的默认回归 | 2 通过、22 显式忽略，0.45 秒 | cua-p2-release-fixture-default.log |
| cargo fmt --all -- --check | 通过 | cua-p2-release-idle-format.log |

四次记事本文字操作的前台采样分别为 59/82/45/76 次，均未激活目标，线程焦点均为空；回执仍为 synthetic_events / unverifiable，不伪造 confirmed。另一个 pending ValuePattern 用例通过，39 次前台采样，保持 unverifiable 且未重放原生输入。测试后候选 runtime/Driver/helper 与系统应用启动夹具残留为零；ZIP 和实际 exe 的 SHA-256 再核对均未变。所有日志均在忽略的 target 目录，输入内容仅为合成文本。

P2 全量仍需要生产受管资源接入、完整 100%/150%/200% 系统缩放矩阵及最终宿主回归；本次四种 DPI awareness 不能替代三种系统缩放测试。Windows Sandbox 当前未启用，本轮未启用组件、重启或改变宿主显示缩放。未运行全 workspace 测试、全量 clippy 或前端构建，本轮只改测试与文档。P3 尚未开始。

后续更新：完整 100%/150%/200% 系统缩放矩阵已在同一发行 exe 上通过，并恢复宿主原配置，见 [完整缩放与生产接入](2026-12-01-cua-p2-scale-and-production.md)。生产接入和发布状态以该后续报告为准。
