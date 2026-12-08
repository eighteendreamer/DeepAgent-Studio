# P5 第二批：显式模型能力与规则清理

接续 `2026-12-07-sdk-protocol-p5-management.md`，基线 `e7cb5b0c`。
范围是 Harness 主循环及其共享模型能力解析；画布独立模型管理不在范围内。

## 行为与删除

- 删除 discovery 中按模型名推断容量的规则；目录返回的容量字段逐字段保留，
  缺席时使用产品默认上下文容量 1,000,000 和现有输出上限 32,000，并标记
  `ConservativeFallback`。用户在 Harness 模型设置中保存的容量始终优先。
  模态信息只接受显式目录字段或已有的官方声明映射，不从名称猜测容量。
- 清理未经显式配置的域名参数覆盖，但保留协议工厂和有依据的 provider/model
  兼容映射。没有保存默认档位时保持“模型默认”，不强制写入 High；Claude 始终思考
  的模型最低档为 Low，历史 Off 选择归一为 Low，不向供应商发送 `disabled`。
  `reasoning_efforts`、格式和目录默认值仍按统一协议字段映射到三种 SDK 请求。
- 保留 AppCore 的 `model_calibration` 认知层提示词。它只提供模型家族的认知指导，
  不选择协议、容量、思考参数或 HTTP 传输。
- `/doctor`、余额适配器和离线 tokenizer 不属于本轮 P5 的迁移范围，保留既有行为。
  `/doctor` 继续通过已选供应商的 SDK 校验模型目录；余额继续使用现有显式账户适配器。
- 修正文档注释：48 MiB 完整请求限额是应用内存/传输防护，不再宣称是通用供应商限制。
  未新增模型选项、迁移或重写用户数据库，也未修改画布。

## SDK 不提供的现有配套能力

沿用 P0 E4，但本轮再次核对源码，不能以旧代码存在作为保留依据：

| 功能 | SDK 依据和缺口 | 最小保留边界、验证及删除条件 |
| --- | --- | --- |
| 账户余额 | 两套锁定 SDK 的资源目录没有 `/user/balance`、New API、sub2api 账户余额资源 | 仅 balance.rs 的显式 BalanceKind 和有界 GET；不参与推理发送/拆帧。Auto 仅在用户选择 Auto 时探测两种账户合约。余额未知、精度、错误脱敏和同源重定向回归保留。SDK 提供对应账户资源后迁移；P6 收回旧传输时需给此 GET 留最小独立边界，不能保留旧流发送器。 |
| 本地离线 prompt 估算 | anthropic-sdk `resources/messages/types.rs::count_tokens` 是网络 POST `/v1/messages/count_tokens`；async-openai 的计数接口同样不是离线编码器；SDK 不提供所需的本地 BPE/模板 | 保留固定 deepseek-recipe 0.2.0、长度/SHA 校验的嵌入资产和官方版本精确别名。只估算，不发模型请求、不决定协议/参数、不用作实际计费。未知版本不声称匹配；图片和 hosted search 不伪造精确计数。SDK 提供匹配版本离线编码器后替换。 |
| 图片与请求大小防护 | SDK 请求类型不验证本地附件原始字节的解码、摘要、内存预算 | 继续复用 image_input 和单一有界序列化器；不引入特定模型例外，不自动上传/转码，SDK 保持 HTTP/类型解码唯一所有者。 |

Tokenizer 依据及许可证仍在 `crates/deepagent-models/assets/deepseek-tokenizers/README.md`。
`tokenizer.rs::count_wire` 将 SDK 序列化的请求交给官方 recipe 类型/转换器用于本地测量，
不解码供应商响应，也没有推理发送 fallback。测试继续验证损坏资产、缓存失效、不同请求
并发、计数来源及异步执行；供应商返回 usage 和已持久化费用不受本次变更影响。

## 测试迁移

新增 `explicit_capability_policy.rs` 回归覆盖三处：未配置默认值不自动 High、
容量只来自显式目录或设置、目录 Low 不被兼容映射覆盖。

- 原模型库单元测试保留容量逐字段合并、零值/超大值、来源及未知元数据断言；
  将“模型名必须给大容量”等旧规则期望改为当前显式声明契约。
- thinking_declaration/partial_capacity 删除能执行旧 EventSink producer 的模拟实现，
  只在 SDK HTTP 边界捕获请求。显式参数与默认值的三协议发送、非法档位零请求仍检查。
- Harness 设置测试的鉴权失败经 SDK 解码；原生 Messages 目录采用真实本机 HTTP，
  SDK 产生 x-api-key/anthropic-version，并验证四种部署路径；没有模拟旧 GET 的业务入口。
- 路由档位测试三协议都使用真实 loopback HTTP/SSE，旧 stream 入口直接 panic；
  保留取消入口、全部档位、禁用、旧显式声明、零请求与结果正文断言。
- 新增 SQLite 关闭重开测试：目录 Low 默认保留，用户覆盖容量/格式/档位后，重开及
  再次获取目录不改写原始行，运行路由仍解析为用户保存值。
- 扩大回归暴露的设置/会话/运行路由样本同步补显式 effort 元数据，保留原档位保存、
  启动绑定、跨主机更新及重开断言；Medium 按其声明发 medium，不再指望模型名映射。
  RecordingTransport、GateTransport 的旧 producer/GET 已改为 SDK HTTP 捕获与异步等待。

不为维持旧测试恢复隐式规则。其他尚未迁移的 Kernel/CLI/Hook/Cron 等 Transport
夹具仍按 P6 改到 SDK HTTP 边界；这些不是继续保留旧推理链路的理由。

## 验证

日志仅使用合成凭据和数据，保存于 `D:/DeepAgent-TestTemp/sdk-p5-policy/`；
构建复用 D 盘 target，TEMP/TMP 指向 D 盘测试目录。没有付费 API、真实文件上传、
生产数据库修改或桌面重启。

- 模型全目标首轮：496 通过、3 失败、8 原忽略，46 组结果（包含 doctest）。三项失败
  分别是余额路径红测、partial_capacity 和 thinking_declaration 的旧隐式期望；已迁移。
- 最终复测：模型库 269 项、explicit_capability_policy 3 项、partial_capacity 2 项、
  thinking_declaration 12 项全部通过。合并首轮其他未失败目标，覆盖 499 项；这不是
  “最终代码又执行了一遍所有目标”的声称，证据分别在 models-all/models-green.log。
- AppCore 最终：harness_model_service 28、harness_model_resolver 12、
  model_capability_partial_audit 3，43 项全部通过（app-final.log）。
  前两轮发现测试字段误取/旧 HTTP executor 不适用于 Messages，均在测试层迁移，
  没有因此新增生产解析器或改变供应商协议。
- `pnpm test:harness-models`：20 项通过；本轮无前端源码/DTO 改动，未重跑完整前端构建。
- `cargo fmt --all -- --check` 通过。
- `cargo clippy --workspace --all-targets --keep-going --offline --target x86_64-pc-windows-msvc -j 1 -- -D warnings`
  通过（3 分 47 秒）。不是 all-features；依赖及 manifest 的既有 warning 仍打印。
- `cargo test --workspace --lib --no-fail-fast --offline --target x86_64-pc-windows-msvc -j 1`
  首轮完成 35 个 crate：4567 通过、81 失败、64 原忽略，无未结束目标。
  模型 269、运行时 525、持久化 261 均通过；AppCore 1741 通过、76 失败、52 原忽略；
  Builtins 383/3/3，Session 26/1/0，SSH 59/1/0。没有把后续专项通过从这些数字中扣减。
- 81 项失败的直接证据：36 项明确缺 SDK runtime，6 项要求未声明思考档位，3 项创建
  符号链接报 Windows 1314；其余 36 项待逐项归因，不把它们全称作“既有问题”。
  已核实 Session 单项为 database is locked，SSH 单项为真实 shell 状态失败。
  Hook/Summary fixture 仍只实现旧 EventSink，部分样本还在成功终态之后再注入等待或错误；
  P6 必须迁移为 SDK 请求/响应体真实生命周期，不能恢复旧 parser 来满足它们。
  原始断言和分类在 workspace-lib.log、workspace-failure-evidence.json，未改权限掩盖失败。
- 最后追加的 doctor/设置/会话/系统上下文过滤回归：29 项通过、1 项原忽略
  （policy-lib-final.log）；同一最终构建中的 model_runtime 路由专项 1 项通过。
  先前 doctor 单独 8 项也通过；这些有重叠，不重复累计宣称独立覆盖数。
- 最终严格 workspace Clippy 再次通过（clippy-delivery.log，8 分 36 秒含等待），
  最后一次整仓格式检查通过（fmt-last.exit=0）。没有因已有依赖 warning 修改 SDK。
  完整 integration/doctest、真实三协议付费 API 和新桌面实机交互属于 P6，不能把
  这些专项或库测试算作整个系统验收完成。

本轮仅提交上述相关文件；Cargo.lock、GPUI、MCP、SSH、画布及其他预先存在的 WIP
不纳入提交。run_assembler/system_context 只暂存删除家族提示词的相关 hunks，原有
未提交格式改动继续留在工作区。
