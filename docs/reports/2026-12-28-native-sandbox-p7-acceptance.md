# 原生沙箱替换 P7 统一验收记录

记录日期为 2026-12-28。

本记录按 `docs/native-sandbox-execution-plan.md` 的 P7 清单整理。验收结果区分代码级验证、当前 Windows 主机验证和未取得平台证据的部分。没有把未运行的平台计入通过，也没有添加 Direct 降级路径。

## 结论

当前结果不能宣布三平台发布通过。

- Windows x64 的 MXC helper 已完成构建、探测和项目边界专项验证，可以作为当前主机的受限执行路径。
- 三档权限的策略映射、审批边界、缺少后端时拒绝和不自动切换 Direct 已通过定向测试。
- Linux bubblewrap 和 macOS Seatbelt 没有本轮真机或 CI 运行证据。
- Windows Restricted Token 没有达到与 MXC 相同的能力证据，因此不计入可用后端。
- Windows 签名安装包没有在本轮生成和解包复核。发布前仍需在具备签名材料的构建环境执行发布门禁。

## 变更范围

P7 本轮只修复了一个与沙箱接入直接相关的过期测试断言。Tauri 开发前置流程已经要求先准备 Windows sandbox helper，测试现在与实际配置一致。

修改文件为 `apps/desktop/scripts/check-sidecar-preparation.test.cjs`。

没有修改沙箱权限 UI，没有新增页面，没有改动用户未授权的工作区文件，也没有纳入工作区中其他未提交改动。

## 验收场景

| 编号 | 场景 | 结果 | 证据和边界 |
| --- | --- | --- | --- |
| 01 | 首次安装、升级与再次启动 | 未执行 | 没有生成新的签名安装包，也没有做安装后升级和重启回读 |
| 02 | 资源齐全与缺少 helper | 受阻 | 资源清单、摘要校验和缺 helper 的拒绝逻辑已存在。缺资源的安装流程没有在本轮使用真实安装包执行 |
| 03 | 下载失败、校验失败、初始化取消 | 未执行 | GitHub 修复下载和取消恢复没有本轮运行证据 |
| 04 | 常规开关与输入框预设 | 通过 | AppCore 权限专项 23 项通过，三档权限和重启一致性测试通过 |
| 05 | 配置页审批与沙箱 | 通过 | 权限保存、审批策略、运行快照和 onboarding 相关脚本通过。没有新增 UI |
| 06 | 高级防护与工具规则 | 通过 | 权限规则、项目来源限制和自管理入口专项通过 |
| 07 | 只读与项目读写 | 通过 | 当前 Windows 主机 MXC 已验证项目内写入成功、项目外写入拒绝，read_only 项目内写入拒绝 |
| 08 | 路径与别名 | 受阻 | 常规工作区边界已验证，符号链接、junction、硬链接、跨卷和共享目录矩阵未完成 |
| 09 | 网络 | 受阻 | helper 支持 disabled 和 enabled 策略。外连、回环、监听和代理的完整对照没有本轮完成 |
| 10 | 后端缺失、能力不足与启动失败 | 通过 | 缺注册表、不可用后端和显式后端解析均 fail closed，测试覆盖 `sandbox_unavailable`，没有 Direct 重试 |
| 11 | 完全访问及收紧权限 | 通过 | 完全访问只有明确预设才解析为 Direct，受限配置不能自行放宽。旧进程撤销的真实生命周期测试未纳入本轮 |
| 12 | PowerShell、PTY、终端 | 受阻 | PowerShell 和 Cmd 由 MXC helper `--probe` 覆盖，PTY、窗口调整和终端全链路未完成 |
| 13 | MCP 与语言服务 | 未执行 | 没有本轮真实 stdio MCP、重连和跨项目切换证据 |
| 14 | 取消、超时、崩溃与退出 | 受阻 | 进程回收逻辑有定向测试，完整的 PID、端口、延迟写入和异常退出矩阵未完成 |
| 15 | 自管理与代码执行 | 通过 | 自管理入口和受限文件边界测试通过。JS、Python、WASM 的跨平台回归未在本轮重复执行 |
| 16 | 协议与历史记录 | 通过 | CLI sandbox status 测试通过，既有协议和运行环境定向测试通过。SDK 真实 stdio 全量未在本轮重复执行 |
| 17 | 三端平台差异 | 受阻 | Windows x64 有主机证据，Linux 和 macOS 只有代码路径或构建层信息，没有运行证据 |
| 18 | 界面与打包回归 | 受阻 | onboarding 21 项、资源准备 20 项通过。签名安装包解包、真实桌面完整流程和主题截图没有本轮完成 |

## 已运行门禁

| 检查 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo test -p deepagent-app-core sandbox_backend --lib` | 17 通过，8 个需要托管 Node 或 SDK 的测试保持 ignored |
| `cargo test -p deepagent-app-core --lib permission_ -- --nocapture` | 23 通过 |
| `cargo test -p deepagent-app-core --lib run_environment::tests` | 5 通过 |
| CLI sandbox status 定向测试 | 1 通过 |
| `cargo test -p deepagent-sandbox-runner --locked` | 通过，当前 crate 没有单元测试 |
| `cargo check -p deepagent-sandbox-runner --locked --release` | 通过 |
| Windows helper Release 构建 | 通过 |
| Windows helper `--probe` | 通过，退出码为 0 |
| onboarding 脚本 | 21 通过 |
| 原生构建环境和 sidecar 准备脚本 | 20 通过 |
| `cargo check --locked --manifest-path apps/desktop/src-tauri/Cargo.toml` | 通过 |
| `pnpm exec tsc --noEmit` | 通过 |
| `git diff --check` | 通过 |

完整 workspace 测试、严格 Clippy、Linux Docker 隔离、macOS CI 和签名安装包没有在本轮宣称通过。这样保留了 P7 对缺失平台证据的阻断语义。

## Codex 对照结果

- 受限执行先解析权限快照，再由 `SandboxBackendRegistry` 选择后端。
- 缺少受限后端时返回错误，不把失败改成 Direct。
- Windows helper 是单独的原生组件，应用构建前生成，资源清单记录协议、摘要和签名要求。
- helper 只接收调用方明确传入的环境，不继承完整宿主环境。
- `read_only` 和 `workspace_write` 分别建立文件边界，`full_access` 不通过 helper 伪装成受限模式。
- 运行结束和失败路径保留既有终态与回收链路。

## 发布和恢复边界

发布前必须在有签名材料的环境执行 `prepare-sandbox-helper.cjs build`，确认 helper 的 Authenticode 状态、manifest 摘要和安装包内资源一致，再解包检查最终安装包。

如果 helper 缺失、摘要不匹配、签名无效、MXC 探测失败或边界测试失败，受限执行能力应保持拒绝。系统不得自动切换 Direct，也不得恢复旧 Sandboxie 链路。开发阶段可以回退到本轮独立提交，交付后应停用受影响执行能力并保留诊断和配置修复入口。
