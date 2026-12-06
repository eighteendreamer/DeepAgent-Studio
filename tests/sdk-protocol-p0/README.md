# 三协议 SDK P0 探针

最初用于 P0 查证，P1 后跟随受控 SDK 快照；原始发现保留在 P0 报告。
独立 Cargo workspace 的额外 Files/Models features 不更改生产 feature 图、
根 Cargo.lock、模型配置、运行存储或权限。所有请求只到本机 TCP 夹具；代理测试用
`p0.invalid` 作为请求目标，由显式配置的本机代理直接响应，不连接真实模型。
提示、认证和文件内容均为合成值，无计费、登录、用户文件或生产会话操作。

## 运行

在项目根目录，PowerShell 7：

```powershell
./tests/sdk-protocol-p0/run.ps1
```

默认先跑绿色 SDK 能力探针，再检查尚未进入 P3 的 Chat 生产缺陷确实失败。后者保留原始 Cargo
输出，只在退出码为 101、指定 Chat 行为测试失败且汇总恰为 1 失败时接受为 P0 基线；
编译失败、环境失败、意外通过或新增失败均使脚本报错。单独运行可传 `-Mode Green/Red`。

直接查看真正红测试的非零退出结果：

```powershell
cargo test --manifest-path tests/sdk-protocol-p0/Cargo.toml --target-dir D:/code/DeepAgent-Studio/target --target x86_64-pc-windows-msvc --offline --locked --test migration_red -- --ignored --test-threads=1
```

绿色探针现为 22 项：原有 21 项，加上 P2 已转绿的未知 Responses 事件生产回归。
仅 P3 Chat 红测试仍默认 ignored；不是 `should_panic`，修复后应移入正常回归。
实际结果与证据说明见 [P0 报告](../../docs/reviews/2026-12-06-sdk-protocol-p0.md)。

## 前提与边界

- Windows MSVC、仓库使用的 Rust 工具链，以及已缓存的锁定依赖。测试产物复用项目 D 盘
  `target`；临时文件和运行日志默认写 `D:/DeepAgent-TestTemp/sdk-p0`。
- `Cargo.lock` 单独提交，初次由根现有锁文件缩减得到，保留已撤回但已锁定的依赖版本。
  `--offline --locked` 不会选择新版本或更新生产锁文件。
- SDK 来源现固定在 `vendor/model-sdks/`，来源、版本及最小变更见该目录 README。
  P1 已将 5xx code 探针改为验证保留结构化 code，其余原始缺口仍按阶段处理。
- 测试不覆盖三个协议的完整生产投影、计费、重启恢复、真实供应商兼容或 UI。
  单独发送增量事件只验证 SDK 的 wire 解码，不冒充完整 Agent turn。
- 本机 fixture 是测试服务器；不是新的生产发送器、代理服务或 SSE parser。
- 绿色探针确认的 SDK 缺失属于“已知行为”测试，绿色不代表缺失已修复。

格式与 lint：

```powershell
cargo fmt --manifest-path tests/sdk-protocol-p0/Cargo.toml -- --check
cargo clippy --manifest-path tests/sdk-protocol-p0/Cargo.toml --target-dir D:/code/DeepAgent-Studio/target --target x86_64-pc-windows-msvc --offline --locked --tests --no-deps -- -D warnings
```
