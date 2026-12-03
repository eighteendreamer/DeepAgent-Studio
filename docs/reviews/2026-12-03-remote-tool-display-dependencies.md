# 远程工具空白展示与依赖误判

日期：2026-12-03。范围：Tauri 对话工具卡片、SSH 依赖检查和安装结果传递。保留既有连接、权限与审批边界；不安装用户远程软件、不改软件源。

## 记录核实

只读查询本机事件账本，按工具调用 ID 关联开始和完成事件，未导出完整对话、凭据、主机地址或用户文件：

| 调用 | 实际参数/结果 | 环境 |
| --- | --- | --- |
| `remote_require` | 请求 `antiword`、`libreoffice`、`python3`；返回前两项缺失、APT 安装建议，约 3ms | 缓存的远程主机探测结果 |
| 第一次 `remote_install` | `commands/packages: [antiword]`，`update_index: false`；远程退出 100，`Unable to locate package antiword`，约 112ms | 当前 SSH 连接对应的远程服务器 |
| 第二次 `remote_install` | `update_index: true`；120014ms 后超出工具预算，被放弃等待 | 同一远程安装路径，记录不证明安装成功 |

源码生成的 APT 命令分别为 `apt-get install -y antiword`，以及更新开启时的 `apt-get update` 后接安装。包查找失败仅证明当时 APT 无法从已知索引找到该包；无法仅凭这段记录判定是索引未更新、软件源未启用还是仓库不提供。第二次超时也没有保留足够阶段证据，不能断言更新索引已经完成。

本机 `%USERPROFILE%/.deepagent/files/runtimes/office/libreoffice-26.2.4.2/program/soffice.exe` 存在，`soffice.com --version` 实际返回 LibreOffice 26.2.4.2。本机资源正常不等于远程可用。资源页“16/16”是本机注册资源的安装计数；注册表没有 antiword 资源，也不表示所有可能的第三方命令都已安装。

本机 RuntimeService 的 Node/Python/Java 默认项目/PATH 优先、托管资源兜底。`remote_require`/`remote_install` 使用 SSH，不调用本机 RuntimeService 安装器；不会把 Windows 的 soffice.exe 放到远程 Linux 执行。需要本机转换远程文件时，应走明确的下载/本机处理链路，不能静默改变执行位置。

## 确定的缺陷与修复

1. **展示投影丢失语义**：后端把 `remote_require`、`remote_install`、`remote_probe` 归到粗类别 `command_execution`；前端只读 `command/cmd`，创建空终端详情，并隐藏原本完整的 JSON 结果。现在前端按实际工具 schema 展示这三种操作，兼容旧记录类别；真实工具名可见，展开显示请求参数、返回结果及远程 SSH 作用域。其他没有命令文本的工具使用通用详情，不制造空终端；真实命令不再加固定 `$` 提示符。
2. **未探测被当成未安装**：固定基础探测清单没有 antiword、LibreOffice；`map.get(name).unwrap_or(false)` 因此恒判缺失，十分钟缓存还会保留已知命令的旧状态。显式依赖检查现在在同一 SSH 连接上，对本次请求名称执行即时 `command -v`，覆盖缓存的命令布尔值；保留 Unix 名称大小写，引用输入，15 秒超时，返回缺项/失败视为查找错误。基础环境探测仍复用现有缓存，不增加后台轮询。
3. **安装失败记录丢失**：旧 `exec_remote_raw` 在非零退出时只保留 stderr 的异常，丢 stdout 和实际执行命令。安装路径现在保留 `commands_run`、stdout、stderr 和失败状态，遇第一个非零退出停止后续步骤，不把尝试安装的包标作已安装。通用 SSH/传输命令的行为保持原契约。
4. **工具层状态不一致**：`RemoteInstallTool` 原先无条件把返回值包装为成功，即使内部 `ok:false`。修复后保持安装结果的失败状态，同时保留结构化结果供模型与页面查看。

这些是当前项目已有工具协议上的本地修复，使用既有 ToolOutput、SSH execute、CodeBlock 与回归夹具，没有引入新工具、新连接层或第二套资源缓存。

## 查找边界

实时查找覆盖该 SSH exec 环境的 PATH 和显式命令路径，不遍历整台服务器的文件系统。用户交互终端中临时 `export PATH`、conda 激活、alias/function 可能与独立 SSH exec 环境不同；本轮不假装两者是同一个 shell，不向可见终端注入脚本。版本约束仍沿用既有 runtime 版本比较语义。

“command 可发现”不等于软件一定能处理当前输入；也不能把 LibreOffice 与 antiword 当作相同命令。自动新增软件源、全盘扫描、下载未知二进制及改写远程登录环境不在本轮操作中。

安装仍受既有权限及总工具预算控制。外层 120 秒放弃等待不能证明远程包管理器已退出，历史超时记录需要如实保留；本轮没有通过加长超时或自动再次安装来掩盖问题。

## 验证

- 前端 TDD：新增三项先失败，修复后工具展示 14/14；远程对话/折叠/响应相关回归 37/37，最终合跑 51/51；TypeScript 检查通过。
- 真实生产 React 组件、Edge headless、合成数据：展开 remote_require、remote_install 和 bash，断言实际工具名、请求参数/结果、安装错误、命令内容，无伪造 `$`、无 pageerror；截图已检查。产物位于忽略目录 `apps/desktop/target/remote-tool-fix/`。
- SSH TDD：隔离 loopback 服务器，旧实现复现固定清单误判及命令小写；实时查找实现复测通过。新增包管理失败保留记录的断言再次使旧安装路径失败，修复后通过。三个查找单测通过，其中真实 Bash 实际执行生成脚本，验证可发现函数/命令、不执行名称里的命令替换；安装工具状态映射单测先失败、修复后通过。
- `cargo fmt --all -- --check` 通过。`pnpm build` 实际运行，仍被本轮未修改的两项既有 `test:hover-info` 断言拦截，未宣称完整构建通过；生产组件夹具打包及浏览器验收独立通过。没有重复运行此前耗时过长的 workspace 全量测试，也没有进行用户远程服务器实装验收。
- 实测本机 LibreOffice 版本，不连接用户远程服务器做安装验证。

## 复核入口

`apps/desktop/src/components/chat-timeline/toolPresentation.ts`、`ProcessToolRow.tsx` 是共享展示入口；`crates/deepagent-ssh/src/service/dependency_lookup.rs` 负责显式命令查找，`service.rs` 保留原连接与安装入口；`crates/deepagent-builtins/src/remote_tools.rs` 映射 ToolOutput 状态。测试位于 `check-tool-presentation.test.cjs`、SSH `tests/remote_require.rs` 和对应单元测试。
