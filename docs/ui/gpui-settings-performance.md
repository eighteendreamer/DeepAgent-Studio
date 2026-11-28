# GPUI 设置页性能调查与优化（R017）

日期：2026-11-28。范围：新版 GPUI 设置插件的公共内容插槽、使用统计展示投影及独立 workspace 的 UI 编译参数。旧 React/Tauri、后端业务/权限/持久化契约不在本轮修改范围。

## 复现方法

`host/performance_tests.rs::settings_cpu_profile` 使用内存库：365 天 × 12 个合成模型，共 4380 条成本记录；窗口 1060 × 1600，减少动效开启，预热后取样。没有使用真实用户账本、凭据、网络或资源安装器。

```powershell
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2 settings_cpu_profile -- --ignored --nocapture --test-threads=1
```

这些数字是 **CPU 端控件/布局/绘制与测试观察耗时**，不包含 GPU 提交、屏幕呈现或操作系统输入延迟，不能换算成真实 FPS。`frame` 强制刷新整窗；`idle` 直接调用 GPUI draw 检查未变化时的工作；`hover` / `click` 包括 Kit 测试事件助手产生的多帧，不是一帧。各轮保持相同脚本、数据与窗口；小样本 p95 为本轮最大值，机器负载仍会影响数字。

## 查证到的原因

1. **公共设置内容未建立缓存边界**。Host 已保留各页面 Entity，但 `SettingsFrame` 直接把 AnyView 放入插槽。锁定 `gpui-pre 0.3.14/src/view.rs` 表明普通 View 在 request_layout 中每次调用 render；只有显式 `.cached(StyleRefinement)` 才能复用未失效的子树。`gpui-component 0.11.0` 的 dock/tab_panel 和 table/state 已有同类缓存调用。修正后只有页面通知、子控件变动、尺寸/主题等实际失效条件才重建；重新激活的数据加载仍执行，并显式通知目标页面，保留加载反馈与更新能力。
2. **原生预览按未优化的 dev 代码运行 UI 热路径**。独立 Cargo 配置只设置 debug=0 / incremental=false，没有 opt-level；本机 Rust 随附 Cargo 官方 profiles 文档确认 dev 默认 opt-level=0，debug=0 仅移除调试信息。缓存修复后未变化的统计帧从约 107ms 降至约 27ms，但交互强制重绘仍很慢，说明单独缓存不能解决绘制热路径。使用 package profile 仅优化当前 UI 包和 GPUI/Arc 包，保留后端 dev 配置与 debug assertions；没有关闭动效、控件或无障碍能力。代价是 UI 依赖第一次优化构建更慢，应用代码后续编译也有额外的优化成本。
3. **统计投影在 render 中重复计算**。每帧重建范围/年度 points、累计数和模型目录；每个模型又调用 points 扫描同一范围中的所有模型。现在保存不可变显示快照，以账本 revision、范围、年份、模型为失效键；所有模型累计改为同一遍聚合。悬停、日期选择、滚动和侧栏尺寸变化复用投影，加载新账本/切换筛选仍重建。

4. **年度热力图的空格子承担完整按钮开销**。365 个无图标、无文字的格子使用 component Button，锁定源码显示它仍生成空内容层，并计算完整按钮变体、禁用/选中配色及内容排版。改为 GPUI Kit 自带 `base::Button`，继续使用原生焦点、键盘、点击、disabled 和无障碍实现，Tooltip 仍使用 Kit Tooltip，视觉显式沿用原绿色/边框。不是手写按钮事件或替换组件库。此前只做 UI 编译优化时，统计强制帧仍为 **69.52 / 103.10ms**；本项进入当轮轻量按钮构建后降至 **15.36 / 17.60ms**（最后一轮波动见下文）。这项收益同时包含省去内容层、通用样式处理及其测试观察开销，不能将全部差值当作单个生产方法的耗时。

目前后端 run/stream 已使用 background_executor，没有证据证明所有设置变慢来自 UI 线程同步读盘，因此没有另建后端运行链、跳过刷新或给数据加可能过期的 TTL。

## 同机测量（毫秒，p50 / p95）

| 场景 | 修改前 | 仅公共缓存和统计投影 | 最终 UI 优化构建 |
| --- | --- | --- | --- |
| 统计强制帧 | 107.54 / 113.52 | 110.23 / 130.92 | 37.30 / 43.46 |
| 统计未变化帧 | 106.58 / 113.11 | 26.61 / 30.18 | 8.28 / 12.10 |
| 统计图例悬停（测试事件多帧） | 220.00 / 267.69 | 214.20 / 266.92 | 76.13 / 83.35 |
| 统计时间段点击（测试事件多帧） | 435.88 / 490.71 | 445.32 / 481.24 | 154.67 / 180.52 |
| 常规强制帧 | 11.79 / 12.42 | 9.77 / 14.45 | 5.28 / 8.85 |
| 关于强制帧 | 15.64 / 17.85 | 18.11 / 21.51 | 11.06 / 13.40 |
| 外观强制帧 | 22.54 / 25.89 | 20.59 / 26.04 | 14.05 / 16.37 |
| 配置强制帧 | 8.95 / 9.89 | 11.41 / 14.11 | 7.06 / 8.85 |

来源：忽略目录 `.tmp/gpui-r017-baseline.log`、`gpui-r017-cache.log`、`gpui-r017-final-benchmark.log`。首次失败的测量脚本输出不作为本表基线。未证明微小差异有统计显著性，保留中间结果，避免将数据缓存写成全部改善的来源。

## 动态布局的额外发现

第一次原生验收（轻量按钮已接入、布局引擎和 Windows 平台包仍为默认开发优化级别）显示：固定宽度交互有连续约 5–8ms 的内容 CPU 帧，但侧栏收纳期间仍有连续约 30–54ms 的慢帧。记录在 `.tmp/gpui-r017-native-profile.log`。因此没有将固定宽度基准当作全部设置性能的结论。

后续将锁定依赖 `taffy 0.15.0` 与 `gpui-pre-windows 0.3.14` 也纳入 UI package 优化，保持实际宽度变化与 Arc 动效；诊断增加组件生成、布局间隔、预绘制和绘制四段耗时。缓存视图在 prepaint 中也可能发生渲染/重新布局，分段值是框架阶段耗时，不能直接当作某个业务方法的独占时间。额外尝试把已知年历几何改为平面绝对定位，去掉 53 列嵌套 Flex。相同按钮/焦点/事件仍保留，原功能回归通过。该场景原生 p95 **44.521 → 37.828ms**，仍高于 16.7ms，未记作达到 60fps 目标。用户表示本轮已差不多，停止继续优化。最后启动的应用 opt-level=3 实验已终止并撤回，交付保留已验证的应用 opt-level=1、GPUI/Arc/布局与 Windows 包 opt-level=2。

## 原生帧诊断

`DEEPAGENT_GPUI_PROFILE=1` 可选择开启应用内容子树 CPU layout/prepaint/paint 计时，stderr 每帧输出固定 route ID 与毫秒数；默认关闭，无持久化遥测。它不记录用户内容、输入或账本；不包含 GPUI 外层浮层、完整输入延迟或 GPU 提交/呈现。测量包在 GPUI Element 层包裹现有视图，不更换绘制内核，也不代表 GPU 时间。

```powershell
$env:DEEPAGENT_DATA_ROOT='D:/code/DeepAgent-Studio/.tmp/gpui-migration-r017/user-data'
$env:DEEPAGENT_DB_PATH='D:/code/DeepAgent-Studio/.tmp/gpui-migration-r017/user-data/deepagent.db'
$env:DEEPAGENT_GPUI_PROFILE='1'
cargo run --manifest-path apps/desktop-gpui/Cargo.toml --locked --offline -j 2
```

原生平面布局收纳场景共 27 个内容 CPU 帧：p50 **6.822ms**，p95 **37.828ms**，max **40.602ms**；仍有动画慢帧，未达到持续 16.7ms 的目标，后续应在独立任务继续分析预绘制期间的子树失效与动态布局开销，不能承诺整个设置始终满帧。证据在 `.tmp/gpui-r017-native-flat-grid.log`，场景起点在 `gpui-r017-native-flat-scenes.json`。原生确认时间段切换、日期点击/Tooltip、方向键加 Enter 与详情更新、侧栏收纳及内容扩展。没有继续做生产数据或每一页的长时间压力测试。

最终表保留**最后一轮实际样本**。前一轮轻量按钮结果为统计强制帧 15.36ms、常规/关于/外观/配置 1.93–4.88ms；最后一轮同脚本分别为 37.30ms 和 5.28–14.05ms，其他页面也同步变慢，说明存在明显机器负载/运行间波动，不能只挑较快的一轮作为交付承诺。相比初始基线仍有改善，具体数值应以当前机器实际交互和复测为准。跨机器、高 DPI、GPU 峰值、超大生产账本和所有设置长时间负载尚不能据本组 CPU 结果作保证；不得以截图耗时或测试事件多帧时间充当真实帧时间。

交付验证：应用 65/65、Arc 2/2 回归、手动性能基准、Clippy -D warnings、scoped fmt 与原生构建通过。最后 opt-level=3 实验主动终止并撤回；恢复到此前已验证配置后的重复测试因另一 cargo run 持有构建锁而停止等待，不计为新的通过记录。生产账本、根 workspace、旧前端和真实服务压力测试未运行。
