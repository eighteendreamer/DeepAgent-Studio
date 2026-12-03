# 最小化恢复侧边栏与胶囊开关修复

范围：Tauri 前端的 DirectoryFrame 断点监听和既有全局圆角编译规则，不修改后端、用户数据库、权限或面板拖拽状态机。

## 实机复现

使用现有用户数据和主窗口，未创建隔离会话或发送模型请求。通过现有 Tauri Window API 执行 minimize/unminimize，并记录 DOM 尺寸与侧边栏状态。

Windows 最小化时，WebView 从 1280×800 变为 144×18，document.hidden 仍为 false。原断点监听将此解释为进入窄屏，改变 collapsed 状态并开启覆盖侧栏；恢复时又重新展开。原宽度 269px 一度变成约 96px，弹簧动画完成后再被 CSS 最小宽度推至 200px，符合截图中的中途卡顿与文字挤压。

开关使用的 `border-radius: var(--radius-pill)` 被 continuous-corners PostCSS 规则转换为半径乘 1.6，并继承 `superellipse(1.77747)`。转换器只识别字面量胶囊半径，漏掉了项目已有的语义变量。因此上一轮虽验证滑块没有越界，仍漏验了轮廓。

## 修复

- DirectoryFrame 仅在断点确实变化时查询已有 `Window.isMinimized()`；最小化期间不改变响应式侧栏状态，不触发展开/收起，也不改写用户意图。
- 查询采用代次检查，忽略恢复或组件卸载之后才返回的旧结果。浏览器以及未最小化的真实窄屏切换保留原行为，无定时轮询。
- 全局圆角转换识别 `--radius-pill`，与已有字面量胶囊规则相同：不缩放半径，设置 `corner-shape: round`。开关轨道、滑块及同类胶囊控件共用同一规则，无局部强制覆盖。

## 验证

- 修改前，两项针对根因的测试真实失败：最小化错误收起，以及变量胶囊被转换为超椭圆；修复后通过。
- 相关 23 项测试通过，覆盖异步旧结果、卸载、真实窄屏、拖拽和胶囊 CSS。
- `scripts/check-window-restore.browser.cjs` 在当前主窗口运行：展开与收起各三轮，包括 50ms 快速恢复。展开宽度始终恢复为 269.0625px，flex-grow 保持 22；收起宽度始终为 0，flex-grow 保持 0。没有 collapsed/free 状态切换或重新展开弹簧。
- 实机开关开、关两态截图检查通过。轨道为 999px 胶囊半径，轨道与滑块均为圆形轮廓（该 Chromium 将 round 序列化为等价的 superellipse(1)）。
- 完整前端构建日志：apps/desktop/target/window-restore-build.log；实机指标和截图：apps/desktop/target/window-restore/。均为忽略的本地产物。
- 实机脚本结束恢复原侧栏与调试开关偏好，测试用本机调试端口在验收后关闭。
