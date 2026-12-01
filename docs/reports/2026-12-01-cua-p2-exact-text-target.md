# P2：精确文本目标的根因与修复候选

## 结论和发布状态

承接 [记事本补验](2026-12-01-cua-p2-notepad-gate.md)。本轮已经复现并定位固定 Driver 的文本回退寻址问题，独立修复候选通过真实经典记事本及无焦点原生 Edit 测试。生产受管资源仍是原有官方 0.69.0，未加入任意本地 exe 信任、未关闭 hash、未移除 DPI 保护；不能把候选通过写成生产修复已经发布。

P2 仍需正式构建/分发并接入该候选，以及完整 100%/150%/200% 系统缩放矩阵；P3 未开始。本轮没有修改主项目生产 Rust、前端、权限或运行时依赖。

## 根因证据

固定源码中，press_key 已把有 element_token 的后台输入解析为该控件自己的 native HWND，并检查 PID、父子关系；type_text 在 ValuePattern 不可用时却调用 post_type_text_with_delay，重新寻找整个窗口的 focused_descendant，找不到则向外层 HWND 发消息。独立 UIA 选中的编辑器因此可能不是实际收件对象。

宿主实测明确复现：有效编辑器 HWND 为 130485456，线程 focused_hwnd 为 0，type 回执为 synthetic_events / unverifiable，独立文本仍为空。日志 target/cua-p2-notepad-addressing.log，25.16 秒。另用显式固定 hash 的官方 exe 进行受限 MCP 探针，空焦点时同样无法写入（target/cua-p2-notepad-token-red.log，8.29 秒）。这些属于实际内容失败，不是编译、UAC 或配置错误。

诊断也发现夹具的 TextPatternRange.Select 可能让该真实 provider 改变焦点，导致不同启动中前提不同。夹具现在仅对自有经典 Edit 的 HWND 用有 500ms 超时的 EM_SETSEL 初始化光标，不调用 SetFocus、不附加线程、不发物理输入。前台见证统一比较 GA_ROOT，避免遗漏内容子 HWND 成为前台的情况。

不强求真实记事本每次启动都处于空线程焦点；真实应用验证端到端兼容，严格的无焦点投递另由独立原生 Edit 测试验证。没有通过延长 sleep 或放宽最终全文断言使测试过关。

## 候选修改边界

补丁 [exact-text-target](../patches/cua-driver-0.69.0-exact-text-target.patch) 只作用于从固定提交 4faf963cb8744a104d920ad1a822a13d02a219d3 导出的隔离源码，借鉴/cua 未修改。

- 把原按键的原生控件资格规则收敛到 RetainedElement::native_background_message_target，按键与文字共用；目标必须有自己的 HWND，属于指定 PID，且是指定窗口或其子窗口。无法证明时返回 background_unavailable，不以当前焦点替代 token。
- 文字的 native fallback 和已证明严格前缀的尾部补发复用同一个精确目标，不重新查焦点。已有 UIA ValuePattern 成功但暂未读回的路径保持 unverifiable，不进入 native fallback。
- 默认批量文字遇到标准 Edit 类时，用一次有 1000ms 超时的 EM_REPLACESEL 替换当前选区，保留原有内容、插入点与撤销；CR/LF/CRLF 通过既有 text_units 规范化，UTF-16 代理对保留。该系统消息的跨进程字符串封送与现有 win32/combo.rs 使用相同依据。这样也避免 WM_KEYDOWN 经 TranslateMessage 排队后与后续 WM_CHAR 混排。其他类与显式逐字符节奏保留原消息投递方式。
- 消息超时报告结果未知并要求检查字段，不在该路径重放整段文本，也不转前台。输入后的原有 Cua 结果投影仍为 unverifiable；实际任务完成由独立全文读回和新快照确认，不伪造 confirmed。

以上是本地候选设计，依据当前固定 Cua 的 press_key、RetainedElement、combo、文本节奏实现，以及已锁定 Win32 绑定。未增加第二套宿主输入实现。

## TDD 与回归

真实记事本用例分别打开空合成文件和带 p2-seed: 的合成文件，每个目标连续写入两段文字，覆盖中文、换行、已有内容保留和 emoji；每次取新快照/token，并断言进入 synthetic_events 回退路径、独立全文一致、宿主观察包含预期文字、Driver 和自有目标回收。

无焦点底层用例在独立 GUI 线程创建不显示的标准 Edit，确认 GetGUIThreadInfo 的 hwndFocus 为空，再连续四次调用精确投递并读回完整文本；焦点始终为空。该用例默认 ignore，需显式选择，不在普通 CI 打开原生目标。

另一个合成 provider 故意接受 ValuePattern 写入但不发布新文本，验证回执保持 accessibility / unverifiable，字段和同名邻窗不变；在目标框架与编辑控件的 WndProc 直接计数 WM_CHAR/WM_KEYDOWN/WM_KEYUP，要求计数均为零，没有偷偷切换为原生消息重试。早期把此 provider 当作 native fallback 测试是不成立的；实际回执证明它走的是 UIA pending 路径，已按真实语义重写验收，不把那次失败算作回退修复失败或红绿证据。

本轮已执行：

| 验证 | 结果 | 证据 |
| --- | --- | --- |
| 官方 Driver 真实空焦点文字输入 | 失败，独立文本为空 | cua-p2-notepad-addressing.log / cua-p2-notepad-token-red.log |
| 候选真实记事本 + pending 不重放 | 2 通过，含 4 次真实文字投递 | cua-p2-text-candidate-final.log，34.10 秒 |
| 增加 native route 断言 | 2 通过 | cua-p2-text-candidate-route-final.log，27.39 秒 |
| 按前台根 HWND 严格复测 | 2 通过 | cua-p2-text-root-witness.log，20.98 秒 |
| 新导出目录重新构建后验收 | 2 通过 | cua-p2-text-fresh-acceptance.log，20.37 秒 |
| 增加 WndProc 原生消息零计数断言 | 1 通过 | cua-p2-text-pending-final.log，5.02 秒 |
| 无焦点原生 Edit 的四次多行追加 | 1 通过，0.03 秒 | cua-p2-text-native-unit.log |
| 原按键模块回归 | 3 通过 | cua-p2-text-key-regression.log |
| 文字读回、未知结果及尾部规则回归 | 12 通过 | cua-p2-text-result-regression.log |
| 主项目默认集成 | 2 通过、22 显式忽略 | cua-p2-text-default.log，0.35 秒 |

日志均位于忽略的 target 目录，仅记录本次合成内容和测试目标。没有读取或关闭用户已有的 Store Notepad；测试目标按自有进程句柄回收。

候选使用 stable rustc 1.100.0、--locked --offline、单 job、命令级 debug=0 构建。源码锁文件 hash 仍为 293b1d2223226ea015c11d0a05d72ce5ebc4412e57c0d7f1ec32df5abf127da4。上述严格验证的开发 exe SHA-256 为 312be573238f18a3c1b96b686577a8e303b35a7bff13eb68b6f46580fe7ebb93。

## 构建记录和后续准入

构建脚本现在按顺序应用 WGC 和精确文字补丁，build.json 用 patches 数组分别记录来源相对路径及 hash；旧的单 patchSHA256 字段不再足以描述组合候选，因此替换。binary / binarySHA256 等使用字段保持不变。没有将任何开发 exe 自动安装到生产资源目录。

补丁在固定原版源码上的 git apply --check 已通过，PowerShell 解析检查通过，cargo fmt --all -- --check 通过。构建脚本从新导出目录实际完成两份补丁校验/应用、编译及 build.json 写入（target/cua-p2-text-fresh-build.log，1 分 37 秒）；同一新产物的两项文字验收也通过。新产物 SHA-256 为 44a6b57160a61598a975f67eef198ba4ba412718d0cbbf2573749101f8423e72，元数据位于 target/cua-p2-build-86120cedb70845a5828d192b5581c4d1/build.json。导出路径改变后 hash 不同，不声称逐字节可复现。

补丁空白格式收口后重新应用到固定源码，并核对四个输出源码与上述实测构建逐文件一致（只规范化 CRLF/LF）；当前补丁 hash 与对应实测元数据的关联记录在 target/cua-p2-text-final-patch-verification.json。收口 diff 检查通过，测试自有进程无残留；用户已有的 Store 记事本保留。

未重跑全 workspace、全量 clippy、前端构建、DPI 静置全量原生回归或管理员 UAC。既有链接、上游废弃 API 等警告保留，未扩范围修复；本轮不再次重装固定 Rust 工具链或删除之前被策略拒绝清理的临时目录。
