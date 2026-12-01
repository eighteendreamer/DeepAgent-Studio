# P2：Spectre 环境恢复与 WGC 修复候选

后续更正：用户确认该轮操作过鼠标；经用户暂停人工输入后的同一宿主验收已 15 项全通过。旧失败保留为受干扰记录，最新静置/并行兼容验收见 [P2 静置与并行输入](2026-12-01-cua-p2-idle-and-coexistence.md)。

## 当前结论

承接 [视觉资格记录](2026-12-01-cua-p2-visual-qualification.md)。用户补装 MSVC v143 x64/x86 Spectre 库后，固定 Cua 源码原版与 WGC 修改候选均已实际构建成功，原开发组件阻塞解除。

TDD 独立验收先复现原版截图失配，再验证修复候选：

- 原版 legacy 首屏：PNG 洋红标记为 (363.0, 252.5)，独立物理几何期望 (551.0, 379.5)，在点击前失败。
- WGC 候选：4 种窗口 DPI awareness × 本机 2 个显示器 × 未遮挡/遮挡，共 16 组截图与后台点击通过。每种模式再验证最小化时无图像、无 capture_id、有明确 screenshot_error。
- 图像标记与原生物理坐标误差小于 2 像素；多数完全一致，system-aware 次屏约 1.5 像素。前台 HWND、鼠标位置保持不变，邻窗点击计数为零。严格候选测试 1 通过，耗时 59.75 秒。

这证明开发修复方向可行，尚未将该候选接入生产受管资源。固定官方 0.69.0 的下载地址、hash 和宿主视觉限制均保留。完整 P2 未验收通过。

## 来源与修复范围

- 固定源提交：4faf963cb8744a104d920ad1a822a13d02a219d3；借鉴/cua 工作树保持未修改。
- Cargo.lock SHA-256：293b1d2223226ea015c11d0a05d72ce5ebc4412e57c0d7f1ec32df5abf127da4；构建使用 --locked，不升级依赖。
- 成功工具链为 rustc 1.100.0 (0ef1bc386 2026-11-09)。上游固定的是 1.97.1，本轮未验证该版本构建。
- 开发构建使用 profile.dev.debug=0、有限 jobs；该 exe 尚不是完成静态 CRT、签名及许可全量审查的正式发行包。

最初导出遗漏上游 build.rs 所需的 libs/images/sandbox-images.json 和 libs/cua/skills，已从相同固定提交补齐。没有修改 build script、禁用 Spectre 检查或伪造占位内容。

候选在原捕获入口读取 HWND 的 DPI awareness：非 Per-Monitor 窗口使用 Cua 现有 screenshot_window_via_wgc_checked，复用硬件/WARP 路径、frame 尺寸与 DWM crop 校验；失败直接报错，不回到 GDI/桌面区域捕获。Per-Monitor 原路径保留。没有在宿主复制第二套捕获或输入实现。

修复以 [独立补丁](../patches/cua-driver-0.69.0-legacy-dpi-wgc.patch) 保留，只包含修改行和必要上下文，不复制上游整个平台源码。上述候选路由与测试 oracle 为本地设计，依据是固定源码的捕获/输入契约及本地 Windows API 绑定；只承诺实际测过的配置。

## 更严格的测试判据

合成夹具支持 legacy、system-aware、Per-Monitor v1/v2。独立几何采样仅在夹具自己的同步函数内临时切换线程 DPI 上下文，读取自身 HWND/控件原生矩形与 DWM frame，最后恢复原线程上下文。不改系统显示设置或用户进程。

判据从 PNG 实际提取洋红标记，与物理几何比较，容差由逻辑边界的 12 像素收紧到 2 像素。覆盖窗标记为青色，避免错误识别覆盖内容。输入仍走生产 StdioTransport/McpClient，候选路径和 SHA-256 必须显式提供；bounded manifest 仅授权本次合成程序的观察和后台点击。

本次源码原版 exe SHA-256：6af56e5d52df69331bb85ff7c28c40e68380d9c4f263dac4c91d56c508cec048。严格测试通过的首个候选 exe SHA-256：7c9f2f3a78a40684a67db7da1c7b1f9a1e9b7240e9d1dbebbc4e39b32a7c5d9b。导出路径改变后开发构建 hash 可能不同，不能将该 hash 当作正式发布标识。

## 可复现的开发构建

[构建脚本](../../scripts/build-cua-p2-candidate.ps1) 从固定提交导出到新建的 target 子目录，核对 lockfile、检查/应用补丁并构建。支持 -Baseline 选择原版，输出 build.json，记录来源、工具链、补丁及二进制 hash。只读来源仓库，不安装候选或修改生产信任列表。

    pwsh -File scripts/build-cua-p2-candidate.ps1 -SourceRepository D:/sources/cua

取得成功输出的 build.json 后，将 binary 与 binarySHA256 分别设置为 DEEPAGENT_CUA_CANDIDATE_BINARY、DEEPAGENT_CUA_CANDIDATE_SHA256，再运行：

    cargo test -p deepagent-app-core --test computer_control --offline -j 1 candidate_capture -- --ignored --nocapture

脚本已从全新导出目录实际完成补丁应用、编译和元数据写入，且验证了 CARGO_TARGET_DIR 复用独立缓存时能定位真实产物。这是流程可重跑，不是 bit-for-bit 确定性构建；原版对照本轮通过直接 Cargo 命令构建。

## 实际验证与剩余工作

日志和合成图像均在忽略的 target 目录：

| 验证 | 结果/证据 |
| --- | --- |
| 固定源码原版构建 | 成功；cua-p2-baseline-after-spectre.log |
| 严格原版截图对照 | 失败且符合预期；cua-p2-source-baseline-strict-red.log |
| 严格 WGC 候选 | 1 通过；16 组图像/后台点击 + 4 组最小化；cua-p2-wgc-strict-acceptance.log |
| 新导出目录候选脚本构建 | 成功；cua-p2-reproducible-build.log |
| 默认集成测试 | 2 通过、14 显式忽略；cua-p2-default-final.log |
| cargo fmt --all -- --check | 通过 |

宿主全量原生回归首轮 14 通过、1 焦点断言失败（cua-p2-host-after-wgc.log）；同一焦点测试单独复测通过（cua-p2-host-focus-recheck.log）。再次全量回归为 10 通过、5 失败，失败均检测到鼠标/前台变化（cua-p2-host-final-regression.log，237.47 秒）。共享交互桌面无法仅凭断言确定变化来源，不能将这轮记为全绿，也未放宽断言或解除生产保护。收口检查合成窗口进程及 Driver/helper 均无残留。

后续需完成正式构建分发与受管资源验证、在不受其他桌面操作影响的环境完成宿主回归，以及系统记事本/计算器、管理员窗口、100%/150%/200% 显示矩阵和不支持后台操作的应用验收。未运行全 workspace 测试、全量 clippy 或前端构建；本轮无生产 Rust、Tauri/前端契约改动。
