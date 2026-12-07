# P5 第二批：显式模型能力与规则清理

接续 `2026-12-07-sdk-protocol-p5-management.md`，基线 `e7cb5b0c`。
范围是 Harness 主循环及其共享模型能力解析；画布独立模型管理不在范围内。

## 行为与删除

- 删除 discovery 的模型名分词/家族检测、capability 的容量和模态快照匹配。
  目录元数据逐字段保留；缺席时只使用与身份无关的本地预算值 128000/32000，
  标记 ConservativeFallback。预算不是对供应商容量或图片能力的声明。
  历史 BundledOfficialSnapshot 枚举仍可反序列化，生产解析不再生成这个来源。
- 删除 thinking 的域名和模型名规则、内置档位表、自动 Off、Medium→High 等别名
  注入，以及缺声明时的自动 High。档位、格式、默认值来自已保存声明或目录 effort。
  `reasoning_efforts` 显式覆盖目录；没有指定默认值时不擅自选择一个档位。
  目录明确的 Low 默认值保留；用户请求未声明档位时，在发送 HTTP 前返回错误。
- 保留既有显式别名和老版 thinking_levels 的读取兼容。Budget 是用户明确选定的
  本地档位到 token budget 投影，不再由模型名触发；SDK 仍验证协议可表达的取值。
- 删除 AppCore 的 model_calibration 整个模块及组装参数，不再按 DeepSeek/GLM/MiMo
  名字注入家族专属提示词。系统基础规则、输出样式、用户自定义指令保持原入口。
- 删除 `/doctor` 固定连接 api.deepseek.com:443 的重复 TCP 探测。所选供应商的 SDK
  模型目录验证已经检查真实 HTTP/认证/连通性，不能再用另一个主机或绕开 HTTP 代理的
  TCP 结果判定它。对应错误夹具同步迁移 SDK HTTP；没有新增网络诊断链路。
- 余额 Official 适配器使用配置的同源 `/user/balance` 账户端点，对所有主机一致。
  移除只有 api.deepseek.com 会丢弃推理路径的分支；清除查询和 fragment。
  这是显式余额适配器的本地端点约定，不影响三协议推理 URL，也不跨站发送凭据。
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

新增 `explicit_capability_policy.rs` 红测先复现三处：缺声明自动 High、按名字给大容量、
目录 Low 被 High 覆盖。初次 0/3，删除推断后 3/3。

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
