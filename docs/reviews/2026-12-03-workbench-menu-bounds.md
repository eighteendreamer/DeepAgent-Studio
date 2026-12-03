# 工作台工具菜单越界修复

## 根因与改动

截图中的底部“＋”菜单由 SidebarPluginHeader 自行渲染：absolute/right-0/top-full，只能向下展开；没有碰撞判断、高度约束，且处于工作台 overflow-hidden 容器内。

替换为项目已有 shadcn DropdownMenu，复用 Radix portal、碰撞翻转、键盘导航、Escape/外部关闭及现有动画。按窗口可用高度限制菜单（最高 420px），内容超长时内部滚动，保留 8px 窗口边距。底部和侧边工作台使用同一标题组件，无需复制定位逻辑。

实机验收还发现 SpringSurface 只在首次挂载读取 data-side/data-align。当 Radix 完成测量后从 bottom 翻到 top，动画仍跟随旧方向。修复动画定位与高度计算读取最终方向，观察方向变化，并重新读取当前高度限制；没有改变既有动画时长。

## 验证

- 新测试先验证旧代码缺少共享碰撞边界，再验证修改后的菜单配置、空列表入口与真实选择回调。
- 执行生产 SpringSurface 中的 dimensions/place 回调，覆盖首次测量后发生方向翻转，以及窗口边界约束。
- 在现有 Tauri 主窗口和用户数据上运行 scripts/check-workbench-menu.browser.cjs，不创建隔离会话，不调用模型，不向终端输入命令。
- 800、600、360px 视口高度下，7 项工具菜单均翻向 top，动画面板跟随触发器上方，不超出上下左右边界。
- 800/600px 时内容高度 264px，完整展示；360px 时可视高度 186px，内部滚动可到达最后一项。End 导航、Escape 关闭通过，无页面错误。
- 截图和布局指标保存在忽略的 apps/desktop/target/workbench-menu/；构建日志为 target/workbench-menu-build.log。
- 更新现有文字可读性测试的模块加载器以跳过 CSS，因为组件现在复用既有 SpringSurface 样式。
- 完整 pnpm build 通过：941 项 Node 测试、TypeScript 检查及 Vite 构建；保留既有打包体积/浏览器模块兼容提示。

涉及文件：SidebarPluginHeader.tsx、ui/SpringSurface.tsx、菜单回归测试及 package.json 门禁。无新依赖，无数据库迁移，无权限改动。测试后移除视口模拟并关闭临时调试端口。
