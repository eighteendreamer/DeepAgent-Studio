# 知识库迁移对照

本轮按用户最新决定只实现列表；图谱等待 Arc-rs 图谱 UI 组件发布后接入。

## 原版依据

- `apps/desktop/src/components/KnowledgeView.tsx`、`KnowledgeView.css`：工具栏、响应式列表、详情/编辑抽屉、草稿与确认弹窗。
- `apps/desktop/src/api.ts` 和 `apps/desktop/src-tauri/src/lib.rs` 的 `kb_*` commands：CRUD、重扫、草稿采纳/丢弃、自动注入/自动沉淀。
- `crates/deepagent-app-core/src/knowledge_service.rs`：项目及全局 vault、共享索引、绑定项目视图、聊天检索与自动捕获。

## 本地宿主适配边界

| 原版行为 | 原生实现位置 |
| --- | --- |
| 标题、数量、搜索、图谱/列表、草稿/重扫/设置/新建 | `plugins/knowledge/layout.rs` |
| 标题/正文/标签不区分大小写筛选；宽屏最多三列 | `model.rs`、`layout.rs` |
| 详情：类型、作用域、标签、原样正文；编辑/删除/关闭 | `detail.rs`，复用紧凑 Arc Drawer |
| 新建/编辑：类型、作用域、逗号分隔标签、正文、取消/保存 | `editor.rs`；已有条目作用域不可改，保留原 title+scope upsert 契约 |
| 草稿弹窗、采纳/丢弃、删除二次确认、两个自动开关 | `dialogs.rs`；普通 Dialog 和 Notification，不使用 Alert |
| 读取/重扫和写盘 | `backend/knowledge.rs`；通过 `backend::run` 离开 UI 线程 |

应用只创建一个共享 `KnowledgeService`，同时提供给 `ChatService` 和页面；不新建 vault 格式、索引或检索链。页面打开时取得绑定的项目 handle，编辑期间不会因项目变化而写到另一个项目。两个捕获开关沿用原服务当前进程内配置语义，不额外引入持久化。

## 图谱后续接入

当前默认显示列表，图谱入口禁用，不渲染示意节点。后续应核对已发布 Arc-rs 组件的 API、许可证、GPUI Kit 版本、布局及大图性能，再接入原知识 DTO 与抽屉选择。

最初调研的 [gpui_interop 0.2.1](https://crates.io/crates/gpui_interop/0.2.1) 为 Apache-2.0，发布清单依赖 `bite-gpui 1.25`、可选 `wgpu 30.0.1`。[上游说明](https://github.com/bite-gpui/gpui_interop) 的 Windows 通道是 D3D12 共享纹理与共享 fence → D3D11。它的 `GpuCanvasContext` 属于另一套 GPUI 类型，不能直接放进当前 Kit 0.11.0 / `gpui-pre 0.3.14`；本地锁定源码的 `surface()`/`paint_surface()` 仅提供 Apple 平台 CVPixelBuffer 入口。此次没有引入该依赖，也没有修改窗口渲染后端。用户已决定等待 Arc-rs 组件，后续不以本轮调研替代正式兼容验证。

验收结果和剩余差异以 `gpui-migration-progress.md` 中 R031 为准。原 Tauri 页面保留作为回退。
