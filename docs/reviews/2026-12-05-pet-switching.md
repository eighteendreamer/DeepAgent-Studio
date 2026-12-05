# 宠物切换修复与素材补齐

## 根因与边界

原实现把列表三视图直接作为视频 poster，并以角色 ID 重新挂载预览。每次切换都先显示封面再解码视频；保存时全局 busy 又禁用全部卡片。只覆盖 disabled 样式并没有修复媒体加载或并发状态的设计。

本轮把三个职责分开：

1. `thumbnail` 专用于列表三视图；新增的可选 `poster` 专用于完整动画画布首帧。七个内置角色均有独立首帧；原蓝毛小女仆保留原三视图，六个新增角色补绘三视图。
2. 设置页复用 `PetPlayer` 的两个视频缓冲区，保留已显示的视频，等请求角色的首帧可呈现后再用 180ms 透明度过渡。字幕跟随实际已显示的角色；失效请求不会覆盖当前选择。加载失败保留旧画面并提供重试。减少动态效果系统设置会关闭过渡。
3. 设置写入使用一个进行中的请求和一个合并后的待保存意图。界面立即投影最新选择，旧回执无法覆盖后续选择；失败后重新读取原生设置，移除失败意图，继续保存后续操作。卡片、开关、自定义控件均可继续操作。

写入队列沿用项目 `useWebSearchSettings` 的串行发布原则；媒体继续复用已有播放器。未新增 Tauri command 或第二套宠物持久化。

## 素材

详见 [ARTWORK.md](../../apps/desktop/src-tauri/resources/pets/dsh-pet/ai-pet-7in1/ARTWORK.md)，包含文件路径、来源、工具与完整提示词。三视图补绘使用已授权的 imagegen CLI/API，模型 `gpt-image-2`。它们属于基于正面参考生成的衍生设定，不冒充上游动画原始帧。

导入脚本保留补绘封面，重新生成真实待机首帧并更新资源大小和 SHA-256。角色 ID、资源命名空间 `dsh-pet/1` 与自定义包 v1 保持兼容；原创建、导入、左右奔跑、小憩与自定义设置链路保留。

## 验证

- `pnpm build`：通过（984 通过、3 跳过、0 失败），含 TypeScript 和 Vite 生产构建。
- `pnpm test:pets`：15 项通过，覆盖真实资源哈希、独立首帧尺寸、连续选择合并、返回原角色、切换期间开关及尺寸编辑、失败重读与后续恢复。
- `node scripts/check-pet-settings.browser.cjs`：使用真实七角色动画与真实设置/播放器组件，隔离原生桥接。连续选择、保存延迟、保存失败、视频慢加载、过期媒体、播放失败重试，以及动作菜单、模型切换不影响角色、任务/审批提示、自定义和创建入口均通过。
- 截图检查：`apps/desktop/target/pet-audit/settings-and-pet.png` 与 `switch-pending.png`。列表所有内置角色均显示正、侧、背视图；切换期间列表不禁用、不整体变淡。
- `cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --lib pet --offline`：14 项通过，使用真实 FFmpeg，覆盖新 poster 路径、旧 catalog 兼容、自定义包 v1、资源安装修复与宠物创建导入。
- `rustfmt --edition 2021 --check apps/desktop/src-tauri/src/pet_store.rs` 和 `git diff --check`：通过。

浏览器验证使用模拟原生桥接，不能等同于已打包桌面应用的完整验收；没有调用模型或改写用户宠物设置。现有工作区的其他模块改动未纳入本轮提交。
