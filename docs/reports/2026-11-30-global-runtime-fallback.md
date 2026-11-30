# 全局运行环境优先级与不可用 shim 回退

用户要求 Python、Node、JDK 共用一条规则：优先可用的项目/用户环境，找不到满足要求的本地环境时，使用 DeepAgent 已安装的内部 SDK。该规则由现有 RuntimeService/RuntimeBroker 实施，适用于复用该边界的终端、命令工具、Hook、插件、MCP 和桌面宿主；不修改 Windows 用户/系统 PATH，不自动安装新 SDK，不改变沙箱、权限或审批。

## 已复现的根因

1. `probe_runtime_version` 未检查 `--version` 进程退出码，错误文本中的 `v24.18.1` 会被当成有效版本。真实机器的默认 `npx --version` 返回退出码 1，报告对应 Node 未安装。
2. PATH 查找仅返回第一个存在的文件，拒绝此候选后没有继续查找后续可用本地环境。
3. 环境投影仅追加内部 SDK 目录，坏 shim 仍在其前面。即使绝对解释器变量选对，shell、npm/npx、pip 或 javac 仍可能调用错误入口。
4. 桌面宿主会把投影后的 PATH 写回当前进程；后续解析不能将已注入的内部 SDK 误判为本地安装。
5. MCP 设置页临时连接测试只展开环境变量，没有调用正式启动使用的 `prepare_runtime_config`，两条入口的环境可能不同。

## 修复边界

- 成功退出的版本探测才作为证据；失败输出不进入版本记录。缓存 schema 从 1 升为 2，旧版可能误存的成功记录自动失效。
- 对当前 PATH 中的候选依次验证，继续查找可用且版本匹配的用户安装；内部目录身份保留为 managed。托管根目录也逐个验证，不被较早的损坏安装截断。
- 在返回的子进程环境中，将验证后的项目/用户 SDK 目录置于被拒绝入口之前；配套命令优先使用经验证的本地工具，缺失时使用可用的内部 SDK 目录。保留其他 PATH 项。
- MCP 测试和正式准备共用运行环境入口；不为 MySQL 增加机器路径或启动特判。

这是现有全局策略的实现修复，不是要求用户改 MySQL 配置或手动修复版本管理器。

## 验证

新增 `runtime_environment` 集成测试，编译独立的合成可执行文件，并在隔离子进程中变更 PATH。原实现先失败：输出“版本未安装”并返回失败的 Node 被判为 Local。补充“本地解释器没有配套包管理器”用例也先失败于 npm。

修复后八种场景通过：内部回退、本地优先、坏 shim 后有可用本地安装、首个本地版本不兼容、内部目录已注入但后面有可用本地安装、旧缓存失效、本地解释器没有配套工具、配套工具来自另一个本地目录。每个场景实际执行 Node、Python、Java、npm、npx、pip、javac，并验证父进程 PATH 未被修改；LocalOnly 不允许回退。

- `cargo test -p deepagent-app-core --features web --offline -j 1 --config profile.test.package.deepagent-app-core.debug=0 --test runtime_environment --test mcp_kernel_e2e --test mcp_environment --test mcp_stdio_dispatch --test project_environments -- --test-threads=1`：45 项通过、1 项隔离子进程辅助入口按设计忽略；39 项 MCP 跨层用例全部通过。
  既有 Node 合成服务测试需要验证进程 PATH 前置已安装的 Node；新运行时回归自行隔离子进程 PATH，故不受此测试准备影响。下面的当前机器诊断没有前置或修复宿主 PATH。
- 在当前机器未修复的默认 PATH 下，通过临时诊断程序调用真实 Broker，选择可用本地 Node 24.22.3；使用返回的环境执行 `node --version` 和 `npx --version`，均退出 0，分别返回 v24.22.3 与 11.19.0。内部 npm/npx 已安装，因此解释器与配套命令可分别按可用性回退。诊断未下载包、未调用 MySQL、未写入用户 MCP 配置；临时诊断源码已移除。
- `cargo fmt --all -- --check` 通过。严格 AppCore Clippy 被现有 `subagent_view.rs:302` 的单字符 `push_str` lint 阻塞，未修改无关代码；`cargo clippy -p deepagent-app-core --features web --test runtime_environment --offline -j 1 -- -D warnings -A clippy::single_char_add_str` 通过。该单项豁免只用于诊断，不写入源码或 CI，不表述为严格检查全通过。
- `cargo test --workspace --lib --offline -j 1 --config profile.test.package.deepagent-app-core.debug=0 --quiet -- --test-threads=1` 编译 AppCore lib test 时因现有 `subagent_runner/subagent_resume_tests.rs:449` 构造 `TrackedSubagent` 缺少 `view` 字段（E0063）失败；未执行全仓测试，未修改该无关文件。
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --offline -j 1` 通过，验证当前 AppCore 与桌面 Rust 调用方可编译。未重新进行完整 Tauri 链接/打包、MySQL 账号登录或 Linux/macOS 实机验证；实际运行诊断和回归在 Windows、Rust 1.100.0 执行。

已运行的桌面进程不会热替换 Rust 逻辑，需重新编译并重启后使用新规则。只有已安装且通过验证的内部 SDK 能作为回退；两侧都不可用时保持明确失败，不擅自下载或伪造成功。
