# 待发送队列：Goal 样式预览

仅为布局提案，不修改正式 FollowUpPanel，也不调用 Tauri、数据库或模型。

在 `apps/desktop` 运行 `node demos/follow-up-strip/build.cjs`，生成可离线打开的 `target/follow-up-strip-preview/index.html`（仓库根目录下）。构建复用现有 esbuild、PostCSS、Tailwind，不新增依赖。

直接引用正式 `ComposerGoalBar`、Button、Textarea、Dialog 和 HoverInfo。队列沿用 Goal 的内缩、浅底、顶部圆角和输入框重叠关系，不再使用独立卡片。行高 28px、图标按钮 24px；常规行不重复显示“排队中”；错误原因通过“待确认”悬停查看。最多显示四行，更多消息在列表内部滚动；可收起到标题行。

预览包含待确认、多条消息、Goal 与队列共存三个场景。暂停/继续、收起/展开、编辑、移除、重试确认和追加消息为本地演示；立即引导仅提示演示结果，不执行任务。

Windows Edge 实际渲染验证通过：两条消息各 28px，队列总高 104px（含被输入框覆盖的 12px）；八条消息的列表可视区 112px、滚动高度 224px；编辑和折叠正常，480px 宽窗口无横向溢出，页面脚本错误为零。

验证截图和记录保存在仓库根目录的 `target/follow-up-strip-preview/`，不提交生成文件。生产输入框仍保留原有样式，预览仅模拟输入框外观。
