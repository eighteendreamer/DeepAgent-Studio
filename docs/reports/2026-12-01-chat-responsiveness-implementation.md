# 聊天输出与交互响应修复

日期：2026-12-01。对应 [定位报告](2026-12-01-chat-output-latency-and-sandboxie-diagnosis.md)。

## 实现

### 实时显示与恢复回放

本地仍持有 live 回调的 run 由原实时流更新 transcript，恢复循环不再读取并追加其数据库后缀。重新加载后的 run 从会话历史去掉当前 run 的部分 assistant 投影，再按既有 run_events 游标恢复；提交投影与游标前校验 run 所有权和基线身份，拒绝异步旧响应覆盖新内容。已在前端结束的同一 run 不重复恢复。正常重复文本保留，没有字符串去重。

这是在现有两条传输上的本地所有权修复，没有新增事件仓库、全局轮询或运行链。raw live delta 与 durable batch 仍不是同一种 sequence，不能混用游标。

### 动效与可见进度

- 过程、思考和工具详情立即改变布局，不再播放 420ms 高度动画；内容增长不会重启高度补间。保留 100ms 淡入、120ms 箭头旋转，reduced-motion 禁用这些效果。关闭后移除详情内容并保留原焦点/inert 处理。
- 待办和文件变更弹层使用 compact 档位：140ms 打开、100ms 关闭，不使用菜单的尺寸形变及 370ms 交互等待。其他菜单不改变。
- 新增 `model_tool_progress`：step、tool index/call id、工具名、累计参数字符数、是否生成完毕。复用 RuntimeEvent / run_events / Tauri 投影，每 150ms 最多发布一次参数增量进度；开始和完成必发。此事件不含正文，不是批准或执行回执。
- `verification_started` 投影宿主命令校验、停滞分类、审查阶段。前端实时/回放共用活动状态投影，显示等待模型、生成文件内容、执行工具、校验/审查；计时从本轮开始计算，不再用工具耗时之和冒充等待时间。
- 移除逐事件完整 payload 的 console 输出。Chat Completions 每个请求只转发首个无语义变化的 chunk 诊断标记；usage、错误、请求起止与实际输出保持原链路。

新事件为增量协议扩展；旧终态、审批和实际 ToolStarted/ToolCompleted 契约保持原语义。CLI/机器消费者可通过 RuntimeEvent 序列化读取；桌面类型、日志分类及持久化阶段同步更新。

### 权限与自动校验

RunEnvironment 在没有显式后端覆盖，且原默认为 Sandboxie、有效权限配置要求 Direct 时，选择 Direct。自动审核/默认权限、显式 Sandboxie 以及管理约束保留原语义。不是全局禁用 Sandboxie，也不修改 Windows 的软件兼容模板。

自动发现的完成校验按实际创建/修改的文件类型选取步骤：独立 HTML 不会触发 Cargo 检查，Rust 文件或 Cargo 配置仍触发。此项不等于识别所有构建系统的资源依赖图；复杂资源生成和跨语言间接依赖仍可能需要显式检查。

本轮“跳过自动验证”采用结构化运行约束，不用中文/英文关键词猜测用户意图：

- 复用现有 `VerificationPolicy`，运行配置 `verification_policy`（兼容 `verificationPolicy`）覆盖持久化默认值；聊天和工作流共用解析。
- 现有 `todo_write` 增加可选 `automatic_verification: "disabled"`，工具说明要求仅在用户明确表示不要测试/自动检查时，在编辑前记录；todos 可以为空。
- 约束存放于本轮已有 TodoStore，由 Kernel、写后验证 decorator、停滞分类和完成审查共同读取。只允许本轮关闭，省略字段不会恢复；新 run 使用新的 store，不修改全局设置。
- 自然语言约束仍需要模型遵守工具说明并明确记录，不能声称任意一句“不测试”已由宿主语义解析器自动识别。本轮没有再加一个模型分类请求来识别它。
- 审批、权限、schema 验证、取消和文件写入回执继续走原链路。关闭自动验证不是放行高风险工具。

生产桌面的停滞分类只审核已有工具活动的回合；普通无工具会话直接结束。这个选择的代价是不会用该辅助模型拦截“零工具却声称完成”的答复；实际写入事实、权限与用户配置的其他完成约束不被取消。独立嵌入方原有 `with_stall_classifier` 行为保持兼容。

## TDD 与验证记录

先补 live/replay 双消费和权限矩阵测试：分别复现文字重复，以及 FullAccess 仍解析为 Sandboxie。新增动效/活动投影测试先得到 3 项失败，再实现对应逻辑。

| 验证 | 实际结果 |
| --- | --- |
| 前端过程、回放、进度、待办、会话控制及关联动效回归 | 77 通过 |
| Runtime 库全量测试 | 516 通过、3 ignored，40.26 秒 |
| 真实 ModelAgent 流与进度投影集成 | 1 通过，确认参数流不产生 ToolStarted、进度不含正文 |
| TodoWrite 回归 | 18 通过，覆盖本轮 opt-out、验证及不自动恢复 |
| RunEnvironment 权限/后端矩阵 | 3 通过，包含管理限制和真实文件工具 |
| 工程校验范围 | 8 通过 |
| 写后验证及本轮 opt-out | 15 通过 |
| 运行配置覆盖 | 1 通过 |
| TypeScript 检查 | 最终源码通过 |
| Tauri 后端 check | 最终源码通过，24.70 秒 |
| cargo fmt --all -- --check | 最终工作树通过 |
| cargo check --workspace --offline -j 1 | 通过，15 分 09 秒 |
| 独立 Vite 生产打包 | 最终源码通过，77 秒；原大 chunk / browser externalization 警告保留 |
| 完整 pnpm build | 执行后停在既有 check-hover-info.test.cjs:49 的搜索开关断言 |

Runtime 首轮新增测试误将接纳事件计入进度事件数，随后按 event_type 过滤修正，并取得上述全量通过结果；没有删除接纳事件或放宽终态验证。

### 界面实测范围

用独立 Vite cache 和本机合成页面加载真实 MessageTurn、过程详情、WorkMetaRow、ComposerActivityBar、Popover 及样式，避免改写开发应用的依赖缓存或触碰用户会话。

六次点击的 pointerdown 到第二次 requestAnimationFrame 测量值分别为 10、20、13、14、29、21ms。其中代码展开/收起为 10/20ms，待办打开/收起为 14/29ms。三秒合成参数流期间字符数持续更新，并能切换为审查阶段；截图核对布局成立。该数字是内嵌浏览器内的绘制机会测量，不是物理屏幕延迟，也不是完整 Tauri 应用的全场景基准。开发页面还观测到首次加载/弹层初始化等 61–181ms 长任务，未把它们隐藏为“零长任务”。

没有运行真实付费模型重做该 HTML；没有点选 Sandboxie 全局兼容设置，没有安装、关闭或修改用户软件。

## 全仓限制与交付范围

`cargo test --workspace --lib --offline -j 1` 完成编译后仍在参考依赖 `async-openai-macros` 测试进程启动时遭遇 `0xc0000135 / STATUS_DLL_NOT_FOUND`，未取得全仓测试通过结果。本轮仅给该命令的子进程 PATH 临时补充了当前 Rust 工具链 bin，未修改系统环境；这一尝试没有解除阻塞，没有进一步扩展为工具链修复。

工作区 check 已通过。没有运行完整 clippy；仓库原有的重复 path 属性、CRT 链接和未使用依赖等警告保留。原有 GPUI、SSH、模型适配及画布的未提交修改保留；共享文件中的既有格式调整也从暂存内容中分离，提交只包含本轮改动。
