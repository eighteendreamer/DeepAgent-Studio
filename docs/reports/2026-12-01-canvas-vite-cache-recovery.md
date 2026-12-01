# 无限画布开发依赖缓存与白屏修复

日期：2026-12-01。

## 复现与根因

从正在运行的 localhost:1420 请求真实 `CanvasApp.tsx`，其中引用 `/node_modules/.vite/deps/@xyflow_react.js?v=8364d555`；请求该依赖实际得到 `504 Outdated Optimize Dep`。磁盘同目录 metadata 的 browserHash 已变成 `7a4e4847`，只剩 14 个优化依赖，缺少 @xyflow/react。

此前电脑控制页面的临时预览采用 configFile:false、同一个项目 root，却没有独立 cacheDir，覆盖了主开发服务正在使用的默认 node_modules/.vite。Vite 5.4.21 的本地源码在优化依赖版本不匹配、或其在内存登记的优化文件已不存在时返回上述 504。React.lazy 的导入 Promise 随后拒绝；根入口仅有 Suspense，没有 error boundary，因此整个画布窗口白屏。

本轮测试在独立临时目录运行两份真实 Vite 优化器，先重现第二份预览覆盖第一份 metadata，再验证隔离后 metadata 保持不变；没有对用户缓存做删除操作。

## 修改

- 主开发配置固定使用 node_modules/.vite-desktop；已提交的 conversation-rail 浏览器验证脚本改用自身 output 下的独立缓存和入口。此前临时预览也改用自己的缓存目录。
- 两个 lazy 根视图共用 ViewLoadBoundary。加载失败时显示本地化错误标题和 shadcn“重新加载”按钮，仅在用户点击时重载当前窗口，不自动重载或循环重试。
- 在既有 test:dev-watch 下登记缓存隔离和根视图恢复测试。串行执行配置加载测试，避免多个 file-viewer 配置扫描器同时遇到 Vite 临时配置文件的删除竞争。
- 现有 TypeScript 测试加载器增加 JSX emit 支持，复用它验证真实 TSX 边界；没有另建业务运行链。

电脑控制的授权规则不在本轮修改范围。它是可执行文件的允许列表；桌面部分持有一份授权，观察和后台输入分别受控，浏览器按独立 origin 授权。

## 验证

| 验证 | 结果 |
| --- | --- |
| 缓存隔离、手动恢复、根入口契约、原 watcher 检查 | 4 通过；实现前新增 3 项失败，修复后通过，`target/canvas-module-cache-green.log` |
| 工作流、画布 IPC、持久化与 preference 回归 | 127 通过，`target/canvas-module-regression.log` |
| TypeScript | tsc --noEmit 通过 |
| 独立生产打包 | Vite build 通过，1 分 15 秒；`target/canvas-module-vite-build.log` |
| 原开发服务实际依赖 | 已改为 .vite-desktop 路径，@xyflow/react 返回 HTTP 200；专用 metadata 包含该依赖 |
| 浏览器实际界面 | 从原 localhost:1420/#window=canvas 打开真实入口，画布和小地图可见，创作/专业切换成功 |
| 错误恢复界面 | 独立缓存的合成模块失败页面显示错误和重新加载入口，重载后显示恢复成功；不连接用户数据库 |

完整 pnpm build 已尝试，但启动器报 Node.js v24.18.1 未安装，即使为该子进程优先配置可用 Node PATH 也无法进入脚本。本轮没有修改全局 Node/NVM 配置；上述测试、类型检查和独立 Vite 打包使用已安装的 Node v24.22.3 执行，不能称完整 pnpm build 已通过。

未重新启动 Tauri 进程或操作用户已有原生窗口；浏览器验证不等于原生 WebView 的完整验收。若原白屏文档仍保留失败的模块 Promise，需要重新加载该窗口或重新打开画布。
