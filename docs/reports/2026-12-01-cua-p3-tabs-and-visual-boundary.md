# P3 标签页、独立窗口与视觉边界

日期：2026-12-01。本轮沿用固定 Driver `0.69.0+deepagent.p2.1`，不重新发布二进制，不改变用户授权、系统缩放或已有浏览器 Profile。

## 从真实探针到宿主接口

固定源码 `cua-driver-core/src/browser/tools.rs` 明确区分 `browser_click` 的 `dom_event` 与 `trusted`，两者都可以要求 background delivery。前序测试固定使用合成事件，不能据此认定链接默认行为已经完成。本轮真实 Edge 探针明确请求 trusted：同源 target=_blank 链接打开第二个实际标签页，重新绑定得到两个标签页，原绑定仍指向原页面。没有关闭 popup 防护、注入通用脚本或自动转前台。

宿主 TDD 首先在 `tabs` 契约断言失败，随后增加同一个 `computer_browser` 的增量动作：

| 动作/字段 | 边界 |
| --- | --- |
| `tabs` | 只枚举固定 Driver 自行启动、已持有进程句柄的同一浏览器 PID 下的合格窗口；每个窗口必须精确绑定。只返回授权 origin 的 URL、标题和临时宿主 ref，不返回未授权标签页的元数据 |
| `select_tab` / `tab_ref` | 只接受本次运行生成的宿主 ref，选择前重新验证真实窗口和实时页面 URL。改变后续工具目标，不调用窗口激活 API；不会发布内部验证用的合并文字树 |
| `click.input_route` | 默认维持 dom_event；调用方可显式要求 trusted。两者都固定 background；不在失败或未知结果后切换路径重放 |

标签页 ref 在再次列举、选择、导航或输入时失效，元素 ref 在列举或选择时清空。切换后仍须重新 observe，不能跨 tab 或跨运行使用旧引用。新窗口仅限同一自有 PID，不能指定原始 PID、window、target、tab 或已有 Profile。只读授权可以列举/选择，但仍不能点击或输入；AlwaysAsk、远程、沙箱和子代理门禁沿用原实现。

这些映射是本地设计，建立在已查证的固定 Driver 原生绑定/文字树契约上；没有另建 MCP registry、审批中心、模型循环或 run store。授权持久化字段、Tauri command 与前端类型不变。

## 视觉路径的实际阻塞

固定 Driver 的 include_screenshot 捕获精确标签页 viewport 的合成 PNG，不会只输出已过滤的主框架。探针在授权顶层 loopback origin 的页面中嵌入另一个未授权 origin，并为 iframe 绘制已知 RGB 色块。实际 PNG 解码后检出 94,793 个对应像素，证明未授权 frame 的画面进入原始截图。探针只使用自有合成数据，图片没有发送给模型或写入用户附件库。

因此，不能把文字树的 `frame=main` 字段过滤当作图片隔离；当前宿主继续拒绝 screenshot 参数，也不发布图像工具。下一步必须先在受管 Driver 边界提供可验证的 frame 安全截图，或设计经用户显式同意的独立可见合成画面授权，完成权限、存储和模型协议测试后再开放。不得通过通用桌面截图绕过当前浏览器范围。

## 验证记录

| 项目 | 实际结果 |
| --- | --- |
| 固定 Driver 的可信链接探针 | 1 通过，真实创建第二个标签页，原标签页地址不变；扩展像素探针后 10.87 秒通过，`target/cua-p3-tabs-visual-probe.log` |
| 宿主 TDD | 实现前缺少 tabs，断言失败；扩展后的真实宿主用例 1 通过，96.88 秒，覆盖独立 popup 中文输入、旧引用、跨运行、站外元数据过滤和进程/目录回收；`target/cua-p3-host-tabs-final.log` |
| 当前模型多标签页 | qwen4-max / chat_completions，1 通过，129.29 秒；11 次工具调用，含开标签页和计数按钮各一次点击、列举、选择、中文输入、结束；独立页面 oracle 和持久化成功终态一致；`target/cua-p3-live-model-tabs.log` |
| 最终默认回归 | 4 通过、32 显式忽略、0 失败，0.90 秒；`target/cua-p3-tabs-default.log` |
| 最终原有浏览器宿主回归 | 只读/取消/旧授权、双浏览器生命周期、未授权 iframe 过滤共 3 通过、0 失败，86.56 秒；`target/cua-p3-tabs-host-regression.log` |
| 插件分发与前端已有交互 | 15 项通过；许可证检查通过，10 个插件、3 个第三方插件 |
| 格式 | `cargo fmt --all -- --check` 通过 |

真实模型沿用前序只读配置快照、只读钥匙串封装和既有 ModelAgent/AgentKernel，不向模型发送真实用户页面、聊天或原始凭据。新测试与旧单标签页测试共用同一个验收入口，没有再写模型循环。

更新插件说明时增加了 computer-control 的实际 Git 检出 hash 测试：`core.autocrlf=true/false` 最初均失败。按已有 REA/WEDecode 边界固定该插件文本为 LF 后，两种检出均通过；MIT 许可文字不变，复核并同步源 hash 为 `sha256:8dc509bb9f340f1cfa26c364b7bb3fe0b97bff2b55ad80dd68526764abf57f4e`。没有关闭 hash 校验或修改 Git 配置。固定 Driver 二进制 hash 不变。

Rust 验证使用正常 Cargo 的 `-p deepagent-app-core --features keychain,web --test computer_control --offline -j 1`，编译当前工作区源码；本轮没有使用隔离替代 runner。链接保留既有 LNK4098 警告，运行通过。未执行全 workspace 测试或全量 clippy；本轮没有修改 Tauri command、前端类型或 UI，未重复完整前端构建。没有推送或发布新的 Driver 资源。

## 已知限制

本轮没有严格静置键鼠验收，不能据此宣布整套不抢焦点矩阵通过。已有 Profile、视觉模型调用、更多动态 iframe/OOPIF、冷启动及断连时延仍需单独收口。前序的 120 秒断连等待未在本轮调整。

宿主第一次实跑在初始 navigation 返回拒绝；该次断言未记录拒绝正文，不能补写根因。添加诊断后，同一生产实现通过后续实跑。没有加入导航重试或放宽成功断言；该记录保留为冷启动矩阵未收口的证据。
