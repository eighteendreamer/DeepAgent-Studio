# DeepAgent Studio

一个 **DeepSeek 原生的 Agent 运行时平台**，并在其上构建了桌面 IDE —— 不只是一个AI 聊天应用。核心是一个可验证、可回放的运行时内核（上下文工程、思考模式持久化、子代理编排、自愈验证、安全/权限、MCP），并通过 Tauri + React 桌面应用对外呈现。

> 路线图与 crate 清单：[`开发计划.md`](./开发计划.md)。设计理念：
> [`开发提示词.md`](./开发提示词.md)。架构总览：[`ARCHITECTURE.md`](./ARCHITECTURE.md)。
> 与 Claude Code 的差距分析：[`Claude_Code_差距与开发文档.md`](./Claude_Code_差距与开发文档.md)。

## 当前状态

**内核已完成，桌面平台已连通。** 整个工作区由 **33 个内核 crate + 一个无头 CLI +
一个 Tauri 桌面应用**组成，构建干净、Lint 干净（`clippy -D warnings`），并由 **2485 个
通过的测试**覆盖（`cargo test --workspace`）。

Phase A（让平台真正可用）和 Phase B（声明式配置面）已全部完成；Phase C
（平台化与可观测）进行中。

### 已实现的能力

**运行时内核**

- Cargo 工作区，33 个内核 crate，以 SQLite 上的**仅追加事件存储**（带版本化迁移）
  作为全系统的唯一真相来源。
- **会话管理器**：纯从事件折叠出的 replay + 崩溃恢复，并支持 **fork / rewind /
  export**（Markdown · JSON transcript 导出）。
- **Agent 运行时循环**（THINK → EXECUTE → OBSERVE）驱动可插拔的模型代理，带流式
  `RuntimeEvent` 事件通道。
- **上下文工程**：五层上下文流水线、Token 预算、结构化压缩、工作区扫描。
- **多层记忆** + Anthropic 风格的 8 阶段情境化检索（跨会话持久化）。
- **DeepSeek 原生模型层**：SSE 流式、tool_calls 合并、思考模式 reasoning 持久化。
- **工具与安全**：能力注册表 + 权限/风险模型，内置工具
  （read/write/edit/multi_edit/glob/grep/bash/todo/task_list/web_fetch/web_search），
  WASM（Wasmtime）工具沙箱，以及 `SandboxedTool`。
- **Hook 与权限**：9 点 Hook 生命周期、声明式权限规则（`allow/ask/deny`）、声明式
  外部 Hook（`hooks.json`）、带三档策略的人工审批门控。
- **子代理**：DAG 调度器 + git worktree 隔离。
- **自愈验证**：验证器套件 + 反思 + 循环检测。
- **MCP**：`.mcp.json` 配置、JSON-RPC 客户端、stdio + HTTP/SSE 传输、命名空间化的
  远程工具、可视化配置 + 实时工具注册。

**桌面应用（Tauri v2 + React）**

- 登录/引导流程：连接时**校验 API Key**（无效则拒绝放行；Key 存入操作系统钥匙串，
  绝不落盘），并支持退出登录。
- 多项目侧边栏（项目 = 文件夹 → 其下挂会话）；原生选择文件夹对话框；新建会话自动
  归属当前活跃项目。
- 流式聊天 + token 实时渲染 + 审批对话框；会话 fork/rewind/export 可从聊天菜单触发。
- 设置：模型发现、审批策略、权限规则、`hooks.json` 编辑器、MCP 服务器可视化管理。
- 可用的 Terminal 与 SideChat 面板；自定义无边框标题栏。
- 310 个 Tauri 命令将 React UI 桥接到 `deepagent-app-core`。

## 环境要求

- Rust（stable，1.80+）；仓库通过 `rust-toolchain.toml` 锁定工具链。
- Node.js + [pnpm](https://pnpm.io/)（用于桌面 UI）。
- 内置 SQLite（无需系统安装）。
- Windows 源码构建需要 MSVC C++ 工具链；Git SSH 使用静态 OpenSSL，因此还需要原生 Windows Perl。
  `pnpm tauri dev/build` 会优先复用 `OPENSSL_SRC_PERL`、`PERL` 或 PATH 上的原生 Perl；
  Windows x64 缺失时从 Strawberry Perl 官方发布下载固定版本并校验 SHA-256，缓存到用户的
  `%LOCALAPPDATA%\DeepAgent-Studio\native-tools\`，不修改系统 PATH。首次下载约 290 MB，
  后续复用；Git/Cygwin Perl 不适用。这样清理仓库 `target/` 不会删除已安装的构建依赖。
  直接执行 Cargo 时需自行提供原生 Perl，或将 `OPENSSL_SRC_PERL` 指向上述缓存的 `perl/bin/perl.exe`。
  已显式配置 `OPENSSL_NO_VENDOR=1` 的开发环境继续使用自己的 OpenSSL。安装包用户无需安装这些构建工具。
- 一个 DeepSeek API Key 才能进行真实对话（在应用登录界面输入；存入操作系统钥匙串）。

## 快速开始

### 内核（无头）

```bash
# Windows 推荐使用这个包装器；它会在 target 被清理后自动准备固定版本的
# Strawberry Perl，并把 OPENSSL_SRC_PERL 只传给本次 Cargo 子进程。
scripts\cargo-native.bat test --workspace --offline

# 运行完整测试套件（离线）
cargo test --workspace --offline

# 运行端到端内核演示：打开数据库，跑一个脚本化代理执行一次工具调用，
# 然后纯从事件日志恢复会话。
cargo run -p deepagent-cli
```

`scripts\cargo-native.bat` 只在 Windows MSVC 构建需要时下载并缓存 Perl，下载包会
做 SHA-256 校验，缓存位于用户本地应用缓存目录，不会修改系统 PATH。桌面端的
`pnpm tauri dev/build` 已经自动走同一套准备逻辑；Linux/macOS 和显式设置
`OPENSSL_NO_VENDOR=1` 的环境不会执行这一步。

### 桌面应用

**Windows 安装**：在 [Releases](https://github.com/eighteendreamer/DeepAgent-Studio/releases)
选择 `DeepAgent-Studio-Setup-x64.exe`（品牌引导程序，首次加入本次发布流程；发布成功后可下载）。
默认安装到当前用户目录，不需要管理员权限。自定义页可选择目录、桌面/开始菜单入口、
用户 PATH 与登录启动。点击“立即体验”后，安装器退出，由主程序播放现有启动动画。

品牌引导程序内嵌原始 NSIS 包；没有 WebView2 时，在创建 HTML 窗口之前回退到原生安装向导。
缺少 WebView2 的机器仍需联网安装运行时；离线环境请提前部署 Microsoft 官方运行时。
原 `*-setup.exe` NSIS 包仍保留，用于原生向导和自动更新；`latest.json` 不指向品牌引导程序。
macOS 与 Linux 安装包不变。构建说明见 [`apps/installer/README.md`](apps/installer/README.md)。

```bash
cd apps/desktop
pnpm install
pnpm tauri dev      # 编译 Rust 外壳 + 打开桌面窗口
```

桌面入口会先用 Cargo 构建当前 CLI，并生成 Tauri 要求的
`apps/desktop/src-tauri/binaries/deepagent-<target-triple>[.exe]`。
清理 `target` / `binaries` 后不需要手工找回旧二进制；首次启动会重新编译。
开发时先完成 CLI 构建再启动 Tauri，避免冷编译占用前端服务器的等待窗口；
`pnpm tauri build` 则由构建前置 hook 按实际目标和 debug/release 模式准备旁车。
如果直接调用 Cargo 构建桌面端（不经过 Tauri CLI），需先在 `apps/desktop`
运行 `node scripts/prepare-sidecar.cjs dev`；交叉编译时设置对应
`TAURI_ENV_TARGET_TRIPLE`。生成物仍不提交 Git。

> 原生选择文件夹对话框、API Key 校验等桌面特性，只在 Tauri 窗口
> （`pnpm tauri dev`）中生效，纯 `pnpm dev` 的浏览器预览下不可用。

### 配置来源

模型选择使用本系统保存的设置，以及显式指定的 `.deepagent/settings.json`、
`.deepagent/settings.local.json`、运行参数和 DeepAgent 管理员策略。
运行时只自动加载本系统的配置；用户目录和项目目录中的其他客户端配置不参与解析，
不提供第三方模型别名兼容或配置导入开关。指令使用 `AGENTS.md` 和 `.deepagent/rules/`，
命令使用本系统命令目录。

## 目录结构

```text
crates/
  deepagent-core         领域原语（ids、events、tasks、messages、clock）
  deepagent-tracing      tracing + 进程内 metrics
  deepagent-persistence  sqlite、迁移、仅追加事件存储、文档存储
  deepagent-session      会话管理器（replay + 恢复 + fork/rewind）
  deepagent-context      提示词编译 AST + Token 预算 + 上下文流水线
  deepagent-memory       多层记忆 + 情境化检索
  deepagent-tools        工具 trait、能力注册表、权限、WASM 沙箱
  deepagent-builtins     内置工具集（文件/bash/todo/web）+ 安全守卫
  deepagent-intent       输入调度（slash/附件/UserPromptSubmit）
  deepagent-skills       SKILL.md 发现、渐进披露、安装
  deepagent-prompts      frontmatter 命令/代理 + 系统提示组装
  deepagent-runtime      Agent 运行时循环 + 流式事件 + 审批
  deepagent-models       DeepSeek 客户端（SSE、思考模式、模型发现）
  deepagent-hooks        Hook 生命周期 + 权限规则 + 外部 hooks.json
  deepagent-workspace    工作区扫描器 → 快照
  deepagent-verification 自愈式 验证/反思 循环
  deepagent-planner      计划 DAG + 规划策略
  deepagent-subagents    DAG 调度器 + worktree 隔离
  deepagent-observation  Agent 时间线 + 会话统计 + transcript 导出
  deepagent-security     密钥扫描器 + CI 门禁
  deepagent-knowledge    知识库（vault / entry / capture / base）
  deepagent-app-core     应用服务门面（DTO + 面向任意 UI 的服务）
  deepagent-harness-protocol  机器协议 DTO（thread/turn/approval/tool-list）
  deepagent-mcp          Model Context Protocol 客户端 + 传输 + 适配器
  deepagent-codegraph    原生代码图谱（tree-sitter + SQLite/FTS5 + 项目地图投影）
  deepagent-ssh          远程开发（SSH 会话与文件）
  deepagent-terminal     终端能力
  deepagent-vision       本地图像分析（metadata/color/ascii/layout/OCR）
  deepagent-mobile-core/-protocol/-runtime/-android/-ios  移动端设备代理
apps/
  cli                    无头端到端演示驱动
  desktop                Tauri v2 + React 桌面应用
```

## 许可证

DeepAgent Studio 的自有代码和文档采用 [MIT + NO CLAUDE License（MITNC-1.0）](./LICENSE)，标识为 `LicenseRef-MITNC-1.0`。这是一份源码可见许可。由于第 2 条排除了特定授权对象，它不符合 OSI 的开源定义。

除第 2 条列出的 Anthropic、关联方及代表其行事的人员和系统外，使用者可按协议使用、修改、分发和商用。独立用户为自身目的可以自行选择工具。再分发时须保留版权声明、许可声明及第 2 条限制，具体范围以英文原文为准。

此前按 Apache-2.0 发布的版本保留原授权。REA 与电脑控制插件中由本项目编写的包装代码采用 MITNC-1.0。第三方代码、资源及另有许可声明的组件沿用各自许可，详见[第三方声明](./THIRD_PARTY_NOTICES.md)。许可模板来自 [the-shop/mitnc](https://github.com/the-shop/mitnc)。

### 作者
程序员Eighteen

### 联系
Gmail：eighteenthstuai@gmail.com
