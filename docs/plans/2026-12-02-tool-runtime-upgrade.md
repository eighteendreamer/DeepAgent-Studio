# 工具底层能力升级（TDD）

两批已完成六类能力的首版。第一批受控终端会话、增强搜索、低频工具按需发现已提交（`65444e39`）；第二批补齐 MCP resources、Patch 和 LSP。复用现有 ToolRegistry / ToolPipeline / 权限、取消、PTY、execution_leases 与工具事件链，不修改供应商或前端协议。这里的完成指本文列明的首版范围，不代表已经达到参考 agent 的全部功能和性能。

|能力|状态|验收范围|
|---|---|---|
|受控终端|已交付|执行、续读、输入、停止、租约及取消回收|
|增强搜索|已交付|正则、上下文、ignore、预算及截断原因|
|工具按需发现|已交付|主/子 run 发现隔离、权限透传和 schema 成本|
|MCP resources|首版完成|目录、模板、读取、资源专用 peer、真实 SDK stdio|
|Patch|首版完成|单文件增删改、过期读、CRLF、checkpoint、写后校验、预览投影|
|LSP|首版完成|六类查询、可信主机配置、取消回收、真实 rust-analyzer 解析|

## 参考与适配

|能力|查证依据|本系统适配|
|---|---|---|
|终端|`借鉴/codex/codex-rs/core/src/tools/handlers/unified_exec/`、`handlers/shell_spec.rs`|执行返回句柄、后续输入、预算续读；实际进程、输出历史、通知和租约仍归 `TerminalSessionBackend` / `TerminalService` / `TerminalLeaseRegistry`|
|搜索|`借鉴/claudecode/restored-src/src/tools/GrepTool/GrepTool.ts`|正则、上下文、content / files_with_matches / count、head_limit；保留原 query 字面语义|
|发现|Claude Code `ToolSearchTool/`、Codex `tools/spec_plan.rs`|复用现有 tool_search、discovered set、live schema source；不新增工具目录或执行分支|
|阻塞任务取消|`tool_runtime.rs::run_session_search_worker`|子取消令牌 + drop guard；搜索被丢弃时阻止阻塞遍历继续工作|

本地设计：静态风险模型不能根据参数区分读取与 stdin 输入，因此单独提供 `read_process`（Safe）和 `write_stdin`（High），后者保留审批。工具使用 `command` 字段，与既有命令分类、审批桥接一致。`TerminalKind` 是运行终态，不是 PTY 类型；PTY 使用 terminal crate 的会话及租约，不能误用 turn 输入的 InputLeaseRegistry。

依赖：复用锁文件已有 ignore 0.4.26（Unlicense OR MIT）、regex 1.12.3（MIT OR Apache-2.0），未引入新的包版本；仅增加 builtins 的依赖边。

## 实现边界

### 受控终端

- `exec_command`、`read_process`、`write_stdin`、`stop_process` 共享 run 内的随机句柄，模型拿不到原始 backend ID、lease token。
- 通过主 run 的既有 ToolRegistry 和审批链调用；子代理不继承父 run 的 PTY 句柄。
- 只有本地 Direct 环境注册；Sandboxie、Windows Sandbox、SSH 不会降级到宿主执行。其他 backend 的 `open_command` 默认返回 UnsupportedCapability。
- one-shot 命令执行完成后退出，不能先获得某一条命令的批准再留下无限制 shell；命令模式禁用 PowerShell profile / Git Bash 交互初始化，原手动终端保持原入口。
- 进程创建、环境准备和 SQLite 租约操作放在阻塞任务中；输出使用既有通知，旧 backend 使用有界轮询。EOF、停止、run 取消、注册表释放均回收资源。
- 打开途中调用被取消或丢弃时，资源交接对象负责关闭未交付的进程；不会直接丢弃不可中止的 native spawn。
- 每 run 最多 16 个会话；单会话最长 15 分钟（小于既有 30 分钟 lease TTL）；单次等待最多 30 秒，单次输出 128–65536 原始字节。调用超时与会话生命周期分离。
- 命令会话使用全局随机 backend session ID，避免各 run 独立服务的 `local-pty-1` 污染按 session ID 持久化的输出游标。
- 无退出码字段的底层契约不会虚构退出码；当前返回 EOF、cursor、truncated、session_id。

### 搜索

- `query` 保留字面子串；`pattern` 使用 Rust regex，二者只能选一个。增加大小写、多行、上下文和三种输出模式。
- grep / glob 共享原受控遍历器：授权目录快照、物理路径、内部别名与祖先循环检查都保留。文件及 ignore 配置均从 WorkspaceRoot 授权的句柄读取。
- 支持各级 `.gitignore`、`.ignore`，后者优先；不读取全局 ignore 或越过权限读取 `.git/info/exclude`。隐藏文件和既有跳过目录不参与搜索。
- 默认 200、最多 1000 条结果；只有确认存在额外匹配才标记 result_limit。扫描上限 5000 文件、2 MiB/文件、32 MiB/次；返回实际预算截断原因和跳过计数。ignore 文件最多 64 KiB，异常明确失败。
- 正则编译和扫描都在 spawn_blocking；零宽正则使用惰性结果，多行位置增量计算，避免按每个匹配重新扫描前缀或分配完整索引集合。

### 工具暴露

- Office、Code map、Code graph、Knowledge、Remote、Cron 可按需发现；文件、命令、终端、任务等核心能力常驻。memory 和 web 等其他工具不在本轮强制延迟名单。
- 仅包装发现元数据，原 descriptor / 校验 / 取消 context / 风险 / 权限 / 并发声明 / 只读投影均透传。
- 主 run 和子 run 都复用同一元数据策略；仍由各自 discovered set 保持发现隔离，发现不授予额外权限。
- Disabled 保持全量暴露；Auto 沿用现有阈值。测试曾发现只隐藏一个小工具反而增加 schema，因此小目录不激活发现；对真实主 registry 单独比较序列化 schema 成本。
- 来源名进入搜索快照，模型可直接按来源关键词发现，不必猜内部函数名。

## TDD 失败证据

1. 初始终端测试因缺少 adapter / open_command 契约失败；补实现后执行、游标、输入和隔离通过。
2. 取消后不再调用工具的测试超时，证明后台 PTY 未自动回收；加入取消监视后通过。
3. 调用在 open 途中被丢弃的测试超时；资源交接析构关闭后通过。
4. 10ms 调用预算结束后读取返回 unknown session；分离调用预算和会话寿命后通过。
5. 真实 PTY 初始返回 UnsupportedCapability；接既有 Direct backend 后指定命令退出、PowerShell stdin 和进程停止通过。
6. 搜索初始两个行为测试在旧字面实现失败；增强后通过。全量回归又检出无效目录契约、内部链接两个退化，收敛受控遍历后通过。
7. `.ignore` 优先级测试返回了被忽略的 keep.log，修复分层优先级及跳过目录的配置读取后通过。零宽正则、超大文件预算测试通过。
8. Office 工具在发现模式仍常驻的测试失败；包装发现元数据后隐藏成功，但成本测试显示发现工具自身说明抵消了收益（Office 三工具 18863 → 18877 字节）。精简重复说明后通过（18863 → 17845 字节）；主 registry 最终验收测量为 36 → 30 工具、30879 → 29469 字节（Enabled，非默认 Auto 一定触发的承诺，也非模型 token / 延迟实测）。
9. 两个独立 run 的真实 session ID 都是 local-pty-1，跨 run 游标身份测试失败；命令会话改随机 ID 后真实验收 4/4 通过。
10. 真实仓库回归证实 PTY 完成后仍读到旧 Git 状态；复用既有 GitContextMutation 守卫，覆盖命令打开、执行及关闭，修复后通过。
11. UTF-8 跨底层读取分片的测试复现汉字乱码；保留未完成的字节后缀及游标，下一次读取补齐，同一汉字只交付一次，修复后通过。

## 验证记录

- `cargo fmt --all -- --check`：最终复查通过。
- `cargo test -p deepagent-app-core --test terminal_command_tools --offline -j 1`：4/4 通过，真实 cmd / PowerShell 命令退出、stdin、停止后的进程 wait、跨 run 持久化身份。
- AppCore 当前测试目标 `terminal_service::`：15/15 通过；`approval_bridge::tests::`：25/25 通过。
- 主 run 注册准备验收：通过，注册时 execution_leases 保持 0，无模型请求，父 PTY 工具不进入子代理 registry。
- builtins 最终契约：搜索 4/4、终端 11/11 通过，包括调用丢弃、生命周期、16 会话容量、teardown 和真实 Git 缓存失效。
- `cargo test -p deepagent-builtins -p deepagent-terminal --offline -j 1 --no-fail-fast -- --test-threads=1`：builtins 单测 378 通过、3 失败、3 ignored；既有 Git 集成 3/3、搜索 4/4、终端（新增缓存用例前）9/9；terminal crate 单测 8/8、通知 3/3、锁 2/2。最后缓存用例已在上述最终契约命令补测。
- `cargo clippy -p deepagent-builtins -p deepagent-terminal --all-targets --offline -j 1 -- -D warnings`：通过；Cargo 清单另报告既有 deepagent-memory 未使用依赖警告（不属于 Rust lint，未扩大范围移除）。
- 最终工具发现 `cargo test -p deepagent-app-core --lib tool_manifest::tests --offline -j 1 -- --test-threads=1 --nocapture`：6/6 通过；首轮来源、权限、子发现隔离、小目录成本与同 run 动态暴露均覆盖。
- 使用同一最新 AppCore 测试目标再次执行主 registry 准备 1/1、终端服务 15/15、审批 25/25，均通过。
- MCP H-47 8 项串行复测仍在 fixture gate 超时处失败，尚未完成根因定位；不能断言全部由测试并行导致。本轮没有修改这些 lifecycle 实现。
- `cargo test --workspace --offline -j 1 --no-run` 已尝试；该命令会编译 AppCore 57、SSH 51 等大量独立目标。已完成共享库、Harness SDK / CLI / 协议部分编译后，主动停止该检查，转为 `cargo test --workspace --offline -j 1 --lib terminal -- --test-threads=1`，首次运行在参考依赖 async-openai-macros 的测试 exe 启动处报 0xc0000135 / STATUS_DLL_NOT_FOUND，库目标编译已完成。随后明确排除该测试包，执行 `cargo test --workspace --exclude async-openai-macros --offline -j 1 --lib terminal -- --test-threads=1`，108 项定向测试通过（含 AppCore 45 项）。这是库测试的 terminal 名称筛选，不是完整 workspace 全目标回归；target/ 下测试输出不提交。

已观察到的广域基线限制：builtins 早期全量 377 通过、3 失败、3 ignored；失败都在 Windows 创建文件 symlink fixture（OS 1314，缺少特权）。AppCore 一轮全量 1718 通过、36 失败、37 ignored，其中包含本轮的发现成本用例，另有 usage、MCP / 子代理时间敏感用例、插件 fixture 等失败；不能把整轮称为通过，也不能未经基线比对把其余失败全部断言为历史问题。后续只复测相关链路，并保留广域失败记录。

## 第二批实现与验收

- MCP resources：参考 Codex `handlers/mcp_resource.rs` 和官方 rmcp 3.12.0 的类型，复用既有 SDK transport / client / registry。`list_mcp_resources`、`list_mcp_resource_templates`、`read_mcp_resource` 按需发现；服务必须明确宣告 resources 能力。主 registry 注册只读取 ready 快照，资源列表查询延迟到实际调用。
- MCP resources 预算：最多 100 页、2048 条、64 KiB cursor、1 MiB 累计结果；拒绝重复 cursor、跨物理连接代际结果、未知 server、超时及取消。URI 由所选服务器解释，不会作为宿主文件路径打开。输出标记 untrusted，过滤协议 `_meta`，内容保持原样。不会对 resources/read 做自动重放。
- Patch：参考 Codex 的失败不发布和显式文件归属，使用 diffy 0.5.2（MIT OR Apache-2.0，MSRV 1.85，低于本项目 1.88）解析标准 unified diff；本地设计选择单文件 `{path, patch}`，避免假装多文件原子性。支持新增、修改、删除，不支持 rename / binary / 模糊行位置。现有文件要求完整且未过期的 read_file；复用 mutation、WorkspaceWrite 审批、原子发布、file_change 展示和 checkpoint。保留现有统一 LF / CRLF 及无末尾换行；混合换行明确拒绝并提示使用 edit_file，不静默整文件转换。
- LSP：参考 Claude Code 的 `LSPTool`、`LSPServerManager` 和 `LSPClient`，采用 async-lsp 0.2.4 / lsp-types 0.95.1（MIT OR Apache-2.0）处理协议、关联 ID 和类型化请求。单次调用拥有服务器，按需启动，完成后 shutdown / exit，失败或取消回收；不在 run 准备时探测、启动或预热。代价是每次查询承担服务器冷启动，尚无跨调用索引复用。
- LSP 首版操作：hover、definition、references、implementation、document_symbols、workspace_symbols；位置使用 1-based UTF-16，不开放 rename / applyEdit 或任意协议方法。按 WorkspaceRoot 授权读取最多 2 MiB UTF-8，输出最多 256 KiB，返回位置必须属于授权本地路径。SDK 输入前限制帧头 8 KiB、帧体 1 MiB、累计流 32 MiB，避免 Content-Length 触发无界分配。
- LSP 仅本地 Direct 注册，首版只接主会话，子代理不继承；SSH、Sandboxie、Windows Sandbox 不会回退宿主启动。命令来自 user / managed settings 的 `lspServers`，按来源层处理，项目配置不能替换可执行文件。环境使用既有 RuntimeBroker，探测与启动放入阻塞任务。查询工具要求 ReadOnly + ShellSafe 权限及 High 风险审批，不提供只读投影；语言服务器本身是获准执行的本地代码，查询 API 不是操作系统的只读隔离。Windows 复用 MCP 已有的 suspended spawn / Job Object 进程树所有权；其他平台仅直接子进程退出得到首版保证，未做桌面实测。

用户级 `.deepagent/settings.json` 的配置示例（可执行文件需自行安装；不改项目内配置）：

```json
{
  "lspServers": {
    "rust": {
      "command": "rust-analyzer",
      "args": [],
      "extensionToLanguage": { ".rs": "rust" }
    }
  }
}
```

配置快照在下一次 run 生效；managed 的同名配置可覆盖，`null` 可删除。此轮不新增设置 UI，不自动安装用户语言服务器。真实验收服务器仅放在被忽略的 target/ 下。

第二批 TDD 记录：

1. resource-only peer 注册错误调用 tools/list，RED 复现后根据 SDK capabilities 跳过不支持的方法；底层分页等和真实 SDK stdio 五项验收已通过。
2. 主会话装配测试 RED 证明 resources 底层可调用但没有注册给模型，补注册后 GREEN；准备阶段没有额外资源发现 IO。
3. Patch 初始缺少工具，RED 后完成标准 diff 及 mutation 接入；增删改、坏输入、过期读、取消、多文件边界与后续 hunk 失败测试通过。
4. Patch 真实 ToolExecutionPipeline 测试 RED：文件已写入但 checkpoint evidence 为 0，补统一路径映射与文件事件分类后 GREEN，未批准不写入、批准后展示及 checkpoint evidence 均通过。
5. LSP 初始没有 backend / host service 的 RED 已记录；授权路径、UTF-16 和工具元数据契约初版通过。主机配置来源与注册缺口也已先记录 RED 后实现。
6. 当前 Windows 集成验收：六种类型化请求、SDK 握手 / didOpen / shutdown / exit、取消与 deadline、拒绝 1 GiB Content-Length、服务器及后代退出，以及真实 rust-analyzer document_symbols，5/5 GREEN；Patch checkpoint / strict 写后校验 2/2 GREEN。真实服务器为官方 2026-11-30 Windows x64 资源，SHA-256 `54c1103bd2e9fa94a9814aebd053f0dd9a80a3b260830e5333ce448cbfc18a61`，二进制不提交。此测试确认真实解析，尚未验收大型项目跨文件索引完成时间，也没有默认承诺首次查询时全项目索引已完成。
7. Windows CRLF 文件接收模型 LF hunk 的测试先失败；补 canonical view 并保持原字节的观察/发布比较后，统一 CRLF、无末尾换行及混合换行拒绝均 GREEN。单独编译 builtins 测试还暴露了 fixture 对上层 URL serde 特性的隐式依赖，改用 URI 字符串后独立运行通过。
8. Patch 未进入 strict verifier、前端未识别 file_change 预览的测试均先 RED；接现有 verifier 和事件类别投影后 GREEN。没有另加校验器、diff 服务或文件提交链。

第二批最终验证：

- `cargo test -p deepagent-builtins --test patch_contract --test lsp_contract --offline -j 1`：5 + 2 项通过。
- `cargo test -p deepagent-app-core --test lsp_service --test patch_checkpoint --offline -j 1 -- --include-ignored --test-threads=1`：5 + 2 项通过，显式指定已校验的 rust-analyzer 和可用 Node；真实服务器验收实际执行，没有跳过。
- MCP `resource_only_server`、`resources`、`resources_stdio`：1 + 3 + 1 项通过，包括真实 rmcp stdio。因此新增契约/集成目标共 19 项通过。
- 最新 workspace 库测试目标补测：MCP client 16/16；Windows Job Object 12/12（仅子进程入口 fixture ignored）；AppCore resources 注册 1/1、真实主 registry 准备 1/1、工具发现 6/6、配置/权限来源 17/17，共 53 项定向回归通过。
- `cargo test --workspace --exclude async-openai-macros --offline -j 1 --lib lsp_ -- --test-threads=1`：库目标编译及 LSP 名称筛选测试通过（1 项实际测试，其余被筛选）。排除项沿用前述缺少 DLL 的参考依赖限制；不是完整 workspace 全目标回归。
- `cargo fmt --all -- --check`：当前工作区通过。前端 `check-tool-presentation.test.cjs` 10/10，通过实际生产投影及已有行展开测试；可用 Node 直接执行 `tsc --noEmit`、`vite build` 通过。Vite 仍报告依赖 externalization / chunk size 警告，未做桌面实机 UI 验收。
- 完整 `pnpm build` 在旧 Node v24.18.1 绑定处失败，未修改机器配置或重新安装用户环境；上述类型与生产构建是直接执行对应入口的结果，不将其描述为完整 pnpm 流水线通过。
- strict Clippy 已运行但未通过：先被 `loop_engine.rs` 的既有 type_complexity 阻塞；加 `--no-deps` 检查本轮相关 crate 后，AppCore 仍有 `mcp_preparation/server_startup.rs`、`subagent_view.rs`、`computer_control/native/windows.rs`、`computer_control/native.rs` 的既有告警。没有修改这些文件、加 lint allow 或绕过门禁。本轮没有宣称全量 lint / 全量测试通过。
