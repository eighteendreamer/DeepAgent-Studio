# DeepAgent-Studio 商店打包工具 v4.1

## v4.1 修复测试时重复写入公钥的问题

仅当 prepare-sidecar.cjs 作为命令行入口执行 tauri build 时才记录公钥。测试通过 require 导入模块时不会写入 sandbox-pin.txt。保留独占创建、打包前验签与原项目测试。

适配提交 `bd0048ea44d3d7241c5f138d3a0d64610390af2a` 的 Windows x64 桌面端，商店产品名为 DeepAgent-Studio。此工具只生成 MSIX，不会上传或发布，不修改原仓库的应用源码和现有发布工作流。

## 解决时间戳报错

Store 和 Trial 默认均无需 PFX。构建前脚本清除旧沙箱公钥及易冲突的环境变量，结束后恢复。若设置了 `WINDOWS_CERTIFICATE`，脚本会将证书、`WINDOWS_CERTIFICATE_PASSWORD` 和 `WINDOWS_TIMESTAMP_URL` 传给构建进程，为沙箱助手额外执行 Authenticode 签名。签名或时间戳失败会中止构建。

项目在 release 构建时生成 Ed25519 密钥对，签署包含助手文件 SHA-256 的消息，把公钥传给 CLI 和桌面端的编译进程。v4 编译前检查这套接口，在隔离副本中额外记录本次构建的公钥，打包时用它验证待封装的助手及其清单。原项目的签名生成、校验与运行时策略保持不变。若项目以后变更了接口，请复核后更新工具。

此流程限 Microsoft Store 的 MSIX 提交。项目内部签名只用于沙箱助手完整性检查。MSIX 外层交给商店签名。独立 EXE、网站分发和本机旁加载需要另行处理签名。

## 在 Windows 上运行

使用 PowerShell 7.2 以上版本，Git、Node.js 24、项目兼容的 pnpm、Rust stable x86_64-pc-windows-msvc、Visual Studio C++ 构建工具、含 MakeAppx 的 Windows SDK 和 WebView2。隔离副本放在仓库所在盘的短路径下（例如 `M:\d\da-…`），请确保有写权限和足够空间。只对你信任的源码运行此工具。

可解压到独立目录并用 `-Repo` 指向项目。也可把完整的 store-msix 目录放到项目根目录，先备份原来的同名目录。请勿混用不同版本的 build.ps1 和 layout.cjs。在解压目录运行以下命令。

```powershell
$repo = 'M:\Code-StoreHouse\DeepAgent-Studio'
.\store-msix\build.ps1 -Repo $repo -Mode Check
.\store-msix\build.ps1 -Repo $repo -Mode Store -Version 1.0.0.0
```

- Check 只检查当前工作区的源码结构和资源。实际构建会重新检查 Git HEAD 的隔离副本，未提交的源码修改不进入包。
- Store 和 Trial 在隔离检出时排除可选的 `resources/skills/reverse` 技能及其全部参考资料。Windows Defender 曾隔离含这些资料的包。若构建步骤重新引入该目录，封装会失败。原工作区和独立 NSIS 发布配置不变。
- Store 和 Trial 都执行相同的签名验证和打包流程。Store 直接生成提交候选文件，无需先运行 Trial。默认输出在仓库同级的 `DeepAgent-Studio-MSIX` 目录下，按模式分为 `Store` 和 `Trial`。Trial 文件名带 DO-NOT-SUBMIT，供流程测试。
- 请等到脚本打印 MSIX 路径和 SHA-256 再确认成功。若输出已存在，脚本会停止，避免覆盖。

上述示例生成 `M:\Code-StoreHouse\DeepAgent-Studio-MSIX\Store\DeepAgent-Studio_1.0.0.0_x64.msix`。重复构建同一版本时用 `-OutDir` 指定新的输出目录。GitHub Actions 显式指定工作区内的 `target/store-msix/<模式>` 供后续步骤收集。包版本第一段为 1–65535，中间两段为 0–65535，末段固定为 0。下一次更新可用 1.0.1.0。此参数只控制 MSIX 版本，原项目应用版本独立维护。核对桌面应用的预发布标记后再正式送审。

## 用 GitHub Actions 试跑

1. 将 store-msix 和 .github/workflows/store-msix.yml 提交到 GitHub 默认分支。无需修改现有工作流。
2. 打开 Actions → DeepAgent Store MSIX → Run workflow。选择可信分支，首次选 Check 或 Trial，填入四段版本号。
3. Trial 或 Store 成功后打开运行记录，下载 Artifacts 并解压。工作流没有 Release 写权限，也不会自动提交商店。该工作流不读取签名机密。
4. 在 Windows 运行器磁盘不足时改用空间足够的可信运行器。若旧版 Windows PowerShell 对路径或脚本报错，确认使用 pwsh 7.2 或更高版本。

## 送审前的检查

- 清单的三个身份字段已按截图填写。核对预留应用名称 DeepAgent-Studio（有连字符），不要改 Tauri 的 com.deepagent.studio。模板使用 x64、Windows.Desktop、简体中文、系统下限 19041 和兼容性声明 26100。版本范围为建议初值，正式提交前按实际测试系统调整 MinVersion、MaxVersionTested 和语言。
- 构建在临时 Git 副本中移除 Tauri updater 注册、聊天更新服务挂接、前端更新检查与更新权限。原版安装器仍走原通道。商店版建议进一步把“检查更新”按钮改成打开商店。临时 NSIS 只用于获得文件列表，最终包不执行 NSIS 的安装钩子。应用首启时检查路径、WebView2 依赖、CLI、沙箱、内置插件和资源是否完整。
- 通过 MakeAppx 的打包检查不代表微软审核通过。上传用的 MSIX 外层没有本地签名，不能直接双击当作正式安装包使用。如需本地测试，在隔离的 Windows 测试设备上为副本使用与清单 Publisher 匹配的受信任开发签名，或经商店测试分发。检查内置沙箱助手能通过项目的完整性校验，验证正常执行及拒绝行为、文件权限、命令行、卸载、升级和普通版共存。不要将本地测试证书或密码提交到仓库。
- Partner Center → 程序包 → browse your files，上传 Store 目录中的 .msix。选 Windows 10/11 Desktop，核对解析后的身份、架构和版本，处理校验消息，再点 Save。不要上传 ZIP、Trial 文件或 NSIS。
- 如果要求说明 runFullTrust，核实当前版本实际行为后可用以下文字。

> DeepAgent-Studio is a Windows desktop development tool built with Tauri and Rust. It requires full trust to open local projects, read and edit source files, run developer commands and Git, and launch its bundled CLI and sandbox helper. Reviewers can open a test project and inspect the terminal and file tools.

- 提交前核对隐私政策、生成式 AI 声明、反馈入口及第三方资源的分发授权。为审核员提供不含生产密钥的可复现测试步骤。

## 核对依据

- [微软商店提交检查表](https://learn.microsoft.com/windows/apps/publish/store-readiness-checklist)
- [MakeAppx 工具](https://learn.microsoft.com/windows/msix/package/create-app-package-with-makeappx-tool)
- [商店版本号要求](https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/app-package-requirements)
- [仓库沙箱助手构建](https://github.com/eighteendreamer/DeepAgent-Studio/blob/bd0048ea44d3d7241c5f138d3a0d64610390af2a/apps/desktop/scripts/prepare-sandbox-helper.cjs)
- [仓库运行时校验](https://github.com/eighteendreamer/DeepAgent-Studio/blob/bd0048ea44d3d7241c5f138d3a0d64610390af2a/crates/deepagent-app-core/src/platform/sandbox_backend/platform.rs)
- [Microsoft Store 关于 MSIX 签名的说明](https://learn.microsoft.com/windows/apps/publish/faq/get-started-with-the-microsoft-store)
