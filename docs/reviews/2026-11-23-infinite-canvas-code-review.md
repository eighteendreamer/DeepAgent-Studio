# 无限画布代码审查记录

- 审查日期：2026-11-23
- 范围：`apps/desktop/src/canvas` 的画布交互、节点/边状态、工作流执行与持久化；检查相关 Tauri/内核媒体导入边界和现有画布脚本测试。
- 方法：静态源码与依赖实现审查；未修改业务代码，未运行构建、测试或桌面手动验收。
- 状态说明：下列问题均为待产品/开发确认的审查记录；代码路径证据已核对。性能项需要在真实图规模下压测，交互项需要桌面复现。

## 发现

### C-01：从剪贴板粘贴图片时，节点坐标没有按当前视口换算

- 优先级：P2
- 判断：代码路径明确；运行表现待复现。
- 证据：`CanvasApp.tsx:179-184` 在未提供 `dropPoint` 时将容器像素宽高的一半直接作为 flow/world 坐标；剪贴板粘贴在 `CanvasApp.tsx:710-732` 调用 `handleMediaFiles(entries)`，不提供坐标。拖放分支则通过 `screenToFlowPosition` 换算。
- 影响：画布平移或缩放后，粘贴图片仍放在固定 world 坐标附近，而不是当前视口中心；节点可能出现在屏幕外或与用户预期位置不符。
- 待确认：将画布平移、缩放后粘贴图片，核对新节点是否落在当前视口中心。

### C-02：全局快捷键在设置对话框和非编辑控件聚焦时仍会操作画布

- 优先级：P2
- 判断：代码路径明确；误操作表现待复现。
- 证据：`CanvasApp.tsx:60-62` 只把 input、textarea、contenteditable 视为可编辑目标；`CanvasApp.tsx:630-654` 对 Delete/Backspace、撤销和重做注册处理，其中 Ctrl/Cmd+Z 与重做分支没有焦点过滤；监听器挂在 `window`（`CanvasApp.tsx:701-707`）。设置对话框含有普通按钮（`CanvasSettingsDialog.tsx:91-111`）。
- 影响：焦点位于设置导航按钮等非输入控件时，Delete/Backspace 仍可能删除当前选中节点；在可编辑目标里按 Ctrl/Cmd+Z 也会被画布处理器 `preventDefault`，抢走文本编辑器的撤销操作。
- 待确认：选中节点后打开设置，在按钮获得焦点时按 Delete；再在提示词输入框编辑文本后按 Ctrl/Cmd+Z。

### C-03：通过边上的“断开连线”操作删除的边没有进入撤销历史

- 优先级：P2
- 判断：静态代码路径已确认；桌面交互待复现。
- 证据：`WorkflowEdge.tsx:46-47` 通过 React Flow `deleteElements` 删除边；两种 store 的 `onEdgesChange`（creative：`creativeStore.ts:170-172`，professional：`professionalStore.ts:93-95`）只应用边变更，没有保存历史；新建边的 `onConnect` 则会调用 `pushHistory`（creative：`creativeStore.ts:174-176`，professional：`professionalStore.ts:97-100`）。
- 影响：剪断边后按撤销不能恢复这条边；若存在更早的历史项，撤销会回退到更早操作，用户容易误以为断边本身可撤销。
- 待确认：分别在创意和专业画布剪断边后立即撤销，并观察是否恢复该边。

### C-04：React Flow 未启用视口外节点/边裁剪，大图渲染成本随整张图增长

- 优先级：P2（规模风险）
- 判断：默认行为与当前 props 已核对；卡顿阈值未测量。
- 证据：`CanvasApp.tsx:834-869` 向 `<ReactFlow>` 传入完整 `flowNodes` 和 `edges`，没有设置 `onlyRenderVisibleElements`。本地安装的 `@xyflow/react` 版本为 12.11.2，其实现默认 `onlyRenderVisibleElements = false`（`apps/desktop/node_modules/@xyflow/react/dist/esm/index.js:3728`）。
- 影响：视口之外的节点和边也会参与渲染；节点数、边数及节点内部内容增加时，DOM、布局和更新负担可能持续上升。代码未设置图规模上限。
- 待确认：用逐步增加节点/边的代表性图检查初次加载、平移、缩放和拖动帧耗时，再决定是否需要可视化裁剪或其他分层策略。

### C-05：每次节点更新都可能触发所有边重渲染，并产生 O(E×N) 的源节点查找

- 优先级：P2（大图风险）
- 判断：由订阅和查找结构推断；尚未做 profiler 测量。
- 证据：每个 `WorkflowEdge` 都订阅 creative 与 professional 两个完整 `nodes` 数组，并按边的 source ID 线性查找节点（`WorkflowEdge.tsx:28-35`）。节点数据更新会遍历节点并生成新数组（`creativeStore.ts:296-301`；professional store 的对应实现在 `professionalStore.ts:181-186`）。
- 影响：一次节点数据或状态更新会使所有边组件收到数组引用变化；每条边再扫描节点数组，单次更新最坏约为 O(E×N)。拖动、运行状态事件或输出更新时，这部分工作会重复发生；两个模式的 store 都被订阅，也会让非当前模式的节点更新触发边组件检查。
- 待确认：使用含大量节点和边的图录制拖动及运行状态更新的 React Profiler/CPU profile。

### C-06：启动工作流时逐节点清状态，造成 O(N²) 扫描和多次 store 发布

- 优先级：P2（大图风险）
- 判断：复杂度由源码明确；耗时阈值未测量。
- 证据：`workflowExecutor.ts:660-665` 遍历全部节点并逐个调用 `setNodeStatus`；该函数调用 store 的 `updateNodeData`（`workflowExecutor.ts:269-280`），而 `updateNodeData` 每次都对整个 nodes 数组执行 `map`（creative：`creativeStore.ts:296-301`；professional：`professionalStore.ts:181-186`）。
- 影响：N 个节点会执行 N 次长度为 N 的数组遍历并发布 N 次状态更新，启动前清理状态的工作量按 O(N²) 增长。大图可能在工作流真正开始前出现可见停顿，并放大 React/React Flow 更新负担。
- 待确认：以不同节点规模运行工作流，记录启动调用前的主线程耗时和状态提交次数。

### C-07：运行启动等待期间切换模式，可能清错画布的节点状态

- 优先级：P2
- 判断：跨 await 的状态读取差异已由源码确认；竞态时序待桌面复现。
- 证据：`workflowExecutor.ts:557-564` 在等待 `owner.startBarrier` 前捕获 `mode` 和该模式的图，等待后调用无参数的 `resetAllStatus()`；后者在 `workflowExecutor.ts:660-665` 重新读取 `useCanvasStore.getState().mode`。`startBarrier` 会等待前一运行的退休/取消流程。
- 影响：若等待期间切换创意/专业模式，清状态可能作用于新选中的图，而新运行实际使用的是启动时捕获的图；可能清掉另一模式保留的完成/失败状态，并让本次运行目标图的旧状态未被清理。
- 待确认：已有运行期间再次启动工作流，在前一运行取消回执未返回时切换模式，观察两张画布的状态标记。

## 已检查但本轮未执行

- 现有相关验证入口定义于 `apps/desktop/package.json` 的 `test:workflow`、`test:canvas-ipc`，并有 `check-canvas-persistence.test.cjs`、`check-canvas-overlay-events.test.cjs` 等脚本。本轮只查阅了相关测试名和实现，没有执行测试。
- 本轮没有验证模型供应商调用、媒体导入的大文件资源上限或真实桌面 WebView 的指针/快捷键行为；这些不构成本记录中已确认的问题。
- 开始审查时，工作区仅显示未跟踪项 `.workbuddy/` 与 `公告.txt`；审查结束前另观察到 `apps/desktop/src/components/chat-timeline/ChatTimeline.tsx` 和 `useTimelineScroll.ts` 已修改、`timelineLayout.ts` 未跟踪。上述内容均未查看或修改。审查记录是本轮唯一新增的审查产物；未修改业务代码。
