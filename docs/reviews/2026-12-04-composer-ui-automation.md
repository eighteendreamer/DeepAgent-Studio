# 发送队列 UI 自动化验收

日期：2026-12-04。运行正式 Windows Tauri/WebView2 界面，脚本为 `apps/desktop/scripts/check-composer-native.cjs`。通过 Playwright CDP 操作输入框、发送按钮、编辑、移除、折叠和鼠标滚轮；Tauri command 用于读取数据库结果、配置本机模拟模型以及清理夹具。

使用 D 盘独立临时数据和 loopback Responses 模拟服务，不调用用户模型，不修改现有会话或重启用户当前软件。测试进程最后退出；截图和脱敏的合成数据证据保存在仓库根目录 `target/composer-ui-automation-20261204-verified/`，日志为 `target/composer-ui-automation-20261204-verified.log`。

## 发现并修复

初轮在容量场景失败：两条排队消息执行完后，输入框已经显示“发送”，但新发的 `hold-capacity` 仍被收入待发记录，导致后续条数比预期多一条。

根因是 App 的 `session://completed` 回调只清空可见的 `runningSessionIds`，没有清理 `activeRunIdsRef`。运行集合清空后恢复循环停止，而下次 `onSubmit` 仍根据残留的运行 ID 选择排队路径。

完成通知现在只在运行 ID 相符时，同时清理运行映射、缺失计数、更新时间和界面忙碌状态。旧任务的完成事件不会清掉已经替换它的新任务。使用实际生产回调先补失败测试，再修复；相关 20 项前端回归及完整 `pnpm build` 通过。

## 复测结果

所有容量记录均通过输入框逐条发送产生；没有绕过发送入口直接灌入待发记录。

| 待发消息数 | 列表可视高度（CSS px） | 列表内容高度（CSS px） | 横向溢出 |
| --- | ---: | ---: | --- |
| 1 | 28 | 28 | 无 |
| 4 | 112 | 112 | 无 |
| 8 | 112 | 224 | 无 |
| 32 | 112 | 896 | 无 |

- 八条消息时通过真实滚轮滚到底，第八条进入可视区，聊天区滚动位置保持不变；截图为 `queue-8-scrolled.png`。
- 第 33 条被拒绝，原草稿保留；通过界面移除一条后，重试成功并追加到队尾。
- 编辑第 16 条后仍返回第 16 位，消息身份保持不变，之前未提交的草稿恢复。
- 初始编辑场景验证无编辑弹窗、暂时撤回、取消恢复、编辑期间前驱结束也不派发、原位发送、暂停后刷新保留，以及继续后两条消息按顺序各执行一次。
- 收起/展开、长文本 Enter 保护与 Ctrl+Enter、引导取消前驱、实际进程重启后偏好和编辑状态恢复均通过；待发队列重启暂停且不会自动执行旧内容。
- 页面未捕获到 JavaScript 异常（`pageErrors: []`）。容量场景中的预期“队列已满”提示不计作脚本异常。

本轮结果限定于上述 Windows Tauri 会话发送与队列场景，不代表全系统页面验收。未调整 Rust 业务代码或权限边界；临时构建只使用命令行 debug profile 覆盖，未修改用户构建配置。

## 执行中横向滚动条回归

后续截图指出执行中行仍有横条。之前的容量检查覆盖了静止排队行，漏掉执行中图标的旋转相位。新脚本 `apps/desktop/scripts/check-follow-up-overflow.cjs` 直接挂载正式 FollowUpPanel 和正式样式，在 Windows Edge 中复现：360px 视口下，14px 图标旋转至 45° 时，310px 宽的列表出现 313px 的内容宽度；`overflow-x` 由浏览器计算为 `auto`。

修复给旋转图标保留固定的 24px 空间，并明确指定列表 `overflow-x: hidden`、`overflow-y: auto`。正文继续使用单行省略，不扩宽列表。

六项实际组件浏览器回归通过：360px/896px 视口，分别覆盖执行中短文本、执行中超长中文加无断点 URL、八条超长排队文本。检查最不利旋转相位、内容宽度等于可视宽度、单行 ellipsis、28px 行高、112px 纵向可视区，以及滚轮到达底部。截图和结果在 `target/follow-up-overflow/`。该专项是正式组件的浏览器验收，不启动 Rust 宿主、数据库或模型。

此次完整 `pnpm build` 通过（含现有前端门禁、TypeScript 和 Vite），日志为 `target/follow-up-overflow-build.log`。未重跑 Rust 编译或原生宿主测试；本次只调整组件布局与 CSS。
