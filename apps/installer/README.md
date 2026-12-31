# DeepAgent Studio 桌面安装引导程序

按已确认的 [交互稿](demos/scope-minimal.html) 实现，窗口为 760×480，跟随系统明暗主题。自定义安装页提供安装范围、只读路径和“浏览…”按钮。系统文件夹选择器返回父目录时自动追加一次产品名，取消时保留原路径。两种范围分别记住本次选择。“更多选项”里的更改在点击“完成”后生效。

## macOS 和 Linux

三端共用界面、原生文件夹选择、安装状态和失败重试。以下为本地设计，兼顾原有发行格式和各系统的权限边界。

| 系统 | 仅当前用户 | 所有用户 | 更多选项 |
| --- | --- | --- | --- |
| macOS ARM64 / x86_64 | `~/Applications/DeepAgent Studio.app` | `/Applications/DeepAgent Studio.app` | 当前账户桌面链接 |
| Linux x64 | `~/Applications/DeepAgent Studio` | `/opt/DeepAgent Studio` | 应用菜单、当前账户桌面快捷方式和登录启动 |

- macOS 解压 ZIP，打开 `DeepAgent Studio Setup.app`。Linux 解压 `.tar.gz`，保留 `desktop.payload` 与 `deepagent-installer` 在同一目录，运行后者。Linux 引导程序依赖 GTK 3 和 WebKitGTK 4.1，运行桌面 AppImage 还需兼容的 FUSE 环境。
- 用普通账户打开界面。个人安装可选择有写权限的文件夹。全用户安装仅允许在上表系统目录或其受保护的子目录下安装。点击安装后，macOS 通过系统管理员对话框、Linux 通过 `/usr/bin/pkexec` 请求授权。Linux 需要 PolicyKit 与桌面认证代理。取消或授权失败不会转为个人安装。
- 引导程序在构建时记录载荷摘要。安装进程在目标磁盘私有暂存目录复核 SHA-256，再展开 `.app` 或设置 AppImage 执行权限。升级时选择原位置，识别既有应用后原子交换，磁盘须支持对应的重命名操作。Linux 会保留含有额外文件的目录并拒绝覆盖。两种范围均按选定位置检测，不扫描其他磁盘上的安装。
- 更新元数据仍由原桌面端生成。全用户版本建议用新版引导程序在原位置升级。卸载时移除已安装的 `.app` 或专用 AppImage 目录，按需移除本次创建的桌面链接、应用菜单和登录启动项。Linux 启动项名为 `com.deepagent.studio.setup.desktop`，分别位于桌面、XDG 数据目录的 `applications`、XDG 配置目录的 `autostart` 或系统 `/usr/share/applications`。保留用户数据。

先在对应系统按发布工作流构建原版桌面端。macOS 须显式指定匹配的 Rust target，Linux 使用默认 x64 target。然后在仓库根目录执行前两行和其中一条打包命令。

```sh
pnpm -C apps/installer install --frozen-lockfile
pnpm -C apps/installer build
python3 apps/installer/scripts/package-unix.py aarch64-apple-darwin
python3 apps/installer/scripts/package-unix.py x86_64-apple-darwin
python3 apps/installer/scripts/package-unix.py x86_64-unknown-linux-gnu
```

脚本从桌面端的 `bundle/macos` 或 `bundle/appimage` 读取原产物，输出到 `target/installer-package/output/`。发布工作流将这些安装器作为独立附件。macOS 外层应用仅做 ad-hoc 签名，未完成 Developer ID 签名和公证，Gatekeeper 可能阻止运行。

## Windows 安装范围与权限

- 面向 Windows x64。一个品牌安装器封装两份 NSIS 包，由 NSIS 负责安装、注册和卸载。
- 新安装默认仅当前用户，目录为 `%LOCALAPPDATA%\DeepAgent Studio`，可通过“浏览…”更换。所有用户模式默认使用系统的 64 位 Program Files 目录，允许在其下选择父目录。全用户安装不允许把提权后的程序写入任意用户目录。
- 正常启动的界面、个人选项和完成页打开的应用都使用桌面用户身份。右键以管理员身份启动时，先使用未提权的桌面令牌重新打开界面。无法取得普通桌面令牌时停止，避免应用继承管理员权限。
- 选择所有用户后，点击“开始安装”才通过 Windows UAC 启动安装进程。取消授权保留当前设置。管理员进程只执行内嵌的全用户 NSIS 和公共快捷方式操作，独立检查参数、目录和 HKLM 安装记录。全用户卸载不执行个人资源清理脚本。PATH 和登录启动只作用于发起安装的当前账户，其他账户执行卸载时不能清理原账户的个人设置。
- 已有安装锁定原范围和位置。切换范围或迁移目录需先卸载。全用户版使用新版品牌安装器手动升级，原 Tauri 更新通道仍只分发当前用户包，检测到机器安装记录时该包拒绝覆盖。
- 创建任何 WebView 之前检查 Microsoft 公布的 HKCU/HKLM WebView2 `pv` 注册表值。
  缺失时新装和个人版升级回退到当前用户 NSIS 向导。已有全用户版本时提示先安装 WebView2。此路径不依赖 HTML。
  原 NSIS 默认会联网下载缺少的运行时，不承诺离线或策略阻断时也能成功安装。
- 静默参数为 `/S /NS /D=绝对路径`；`/D` 不带引号且位于最后。不传 `/R`，
  避免 NSIS 与完成页重复启动。拒绝网络、盘符根目录、越界路径与重解析点。
- 准备和安装文件阶段使用不定进度条，避免将旧文件大小误报为安装进度。
  释放时校验内嵌 NSIS 的 SHA-256。NSIS 退出成功、清单文件存在且选项应用成功后才显示完成。
  无伪造文件名、运行时间进度或固定“420 MB”。
- `check_env`、`install(options)`、`apply_options`、`launch_app` 使用同一 Rust 状态；
  选项应用与启动不能绕过安装，安装/启动期间拒绝关闭和重复安装。
  个人选项失败可单独重试，不重跑 NSIS。启动失败保留安装器显示错误；进程成功创建且
  没有立即退出后，安装器退出，主程序现有 splash 负责完整启动动画。
- PATH 仅修改 HKCU，保留 REG_SZ/REG_EXPAND_SZ 类型；登录启动默认关闭，打开的是正常窗口，
  不声称有尚不存在的“托盘常驻”。自动更新沿用主程序，不新增无效开关。
- 当前用户版通过 `bootstrapper-hooks.nsh` 引用原 `installer/hooks.nsh`，
  打包小型 `deepagent-install-options.exe`，显式卸载后只撤销本安装器记录为自己新增的
  PATH/Run 值，不覆盖其他程序/用户后续变更；`/UPDATE` 升级保留选项。
  失败保留归属记录和 helper 以便修复；不删除用户数据。
- 不读取模型密钥，不调用模型，不包含远程网页、外部字体或任意命令执行 IPC。

## 开发与验证

```powershell
cd apps/installer
pnpm install --frozen-lockfile
pnpm build
pnpm test
# 需要 apps/desktop 的 Playwright 和 Chrome，使用模拟 IPC
node scripts/installer.browser.cjs
pnpm tauri dev
```

从仓库根运行原生测试。第一条命令适用于三端，第二条只在 Windows 使用独立临时目录。

```powershell
cargo test --locked -p deepagent-installer --features gui --lib
# 先安装 NSIS，或将 DEEPAGENT_NSIS 指向已有 makensis.exe
cargo test --locked -p deepagent-installer --features gui --test nsis -- --ignored --nocapture
```

NSIS 夹具验证中文/空格路径、非零退出、缺文件，以及扩展卸载 callback 的
显式卸载清理与 `/UPDATE` 保留分支；它使用不访问注册表的测试 helper，
不会执行原有用户数据清理 hook。注册表归属算法另用内存后端测试。

未提供 payload 的 debug 构建可预览界面，安装按钮禁用。release 引导程序构建缺包直接失败。
内核 workspace 默认只编译轻量编排与 helper。Linux 的 `gui` 测试与全特性检查需要 WebKitGTK 4.1 和 GTK 开发库。

## Windows 本地打包

在仓库根目录使用 PowerShell 7。同步桌面端的 `package.json`、`src-tauri/Cargo.toml`、
`src-tauri/tauri.conf.json` 和引导程序的 `src-tauri/tauri.conf.json`，包括开发版后缀。

```powershell
pnpm -C apps/desktop install --frozen-lockfile
pnpm -C apps/installer install --frozen-lockfile
./apps/installer/scripts/package-windows.ps1 -Development
```

`-Development` 仅支持 `x.y.z-dev.N` 本地测试。正式包使用稳定版本 `x.y.z`，去掉该开关。
两种安装包均通过 `pnpm tauri build` 构建。每次封装生成独立的临时 Ed25519 密钥对，给沙箱助手的协议、标识和 SHA-256 签名。私钥仅用于本次构建，桌面端和 CLI 编译时固定同一公钥。不要混用不同构建的二进制与资源。验证失败时 MXC 不可用，不能降级为直接执行。
可选的 `WINDOWS_CERTIFICATE` 和密码用于额外的 Authenticode 签名。应用内验签不改变 Windows 对发布者的信任。
updater 签名密钥从 `TAURI_SIGNING_PRIVATE_KEY` 或桌面端 `.tmp/deepagent-studio-updater.key` 读取。
手动安装请交付 `target/installer-package/output/<版本>/DeepAgent-Studio-Setup-x64.exe`。
本地脚本不发布，也不为外层 Setup 签署 Authenticode。

## Windows CI 分步封装

1. 在 `apps/desktop` 执行 `pnpm tauri build --bundles nsis --ci`。前置步骤同时构建 CLI、选项卸载助手和沙箱助手。
2. 安装本目录前端依赖，执行（路径以实际产物为准）：

```powershell
./apps/installer/scripts/build-bootstrapper.ps1 `
  -Nsis './apps/desktop/src-tauri/target/release/bundle/nsis/DeepAgent Studio_1.0.0_x64-setup.exe' `
  -NsisScript './apps/desktop/src-tauri/target/release/nsis/x64/installer.nsi'
```

脚本从 Tauri 生成的 NSIS 文件清单生成大小和摘要，并在独立暂存目录编译 perMachine 变体。默认使用 `%LOCALAPPDATA%\tauri\NSIS\makensis.exe`，可通过 `DEEPAGENT_NSIS` 指定编译器。构建时校验两份包的 SHA-256，通过 Windows RCDATA 资源嵌入同一个 EXE，释放时再次校验。
无法识别指令、版本/安装范围不一致、缺文件时停止，不静默打空包。
输出 `target/installer-package/output/DeepAgent-Studio-Setup-x64.exe`。
二进制、payload、缓存、日志不提交。

Release workflow 将它作为附加资产上传到原 Release，不覆盖原 NSIS 或 updater JSON。
可选 Secrets `WINDOWS_CERTIFICATE`（base64 PFX）、`WINDOWS_CERTIFICATE_PASSWORD`
用于对外层 Setup 做 Authenticode 签名；未配置则明确输出 unsigned。Tauri updater 签名仍独立保留。
单独运行 `build-bootstrapper.ps1` 不读取签名私钥。请在隔离环境验证安装和卸载。

依据：[Tauri Windows 安装配置](https://v2.tauri.app/distribute/windows-installer/)、
[NSIS 命令行](https://nsis.sourceforge.io/Docs/Chapter3.html)、
[Microsoft WebView2 部署检测](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)。
品牌引导状态机、文件观察估值、选项归属记录是本项目本地设计；通过 Rust、NSIS 夹具及浏览器测试验证。
