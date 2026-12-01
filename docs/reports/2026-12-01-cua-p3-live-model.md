# P3 当前配置模型与隔离浏览器验收

日期：2026-12-01。范围：移除用户已删除的 superpowers 的分发残留，并验证当前配置模型通过既有内核运行隔离浏览器工具。

## 插件分发

未恢复 superpowers。移除 `bundled-plugins.json` 中的对应条目，以及根 `THIRD_PARTY_NOTICES.md` 中的许可登记和图标来源说明。通用扫描测试和示例中的同名字串不构成运行依赖，不在本轮删除范围。

删除前 `check-plugin-licenses.cjs` 实际报告该插件目录、manifest 和许可证缺失；删除后检查通过：10 个捆绑插件，3 个第三方插件，登记与文件一致。图标与内容 hash 测试 5 项通过。

## 真实模型测试边界

新增显式 opt-in 集成测试 `configured_model_controls_only_synthetic_browser_and_releases_it`，同时要求 `keychain,web` features、模型/浏览器两项验收环境变量和固定 Driver ZIP。默认测试不会消费供应商额度或启动浏览器。

- 通过现有 data_root 规则定位用户数据库，以 SQLite READ_ONLY 打开并创建临时快照。模型配置从快照读取，密钥走现有 SqliteSecretStore/KeychainStore；测试包装器只允许读取系统钥匙串，拒绝写入或删除。实际用户数据库不运行启动恢复或写操作。
- 沿用当前选中模型及现有 `build_chat_model_client` 路由，不重设用户选择，不自行拼接供应商协议。模型仅获得合成任务、合成页面和一个 `computer_browser` 工具。
- 使用现有 ModelAgent、AgentKernel、ToolRegistry、RunStore 和 ComputerControlService，运行数据写入独立临时数据库。测试授权仅涵盖自有 loopback 合成站点与固定系统浏览器的临时隔离 Profile。
- 要求模型导航、观察、输入固定中文标记、再次观察、点击计数按钮恰好一次、观察结果并结束浏览器。独立 HTTP oracle 验证输入和计数，不能以模型自述成功代替页面事实。
- 保留步骤、token、任务与工具超时上限，供应商失败不额外重试。断言输入/点击次数、结束动作、运行终态、活动租约为空、全局 MCP registry 未污染及控制临时目录清空。无论断言是否通过，均调用原服务停止机制。

测试不使用已有登录 Profile、不访问用户页面、不向模型发送用户聊天或文件。日志只输出模型名、协议、动作类别和终态，不输出 key、供应商原始响应或请求正文。临时快照与运行数据库在测试退出时回收。

## 实际结果

当前持久化选择为 `qwen4-max`，协议 `chat_completions`，供应商和模型均已启用。本轮没有更换模型或修改用户配置。

真实运行通过，耗时 84.85 秒。动作序列为 `navigate → observe → type → observe → click → observe → end`，共 7 次。独立页面 oracle 确认固定中文标记匹配、计数值为 1；输入和点击各调用一次。模型结束后活动租约为空、控制临时目录为空、全局 MCP registry 仍为空，RunStore 持久化终态为 `succeeded`。本用例没有额外持有浏览器进程句柄做退出见证；进程回收的独立句柄断言沿用前序宿主测试，不混称本轮新增验证。

| 检查 | 结果 |
| --- | --- |
| `cargo test -p deepagent-app-core --features keychain,web --test computer_control --offline --no-run -j 1` | 通过，正常 Cargo 编译当前工作区源码，7 分 37 秒 |
| 同一测试目标过滤真实模型用例，加 `-- --ignored --nocapture` 及三项 opt-in 环境变量 | 1 通过，0 失败，84.85 秒；`target/cua-p3-live-model-acceptance.log` |
| 同一 features 与测试目标默认回归 | 4 通过、29 显式忽略、0 失败，0.76 秒；`target/cua-p3-live-model-default.log` |
| `check-plugin-licenses.cjs` | 通过，10 个插件、3 个第三方插件 |
| `check-bundled-plugin-logos.test.cjs`、`check-plugin-license-hash.test.cjs` | 5 通过、0 失败 |
| `cargo fmt --all -- --check`、本轮 `git diff --check` | 通过 |

测试链接器仍报告既有 `LNK4098`（LIBCMT 默认库冲突）警告，构建和运行均成功。本轮没有修改生产 Rust 行为、Tauri command 或前端类型，没有重复执行全 workspace、全量 clippy 或完整前端构建；此前完整前端构建的搜索设置断言失败仍未在本轮修复。全局插件许可证检查的 superpowers 阻塞已解除。

## 仍未覆盖

本项只验收当前配置模型的主页面文字树工具调用，不代表完整 P3。已有 Profile、视觉模型、新标签页/新窗口、更多 iframe/OOPIF、冷启动和严格不抢鼠标/焦点矩阵仍沿用前序报告中的未验收边界。没有重新执行 UAC 或系统缩放测试。
