# P3 真实 Tauri 桌面验收

结论：P3 本轮约定的实机交互验收通过，7 组场景通过，页面异常与恢复错误均为 0。
本轮只新增验收脚本、SDK 测试夹具和记录，没有修改业务逻辑。

## 环境与边界

- Windows 真实 Tauri／WebView2，前端来自当前 Vite 开发服务，Rust 桌面程序重新构建。
- 使用现有用户数据，通过真实 Tauri command 和当前 Git SDK 操作 D 盘临时仓库；
  没有替换 API、伪造队列返回值或发送模型任务，也没有操作用户远程仓库和凭据。
- 临时调试入口仅监听 `127.0.0.1:9223`，测试结束后关闭；正常桌面单独重新启动。
- 测试前检查当前界面空闲，脚本也检查 `list_active_runs` 为空；
  真实重启发生在所有任务仅有本地候选的阶段。

## 场景与结果

| 场景 | 实际验证 | 结果 |
| --- | --- | --- |
| 项目与身份 | 切换临时项目、修改仓库身份、刷新后读取；聊天活动项目保持原值 | 通过 |
| 入队与顺序 | 三个真实成果入队；固定 main；重复提交不新增记录；后项没有越过前项的生成入口 | 通过 |
| 冻结与取消 | 切分支后阻塞；切回恢复；源文件继续修改且源发布引用被删除后，仍审阅原冻结字节；取消不更新 HEAD | 通过 |
| 真实应用重启 | 结束测试进程再启动；项目选择、队列、冻结成果及候选 OID 保持一致 | 通过 |
| 过期候选 | 审阅前主分支新增提交；确认旧候选被拒绝，保留主分支状态，要求重新生成 | 通过 |
| 同文件顺序交付 | 两个同基线成果分别修改 shared.txt 首尾；顺序审阅合并，双方修改及主分支新文件均保留 | 通过 |
| 同位置冲突 | 第三个成果修改相同位置，候选被阻塞，主分支 HEAD 不变，源目录与源文件保留 | 通过 |

最终真实队列状态为 `merged / merged / blocked`。shared.txt 首尾分别为 agent-a、agent-b；
中间内容未丢失，main-only.txt 保留。agent-a 源目录中的后续编辑保持原样，
agent-b 源文件仍只包含自己的修改，没有被主分支合并结果反向污染。

## 证据与复现

脚本：`apps/desktop/scripts/check-git-settings.native.cjs`。
夹具：`crates/deepagent-workspace/examples/git_desktop_fixture.rs`，直接调用当前 SDK，
不依赖外部 Git CLI 生成工作树或快照。

最终结果与截图位于本机 `D:/DeepAgent-TestTemp/git-p3-desktop/final/`：
`result.json`、`native.log`、`directories.png`、`prepared.png`、`conflict.png`。
记录了 12 次 git_integration_action、4 次 git_ref_diff 及真实目录／队列查询。
截图中的过期候选与冲突错误属于主动制造的预期拦截。

复现前需确保桌面没有生成中的任务并正常退出，使用新的 D 盘专用目录创建夹具：

```text
cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1
cargo build -p deepagent-workspace --example git_desktop_fixture --target-dir target/git-sdk-p1/build --offline -j 1
target/git-sdk-p1/build/debug/examples/git_desktop_fixture.exe create <新的专用验收目录>
```

运行脚本前设置 `DEEPAGENT_GIT_NATIVE_ACCEPTANCE=1`，
`DEEPAGENT_GIT_NATIVE_FIXTURE` 指向生成的 fixture.json，
`DEEPAGENT_GIT_NATIVE_HELPER` 指向上述 SDK 夹具程序；
若 Playwright 不在项目依赖路径，设置 `UI_AUDIT_PLAYWRIGHT`。

```text
node apps/desktop/scripts/check-git-settings.native.cjs apps/desktop/src-tauri/target/debug/deepagent-desktop.exe
```

脚本退出码为 0。辅助夹具严格 Clippy、Rust 格式检查通过。
Windows SSH 构建仍复用上一轮 D 盘静态 OpenSSL 配置，未修改用户机器的 Git 配置。

脚本最终恢复活动项目及 Git 设置的项目选择，移除自己新增的临时项目登记，关闭调试进程。
临时仓库、候选目录及其队列记录保留供复查，按临时项目独立命名，不参与用户原项目的队列。
验收后已另外恢复正常桌面，不带调试端口。

前两次定位失败来自验收脚本：对话框没有标题对应的可访问名称，目录路径带末尾分隔符。
已通过实际截图核实并修正定位方式，未把脚本定位失败作为产品故障。
还收敛了脚本退出流程，避免为了保留普通桌面子进程而导致测试程序不退出。

本轮不覆盖真实模型规划质量、远程推送／认证、跨平台运行或任意用户项目的业务语义正确性。
