# 右侧变更工作区接入

## 正式交互

- `ComposerActivityBar` 的变更胶囊直接打开、选中同一个右侧 `changes` 标签；步骤保留原有独立浮层。
- 复用 `RightSidebarWorkbench`、插件标签注册、文件预览入口以及最大化能力。
- 文件列表使用紧凑行。上层目录从左侧省略，优先保留文件名和后缀，完整路径使用既有 HoverInfo。
- 文件列表上下滚动；每个展开的代码差异左右滚动，文件头不随代码水平移动。键盘可聚焦滚动区域。
- 范围包含最新一轮、已有历史轮次、Git 工作区。旧轮次缺少快照时明确提示，不使用当前文件伪造历史。

## 数据边界

沿用现有 checkpoint 表和 manifest，不新增事件库或快照数据库。首次写入前的备份仍用于 rewind；工具实际完成后，在 blocking pool 内计算基线至当前确认内容的净差异，将受限 patch 与摘要写入同一 checkpoint 存储目录。工具失败但已落盘的部分变化也保留；记录失败不得篡改工具执行结果。

参考本地 Codex `core/src/turn_diff_tracker.rs` 的轮次基线、净差异、修订缓存与计算预算。这里的接入属于适配现有 checkpoint 的本地设计：支持 write_file、edit_file、multi_edit、apply_patch、delete_path、move_path 已知目标；不声称可以准确归属任意 shell 或外部进程修改。

- 每个文本输入最多 512 KiB，diff 计算 deadline 100ms，单个保存 patch 最多 96KB，每轮最多保存 128 个文本 patch。
- 二进制、非 UTF-8、目录、超限文件显示原因，行数保持未知。
- 新轮次记录空 checkpoint，避免空轮次继承上轮修改；无持久 run 的既有测试／临时 manager 保留原行为。
- 查询检查当前会话及分支归属，patch 读取检查目录边界与摘要。敏感正文不写日志。
- 面板关闭时不请求历史差异；摘要请求按修订合并，旧响应不能覆盖新缓存；展开文件才读取 patch。
- 文件和代码行分批呈现，内存缓存有数量上限；localStorage 只保存范围、展开路径和换行偏好。
- Git 工作区使用 HEAD 对最终工作树内容的比较，匹配现有统计；旧 Git Workbench 的 staged／unstaged API 保持兼容。

## 验证范围

新增测试先失败，再接正式实现。覆盖用户已有修改、同文件多次写入净差异、磁盘后续修改不污染历史、新建／删除／无变化／二进制、空新轮次、跨会话访问和 patch 路径越界、已暂存与未暂存混合修改，以及前端入口、行号、上下文折叠、合并请求、修订竞争与失败重试。

真实 Tauri 使用现有数据验证胶囊、唯一标签和历史／工作区选择。正式组件另用当前项目的真实 Git 结果验证 99 个文件、上下滚轮、横向滚轮及 340px 文件名显示；未发送模型请求或执行用户命令。验收截图和运行输出位于忽略的 target 目录。

最终验证结果：

- `pnpm build`：972 项门禁通过，TypeScript 与 Vite 构建成功；最后的小幅修订再次通过 TypeScript、Vite 及 30 项相关前端测试。
- `cargo test -p deepagent-app-core --test workspace_changes --offline -j 1`：6 项通过，包含关闭并重新打开数据库后的历史差异读取。
- `cargo test -p deepagent-runtime --lib checkpoint --offline -j 1`：23 项通过；文件工具流水线兼容测试另有 1 项通过。
- `cargo fmt --all -- --check`：通过。
- Tauri 打包宿主编译成功；真实页面确认协议 v1、唯一变更标签及重载后范围恢复。日常宿主已重启，临时调试端口关闭。
- `cargo test --workspace --offline -j 1`：被原有 `tests/computer_control_all_apps.rs` 编译错误阻塞，首个错误为文件顶层 `use super::*`，另缺 Fixture 等定义；未修改该测试。

## 当前限制

第一期是本地只读变更查看，不增加暂存、回滚、提交、远程文件修改等操作。升级前未保存的轮次差异无法追溯补齐；任意 shell 修改可在 Git 工作区查看，但不会冒充精确的本轮工具变更。历史选择目前显示最近 100 个有效 checkpoint。
