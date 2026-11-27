# GPUI 原生迁移入口规则

继承仓库根 AGENTS.md。当前用户指定 GPUI Kit，因此本目录基础控件来自 gpui-kit::component，不引入 React/shadcn 页面。

- 每个页面单独放 `src/plugins/<page>/`；一个代码文件不能实现多个页面的业务。
- Host 只处理窗口、插件插槽、导航和公共 typed action；页面不直接引用其他页面。
- 这是编译期内部页面插件，不是第三方插件沙箱或动态 ABI。不要擅自引入 gpui-shell、动态库加载或脚本执行。
- 禁止使用 Alert、AlertDialog 或原生阻塞 alert；提示统一经过 `feedback` 的 Notification，确认用普通 Dialog，审批复用原审批链。
- 不新增 runtime/store/审批/取消/工具注册表。真实业务接入必须复用现有 AppCore 和权限边界。
- 终端/画布采用经验证的专用 Rust 显示内核；不将普通文本或静态矩形视为替换完成。
- 保留原 desktop 入口；不要自动写生产数据、启动 PTY 或访问密钥来验证预览。
- 修改后更新 `docs/ui/gpui-migration-progress.md`：具体功能、未完成项、验证结果、入口和回退状态。
- 只有实际编译/测试/原生窗口验证通过才写“预览已验证”；没有切换生产入口不能写“已替换”。

本目录独立 workspace，命令见 README.md。新依赖版本/签名从锁定源码和官方资料核实，不从旧版文档猜测。
