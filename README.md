<p align="center">
  <img src="apps/desktop/src-tauri/icons/icon.png" width="112" height="112" alt="DeepAgent Studio 蓝紫色鲸鱼标志">
</p>

<h1 align="center">DeepAgent Studio</h1>

<p align="center">
  <strong>在自己的项目里，让 AI 读代码、改文件、跑验证。</strong><br>
  支持 DeepSeek 原生能力的桌面编程工作台，提供命令行和 TypeScript SDK。
</p>

<p align="center">
  <a href="https://github.com/eighteendreamer/DeepAgent-Studio/releases"><img alt="GitHub Releases" src="https://img.shields.io/github/v/release/eighteendreamer/DeepAgent-Studio?label=Release&amp;color=5355db"></a>
  <a href="https://github.com/eighteendreamer/DeepAgent-Studio/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/eighteendreamer/DeepAgent-Studio/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MITNC-1.0 源码可见许可" src="https://img.shields.io/badge/License-MITNC--1.0-7051ce"></a>
</p>

<p align="center">
  <a href="#安装"><b>安装</b></a> ·
  <a href="#第一个任务"><b>第一个任务</b></a> ·
  <a href="#任务如何执行"><b>运行原理</b></a> ·
  <a href="#工作台"><b>工作台</b></a> ·
  <a href="#从源码运行"><b>开发</b></a> ·
  <a href="#文档"><b>文档</b></a>
</p>

修复一个问题时，你可能想先查清它来自哪次提交，再决定要不要让 AI 修改代码。DeepAgent Studio 把对话、项目文件、终端和 Git 差异放在同一个工作区。你可以先要求只读分析，确认方案后再批准操作，最后对照改动和测试输出验收。

桌面端使用 **Tauri 2 + React**。底层的 **Rust 运行时**也服务于命令行和应用集成。会话与执行事件保存在本机，即使关掉窗口，仍可以回来查看之前的任务记录。

## 安装

从 [GitHub Releases](https://github.com/eighteendreamer/DeepAgent-Studio/releases) 选择 **DeepAgent Studio 桌面应用**的发布版本。标有 `pets` 或 `cua-driver` 的独立资源包不包含桌面程序。

| 平台 | 如何选择 |
| --- | --- |
| Windows x64 | 优先选 `DeepAgent-Studio-Setup-x64.exe`。需要原生向导时选择 `*-setup.exe`。 |
| macOS | 根据芯片选择 Apple Silicon 或 Intel 构建。 |
| Linux | 选择与发行版兼容的安装包。 |

具体文件以该版本的发布附件为准。Windows 安装器默认安装到当前用户目录，用普通用户身份运行即可。缺少 WebView2 时，安装引导会转到原生向导，可能需要联网下载运行时。

### 首次启动

1. **连接模型**。选择服务商，按提示填写服务地址和 API Key，获取模型列表后选择要使用的模型。
2. **初始化资源**。向导检测本机与应用托管的环境，只列出缺少的项目。确认后点击「一键安装并初始化」。如果没有待处理项，向导会跳过这一步。
3. **选择执行环境和权限**。确认当前项目可访问的目录，以及哪些操作需要你批准。
4. **打开项目**。选择一个本地文件夹，新建对话。第一次体验建议选一个已经纳入 Git 管理、方便查看改动的项目。

<details>
<summary><b>电脑上已有 Node.js、Python 或 Java，还要再装一份吗？</b></summary>

初始化按环境是否存在判断。例如本机已有 Python 3.14，即使资源目录推荐的是其他版本，向导也不会仅因版本不同要求重装。特定插件或语言服务需要的版本和包管理器，在使用该功能时另行检查。

内置插件需要 Node.js 依赖时，向导先准备运行环境，再处理依赖。后续可在「设置 → 按需下载资源」查看系统可用版本、下载其他版本或切换托管默认值。这里的默认值只影响应用的环境选择，不会改写系统全局的 Python 或 Node.js。

</details>

## 第一个任务

打开本仓库，先试一个可以自己核对结果的问题。

```text
只读分析「按需下载资源」页面。假设我装了两个 Python 版本，
又在下拉菜单里选了一个没装的版本，已安装数量和磁盘占用应该怎么算？
请指出负责筛选的前端代码、提供安装状态的后端代码，以及能验证结论的测试。
```

接着让它执行一次范围明确的验证。

```text
在 apps/desktop 下运行 node --test scripts/check-runtime-resource-lifecycle.test.cjs。
只报告与多版本统计有关的断言和实际结果。不要下载资源，也不要修改文件。
```

你可以对照[资源页](apps/desktop/src/components/settings/RuntimeResourceSettings.tsx)、[运行环境服务](crates/deepagent-app-core/src/runtime_service/)和[回归用例](apps/desktop/scripts/check-runtime-resource-lifecycle.test.cjs)检查回答。

**怎么判断结果正确？** 安装两个 Python 版本，已安装数量只增加一个资源家族，磁盘占用要加上两个版本的大小。临时选中第三个未下载版本，不应让 Python 同时出现在「已安装」和「未安装」里。上面的组件测试使用模拟数据，真实下载安装需要另做桌面验证。

## 任务如何执行

```mermaid
flowchart LR
    A[用户请求] --> B[结合项目和会话选择工具]
    B --> C{权限检查}
    C -->|允许| D[执行工具]
    C -->|需确认| E[等待用户决定]
    E -->|批准| D
    E -->|拒绝| F[返回拒绝原因]
    C -->|禁止| F
    D --> G[读取结果与验证输出]
    G -->|还需处理| B
    G -->|完成| H[汇总结果]
```

| 你关心的问题 | 可以检查的地方 |
| --- | --- |
| AI 根据什么判断？ | 项目文件、`AGENTS.md`、`.deepagent/rules/`、当前会话和检索到的记忆会影响上下文。 |
| 它准备执行什么？ | 遇到需要确认的工具调用，先查看工具、参数、作用范围和审批原因。 |
| 它实际改了什么？ | 对照 Git 差异、终端输出和工具结果。启用自动验证后，运行时可根据变更选择构建、测试或检查步骤。 |
| 中断之后还能看什么？ | 会话记录和运行事件可从 SQLite 重新读取。SDK 可以从保存的检查点继续读取事件，恢复读取不会重新执行命令。 |

[系统架构图](system-architecture.svg) · [业务流程图](system-business-flow.svg) · [运行时源码](crates/deepagent-runtime/src/) · [事件存储](crates/deepagent-persistence/src/)

## 工作台

| 场景 | 使用方式 |
| --- | --- |
| 熟悉陌生仓库 | 从文件树或项目地图进入源码，引用文件提问，结合终端和 Git 历史定位改动。 |
| 处理多步任务 | 在同一项目中按任务组织会话。需要比较不同方案时，可分叉会话，或把独立工作交给子代理。 |
| 复用团队经验 | 用项目规则约束执行方式，用技能保存重复流程，用记忆和知识库找回背景资料。 |
| 接入外部工具 | 在 MCP 服务器设置里配置连接，或通过插件添加工具和技能。 |
| 管理本机资源 | 按需下载运行环境和语言服务，切换默认版本，检查更新，创建或校验配置备份。 |

### 在聊天里管理应用

先问「当前会话能做哪些系统管理操作？」再说明要改什么、作用于哪里、是否需要先预览。

- 「比较 Playwright 和 Chrome DevTools 两个 MCP 的用途，先别安装。」
- 「为所有项目安装 Playwright MCP，完成后测试连接。」
- 「列出本机的配置备份，校验最近一份能否恢复，先不要恢复。」

管理写操作依赖本地可写的 Direct 主会话和相应授权。只读会话、远程会话、沙箱和子代理可用的工具不同。应用不会为了完成请求自动放宽执行权限。恢复点用于本机配置恢复，不能替代项目文件备份。

[在聊天里管理 MCP](docs/mcp-chat-management.md) · [更新、备份与恢复](docs/chat-maintenance.md)

## 模型与权限

- **模型接入**。支持 DeepSeek 的流式输出、思考内容和工具调用。其他服务可按实际接口选择 Chat Completions、Responses 或 Messages。模型是否支持图片、推理或工具调用，取决于所选服务和模型。
- **配置范围**。应用使用自身保存的设置、`.deepagent/settings.json`、`.deepagent/settings.local.json`、运行参数和管理员策略。其他客户端的配置不会自动生效。
- **数据去向**。本地保存会话不代表推理在本地完成。使用远程模型时，请求会包含完成任务所需的上下文。连接外部 MCP、运行插件或执行命令前，请检查数据范围与授权。
- **权限控制**。审批决定某次操作能否执行，沙箱限制执行环境可访问的资源。面对不熟悉的仓库，先以只读方式检查项目规则、外部命令和 Hook。

## 命令行与 SDK

本机已有 `deepagent` 命令时，在项目目录运行。使用源码开发时，可以从仓库根目录把 `deepagent` 替换为 `cargo run -p deepagent-cli --`。

```bash
deepagent chat
deepagent run --json "只读分析项目入口，列出关键文件"
deepagent tools list
deepagent sandbox status
```

接入编辑器或自动化程序时，用 `deepagent server --transport stdio` 启动本地服务。[@deepagent/sdk](packages/sdk/README.md) 支持按会话读取历史事件并跟随新事件，协议定义见 [Harness Protocol](crates/deepagent-harness-protocol/src/)。

## 从源码运行

安装桌面发布包的用户可以跳过本节。开发环境需要 Git、Rust stable、Node.js、pnpm 和系统对应的 Tauri 构建依赖。Rust 工具链见 [rust-toolchain.toml](rust-toolchain.toml)，桌面发布工作流使用 Node.js 22 与 pnpm 10 构建前端。

```bash
git clone https://github.com/eighteendreamer/DeepAgent-Studio.git
cd DeepAgent-Studio/apps/desktop
pnpm install --frozen-lockfile
pnpm tauri dev
```

`pnpm tauri dev` 会先构建 CLI 旁车，再启动 Vite 和桌面窗口，首次编译可能需要较长时间。只运行 `pnpm dev` 可预览前端，但无法验证原生文件选择、进程管理或真实资源安装。

<details>
<summary><b>Windows 构建准备</b></summary>

安装 Visual Studio 的「使用 C++ 的桌面开发」工作负载和 Windows SDK。Git SSH 的静态 OpenSSL 构建还需要原生 Windows Perl。桌面脚本优先复用 `OPENSSL_SRC_PERL`、`PERL` 或 PATH 中的原生 Perl。Windows x64 缺少合适版本时，脚本会下载并校验 Strawberry Perl，缓存在 `%LOCALAPPDATA%\DeepAgent-Studio\native-tools`，不修改系统 PATH。

在仓库根目录直接运行 Rust 测试时，可用 `.\scripts\cargo-native.bat test -p deepagent-app-core --lib` 复用同一套准备逻辑。

</details>

<details>
<summary><b>构建与测试命令</b></summary>

在仓库根目录检查 Rust 工作区和独立的 Tauri 工程。

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
```

在 `apps/desktop` 中运行前端测试、构建前端或生成桌面安装包。

```bash
node --test scripts/check-runtime-resource-lifecycle.test.cjs
pnpm build
pnpm tauri build
```

完整桌面构建会准备旁车和内置资源。签名、发布与系统依赖见[桌面发布工作流](.github/workflows/release-desktop.yml)。

</details>

## 文档

| 主题 | 入口 |
| --- | --- |
| 安装和维护 | [Windows 安装引导](apps/installer/README.md) · [资源下载与校验](docs/按需资源下载Hash记录与验证.md) |
| 构建扩展 | [插件开发](docs/plugin-development.md) · [示例插件](examples/plugins/contract-demo/README.md) · [工具发现](docs/plugin-tool-discovery.md) |
| 程序集成 | [TypeScript SDK](packages/sdk/README.md) · [MCP 客户端](crates/deepagent-mcp/README.md) · [CLI 源码](apps/cli/src/) |
| 参与开发 | [协作约定](AGENTS.md) · [界面规范](docs/design/DESIGN.md) · [持续集成](.github/workflows/ci.yml) |

欢迎通过 [Issues](https://github.com/eighteendreamer/DeepAgent-Studio/issues) 反馈问题。请附上应用版本、操作系统、复现步骤、预期与实际结果。提交日志或截图前请移除密钥、私人对话和敏感路径。

## 许可证

DeepAgent Studio 自有代码与文档采用 [MIT + NO CLAUDE（MITNC-1.0）](LICENSE)，标识为 `LicenseRef-MITNC-1.0`。这是一份带有授权对象限制的源码可见许可。使用、修改、商用及再分发的条件以许可原文为准，尤其请阅读第 2 条。此前按 Apache-2.0 发布的版本保留原授权。许可模板来自 [the-shop/mitnc](https://github.com/the-shop/mitnc)。

第三方组件沿用各自许可，详见[第三方声明](THIRD_PARTY_NOTICES.md)。桌宠角色与动画另有 CC BY-NC-SA 4.0 授权要求，见[蓝毛小女仆署名](apps/desktop/src-tauri/resources/pets/dsh-pet/ATTRIBUTION.md)和[其他角色素材许可](apps/desktop/src-tauri/resources/pets/dsh-pet/ai-pet-7in1/LICENSE-ASSETS.md)。

**作者**　程序员Eighteen · [eighteenthstuai@gmail.com](mailto:eighteenthstuai@gmail.com)
