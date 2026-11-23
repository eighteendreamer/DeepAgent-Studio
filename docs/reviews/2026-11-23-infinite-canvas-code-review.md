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
- 影响：N 个节点会执行 N 次长度为 N 的数组遍历并发布 N 次状态更新，启动前清理状态的工作量按 O(N²) 增长。大图可能在工作流真正开始前出现可见停顿，并放大 React/React Flow 更新负担。从底栏启动时还会先在 `BottomBar.tsx:106-112` 清一次，再由 `runWorkflow()` 在启动屏障后清一次（`workflowExecutor.ts:560-564`），因此同一次启动会重复执行这段 O(N²) 清理。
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

## 续审补充（2026-11-23）

本节是对 C-01 至 C-07 的只读续审。以下条目仍是源码审查发现；没有运行测试、构建或桌面复现，性能影响需用真实图规模和 profiler 验证。续审期间未改业务代码。

### C-08：取消工作流后，未单独取消的运行节点可能继续显示“运行中”

- 优先级：P2
- 判断：状态清理路径由源码确认；并行节点场景待桌面复现。
- 证据：`retireRunOwner()` 先关闭 owner 并解除工作流事件监听，再调用内核取消（`workflowExecutor.ts:35-71`）。全局取消入口来自底栏和审批对话框（`BottomBar.tsx:106-112`、`WorkflowApprovalDialog.tsx:34`），调用 `cancelWorkflow()` 时不传节点 ID；该函数仅在传入 `nodeId` 时把该节点设为 `idle`（`workflowExecutor.ts:645-658`）。生成节点覆盖层虽然传入当前节点 ID（`GeneratingOverlay.tsx:29-32`），但注释说明这会取消整次画布运行（`workflowExecutor.ts:639-643`）。
- 影响：其他并行分支已经标为 `running` 的节点不会再收到被解除监听的终态事件，也没有统一清理；全局取消时所有运行标记都可能残留，单节点覆盖层取消时其他运行节点也可能残留。
- 待确认：构造至少两条可并行分支，在分支运行中分别从底栏、审批框和节点覆盖层取消，检查所有节点的状态标记。

### C-09：复制多选节点时不复制节点之间的连线

- 优先级：P2
- 判断：复制数据范围由源码确认；预期交互待产品确认。
- 证据：复制时仅把选中节点存进 `clipboardRef`（`CanvasApp.tsx:671-677`）；粘贴循环只调用 `addNodeAt()` 创建节点，没有收集或创建 `edges`（`CanvasApp.tsx:680-689`）。
- 影响：复制一组相互连通的工作流节点后，副本成为彼此断开的节点，原子子图结构无法通过该快捷键复制。
- 待确认：框选一组有内部连线的节点，复制粘贴后检查副本是否应保留内部连线。

### C-10：一次多节点粘贴被拆成多条撤销记录

- 优先级：P2
- 判断：历史记录次数由源码确认；用户预期待桌面复现/确认。
- 证据：粘贴循环对每个选中节点分别调用 `addNodeAt()`（`CanvasApp.tsx:680-689`）；创意和专业 store 的 `addNodeAt()` 都会在新增前调用 `pushHistory()`（`creativeStore.ts:196-208`、`professionalStore.ts:118-130`）。
- 影响：一次粘贴 N 个节点会压入 N 份历史快照；连续撤销时每次只撤掉一个副本，不能用一次撤销还原整次粘贴。
- 待确认：复制多个节点后粘贴，再按一次撤销，核对操作粒度是否符合预期。

### C-11：重复粘贴会把副本放在完全相同的位置

- 优先级：P3
- 判断：坐标策略由源码确认；遮挡表现待桌面复现。
- 证据：每次粘贴都基于剪贴板中原始节点坐标加同一个固定偏移 `40`（`CanvasApp.tsx:680-689`）；剪贴板不会随粘贴更新。
- 影响：连续粘贴时，各批副本坐标相同并相互覆盖，用户需要手动把遮住的副本分开。
- 待确认：对同一组选中节点连续粘贴两次，检查第二批是否完全遮住第一批。

### C-12：组件卸载与原生拖放监听注册竞态可能留下监听器

- 优先级：P2
- 判断：异步清理缺口由源码和本地 Tauri API 类型确认；需要生命周期场景复现。
- 证据：`onDragDropEvent()` 返回 `Promise<UnlistenFn>`（本地 `apps/desktop/node_modules/@tauri-apps/api/webview.d.ts:532-538`）。`CanvasApp.tsx:257-292` 在 await 注册前检查 `disposed`，但 await 返回后没有再次检查；cleanup 在 `CanvasApp.tsx:295-300` 只调用当时已有的 `unlisten`。
- 影响：若组件在注册 Promise 完成前卸载，cleanup 时 `unlisten` 仍为空；注册随后完成，监听器会留在 webview 中，并持有旧组件闭包，可能造成重复回调或对已卸载组件执行状态更新。
- 待确认：在路由切换/组件快速卸载时触发注册竞态，再返回画布拖入文件，检查回调是否重复；对照 `useWorkflowPersistence.ts:43-64` 已有的异步注册后再次检查 disposed 的模式。

### C-13：专业模式下导入图片/视频会写入不可见的创意画布

- 优先级：P2
- 判断：写入目标与当前模式显示的数据源由源码确认；用户路径待桌面复现。
- 证据：媒体导入处理器无论当前模式如何，都调用 `useCreativeStore.getState().addNodeAt()`（`CanvasApp.tsx:169-213`）；剪贴板监听也没有模式判断（`CanvasApp.tsx:709-735`）。渲染节点则按模式只选取一个 store（`CanvasApp.tsx:109-117,315`），并按模式选取节点类型（`CanvasApp.tsx:481-487`）。
- 影响：在专业模式粘贴或拖入图片/视频时，导入成功后节点被加入创意画布，但当前专业画布不会显示它；用户可能误以为导入失败。
- 待确认：切到专业模式后粘贴图片、拖入本地媒体，再切回创意模式确认节点去向；同时确认专业模式是否应禁用此入口或支持相应节点类型。

### C-14：桌面文件拖放忽略实际落点，媒体节点始终从窗口中心排布

- 优先级：P3
- 判断：坐标来源由源码和本地 Tauri API 类型确认；交互预期待确认。
- 证据：Tauri 拖放事件的 drop payload 带有相对 webview 左上角的 `position`（`apps/desktop/node_modules/@tauri-apps/api/webview.d.ts:54-66`）；处理器忽略该坐标，并将 `window.innerWidth / 2, window.innerHeight / 2` 传给媒体导入（`CanvasApp.tsx:270-290`）。
- 影响：用户把文件拖到画布某个具体区域时，新节点仍以窗口中心为基准排布；在已平移或放大的画布上，落点与新节点位置可能相距很远。
- 待确认：分别在视口中央和边缘拖入文件，比较释放位置与新节点位置。Tauri 类型注明坐标是物理像素，转换时还需考虑 CSS 像素比例。

### C-15：平移/缩放期间每次视口回调都会让画布根组件与小地图扫描节点

- 优先级：P2（大图风险）
- 判断：更新链与线性扫描已由源码确认；帧耗时/卡顿程度未测量。
- 证据：React Flow 在 pan/zoom 更新时调用 `onMove`（本地 `apps/desktop/node_modules/@xyflow/react/dist/esm/index.js:1325-1328`）；画布把每次回调写入 Zustand 视口状态（`CanvasApp.tsx:537-542,846`），而根组件订阅 `viewport`（`CanvasApp.tsx:88-100`）。小地图同样订阅视口和节点（`MiniMap.tsx:124-132`），每次渲染会扫描节点计算边界/最近节点并映射全部节点矩形（`MiniMap.tsx:63-75,97-115,271-291`）。
- 影响：平移/缩放过程中，更新频率跟随 React Flow 的 pan/zoom 回调；节点数较大时，小地图的节点扫描和 SVG 元素协调会反复执行，并触发画布根组件重渲染，可能增加主线程负担。
- 待确认：对不同规模图录制拖动/缩放时的 React Profiler 和主线程 profile；区分小地图成本与 React Flow 节点/边渲染成本。

### C-16：小地图用固定 240×120 尺寸估算所有节点

- 优先级：P3
- 判断：尺寸假设与节点卡片尺寸由源码确认；导航偏差需桌面观察。
- 证据：小地图边界、节点矩形和指向位置统一使用 `NODE_W = 240`、`NODE_H = 120`（`MiniMap.tsx:11-15,63-75,107-109,151-152,271-284`）；实际节点卡片宽度至少有 240、300、336 三种，且最小高度随输出 handle 数量变化（`WorkflowNodeShell.tsx:502-506`）。
- 影响：较宽或较高节点在小地图中的矩形、整体图边界和选中节点指向位置会偏小或偏移；大图适配比例和导航定位可能不准确。
- 待确认：分别选择 text-gen、category-picker 和多输出 handle 节点，对照真实卡片位置与小地图边界/指针。
