# 数据库美元定价与人民币账务退役

## 行为与数据边界

按用户确认，本次升级删除旧人民币金额、价格快照和预算，仅保留账单归属、时间及 Token 记录。不做汇率换算，不把人民币数字改标为美元，也不根据新价格重算旧记录。旧会话文件中的人民币字段只作历史兼容读取，投影忽略该金额；不重写用户的压缩会话日志。

`model_usd_prices` 是运行时唯一价格来源，单位为美元／百万 Token。V28 建表并迁移旧账务，V29 在首次安装或已有版本升级时初始化官方价格。正常重启、登录、模型发现不会重新种入或覆盖数据库价格。SQL 中的默认数据仅用于初始化，代码不再包含运行时备用价格表。

这是复用现有 SQLite 迁移、CostStore 和 RunStore 的本地设计：价格按精确模型 ID 与输入 Token 区间保存，附官方来源、核对日期和适用范围；保留原有 provider 前缀规范化，不猜测相似模型别名。非法或重叠价格区间会报错，未知模型保留 Token 并标为未定价。

新请求查表并将美元金额、输入／输出／缓存费率、来源写入既有 costs 账本；费用与请求归属凭证仍在同一事务内提交。实时通知、会话回放、日统计和预算读取同一笔已入账金额。更新价格只影响之后的请求，重复凭证不会重复入账。未定价或迁移后的 Token-only 历史不因以后补价而恢复金额。

预算使用 USD、版本 2；旧预算在 V28 清除，新预算需重新设置。请求级预算校验保持既有的未定价拒绝继续付费请求语义。新 RunCostRecorded／请求账务凭证写版本 2，旧版本保留归属兼容，绝不将旧 cost_yuan 当作 cost_usd。

数据库升级后，旧版仍查询 cost_yuan 的宿主不兼容新账本；Tauri 与 GPUI 的 CostService 装配已经同步更新。本轮没有继续迁移 GPUI 页面。

V28 使用项目实际绑定的 SQLite 3.45 的 DROP COLUMN 删除旧金额，保留原账本 ID、索引、外键和审计时间；重新注册账本审计触发器，并为新价格表安装同一套审计时间规则。迁移失败回滚金额、预算、凭证和 schema version。搜索索引重建降低 user_version 时跳过已完成的账本币种转换，防止抹去新美元账单和预算。

## 官方初始化数据范围

核对日期：2026-11-30。默认数据是官方公开标准价格快照，不是实时抓取或供应商账单同步。每条数据的 `source_url`、`verified_at`、`rate_scope` 可在数据库审查。

- [OpenAI 官方价格](https://developers.openai.com/api/docs/pricing)：标准推理，按官方短／长输入上下文档位保存；缓存长 TTL 费率单独保存，不与 Anthropic 1h 名称混用。
- [Anthropic 官方价格](https://platform.claude.com/docs/en/about-claude/pricing)：基础输入、输出、缓存命中、5m／1h 缓存写入；按官方模型档位计算，缓存写入从普通输入中扣除后分别计费。
- [DeepSeek 官方价格](https://api-docs.deepseek.com/quick_start/pricing)：官方峰时参考价格；本次没有实现非峰时与中国法定节假日优惠计算，数据库范围字段明确注明，不冒充优惠后的实际账单。
- [Kimi 官方价格](https://platform.kimi.ai/docs/pricing/chat)、[GLM 官方价格](https://docs.z.ai/guides/overview/pricing)、[xAI 官方模型价格](https://docs.x.ai/developers/models)：只纳入能够确认的公开美元模型及输入档位。

不包含 Batch/Flex/Fast、地区附加费、工具收费、转售商价格或账户专属优惠。Qwen 官方按区域和模式分档，当前定价入口没有区域上下文，因此不为无区域模型 ID 猜价格。OpenAI 的缓存写入价格保存在表中，当前运行时只对已支持且明确报告的缓存写入计数收费，不根据保留时间或内容自行推断写入 Token。

供应商余额接口仍尊重供应商返回的真实单位（包括 CNY），它不属于本地价格表、费用记账或预算，不能把账户人民币余额伪装成美元。

## 验证

测试只使用临时数据库，没有打开或迁移用户生产数据库。

- `cargo fmt --all -- --check`、前端 TypeScript 检查通过。
- 前端费用、实时／重载一致性、金额格式检查共 19 项通过；Vite 生产构建通过。
- Tauri 后端 `cargo check --offline -j 1` 通过。
- 数据库模型价格测试 3 项、人民币升级／回滚测试 2 项、核心事件序列化／兼容测试 12 项通过。
- `cargo test -p deepagent-app-core --test cost_service_contract --test usd_accounting_e2e --offline -j 1 -- --test-threads=1`：23 项费用契约与 66 项真实 ChatService 链路回归全部通过，包括首次登录／刷新、跨服务及真实子进程重启、缓存写入、改价后的快照保留、预算、重试、工具续调、Hook、标题、失败／取消请求及回放。
- 原完整 `kernel_v2_e2e` 编译遇到 LLVM 内存不足，因此将原有费用用例复用于较小的 `usd_accounting_e2e` 入口；Responses 帧辅助函数移至共享测试夹具，不复制测试业务或删减断言。
- 持久化全量测试 239 项中 234 项通过，5 项 H229 搜索修复用例失败；另取未修改的 HEAD 中 core／persistence 源码在临时目录验证，同样 5 项失败。未为本轮费用需求修改搜索逻辑。
- 完整 `pnpm build` 已执行，停在原有插件清单断言（9 个实际插件／预期 10 个）；没有修改该断言，单独执行 TypeScript 和 Vite 验证了本轮前端产物。
- 应用核心的全目标检查和单元测试被原有 `subagent_runner/subagent_resume_tests.rs:449` 的 `TrackedSubagent` 初始化缺少 `view` 字段阻挡。费用模块采用仓库已有的独立生产模块契约测试方式验证，不复制业务实现。
- 补跑 `cargo check --workspace --tests --offline -j 1`，同样停在上述既有 `TrackedSubagent.view` 缺失错误；全工作区测试未通过，未宣称全量验证完成。没有运行桌面端人工验收或 GPUI 构建。
