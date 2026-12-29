# DAS-Skydive 项目技术实现方案

## 文档定位

本文面向 DeepAgent Studio 的 Windows 优先实现，目标是把 Skydive 类的连续音视频交互、流式动作、用户随时接管和本地安全执行能力接入现有 Harness。

本文不实现 OpenAI 的私有 Skydive 协议，也不把公开的第三方逆向结论当作 OpenAI 的正式契约。DAS-Skydive 使用公开的实时模型接口和 DeepAgent Studio 自有的执行、审批、持久化边界。

## 一 研究结论

### 1. OpenAI 官方已经确认的能力

- Skydive 把过去的“截图、等待模型、执行、再次截图”循环改成持续桌面视频流。
- 语音以音频 token 流直接进入模型，模型可以在用户还没有说完时开始执行。
- 官方公开的速度对比是同一模型在默认档约快 17 倍，最快档约快 26 倍。OSWorld 2.1 的任务耗时约从 11 分钟降到 2 分钟，准确率接近原有电脑操作能力。
- 官方描述的安全设计包含实时监控和动作前拦截。用户输入优先于智能体输入，用户可以随时移动鼠标或停止任务，发送消息和永久删除文件等操作需要用户检查。

来源见 [OpenAI 认识 Skydive](https://openai.com/zh-Hans-CN/index/meet-skydive/)、[GPT-6.1 Terra 系统卡附录](https://deploymentsafety.openai.com/gpt-6-1-terra/introducing-skydive) 和 [Skydive 使用说明](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows)。

### 2. OpenSkydive 可复用的工程模式

本地参考项目 `借鉴/OpenSkydive` 的架构和源码表明，稳定的产品形态由以下部分组成。

- MCP 客户端通过 HTTP 或 stdio 进入本地服务。
- HUD 通过任务、改向、停止和 SSE 事件与服务通信。
- 服务层维护按应用分道和全局前台通道。
- Agent 负责规划，Engine 负责计划执行和本地等待，Executor 负责截图与输入，Vision 负责目标定位。
- 后台模式只向目标应用发送输入，不移动用户鼠标，也不切换用户前台应用。
- 原生执行器通过辅助功能树、单窗口捕获、目标进程输入和本地 socket 组合出受控的后台操作。
- 多个 agent 共用同一调度器。同一应用上的输入动作需要排队，跨应用任务可以并行。

公开架构说明见 [OpenSkydive 中文 README](https://github.com/Mars-CRM-Agent/OpenSkydive/blob/main/README.zh-CN.md) 和 [原生执行器契约](https://github.com/Mars-CRM-Agent/OpenSkydive/blob/main/docs/native-executor.md)。

### 3. 第三方分析中有价值但未被官方确认的结论

WaytoAGI、人人都是产品经理和 Valen Team 的分析共同指向持续视频、持续音频、增量动作、动作来源帧时间戳和指令修订版本。这些内容适合作为实现假设和测试目标，不能直接当作 OpenAI 内部接口定义。

- 视频和音频应独立调度，并使用同一主机时钟对齐。
- 高采样率不等于模型必须消费每一帧，系统应根据队列压力和场景变化自适应抽帧。
- 动作需要绑定来源帧时间戳、显示状态代数和当前指令修订版本。
- 用户改向时，应取消尚未执行的动作，已经执行的不可假设可以回滚。
- 快速路径负责尽快产生动作，慢速路径负责验证任务是否真的完成。

参考 [WaytoAGI 架构分析](https://www.waytoagi.com/kb/columns/openai-skydive-2)、[人人都是产品经理拆解](https://www.woshipm.com/ai/6514646.html) 和 [Valen Team 全双工分析](https://valen-team.github.io/zh-Hans/blog/open-skydive-duplex/)。

## 二 当前 DeepAgent Studio 基线

当前代码已经具备 DAS-Skydive 所需的大部分安全和运行时基础。

| 现有能力 | 代码位置 | 对 DAS-Skydive 的复用方式 |
| --- | --- | --- |
| 电脑控制服务、授权、撤销和状态 | `crates/deepagent-app-core/src/platform/computer_control/` | 作为唯一的输入执行和权限所有者 |
| Windows CUA Driver 资源及哈希校验 | `computer_control/resource.rs` 与插件资源声明 | 继续复用资源管理，增设实时捕获能力时沿用完整性校验 |
| 每次运行的租约、取消和紧急停止 | `computer_control/execution.rs`、`native/emergency.rs` | 作为实时会话的执行租约和停止兜底 |
| PCM 监听 | `services/recording_service.rs` | 复用音频设备和 chunk listener，增加内存环形缓冲 |
| 离线语音服务 | `services/speech_service.rs` | 作为无实时模型时的本地转写和降级通道 |
| 模型协议分派 | `crates/deepagent-models` | 新增公开实时协议适配，不改变 Responses、Messages 和 Chat Completions |
| 运行时事件和持久化 | `deepagent-runtime`、`deepagent-persistence` | 持久化会话、动作收据和安全事件，不保存原始音视频 |
| 输入租约 | `deepagent-runtime/src/input.rs` | 复用会话排队语义，另加桌面输入仲裁，保证用户输入优先 |
| Tauri AppState 和命令层 | `apps/desktop/src-tauri/src/lib.rs` | 只增加薄命令和事件转发，不在 Tauri 命令中实现 agent 逻辑 |

当前电脑控制服务的驱动适配主要面向一次工具调用和单次观察。DAS-Skydive 需要新增流式捕获、动作来源帧校验和实时会话状态机，不能简单地把普通 `computer_control` 工具调用放进一个无限循环。

## 三 目标架构

```text
React Skydive HUD / 浮动命令栏
        │ Tauri invoke + event
        ▼
apps/desktop/src-tauri/src/skydive.rs
        │
        ▼
deepagent-app-core::skydive::DasSkydiveService
        ├── SessionSupervisor        会话生命周期与并发限制
        ├── FrameAudioMux             音视频时间戳、采样、背压和脱敏
        ├── RealtimeProvider          WebSocket/WebRTC/本地模型适配器
        ├── ActionGate                帧代数、指令版本、风险和权限校验
        ├── DesktopInputArbiter       用户接管、紧急停止和输入租约
        ├── AppLaneScheduler          按窗口分道和全局前台锁
        └── RuntimeProjection         RuntimeEvent、RunStore、SSE/Tauri 投影
                │
                ▼
ComputerControlService / DriverBackend / 受控原生 helper
```

### 目标边界

- `DasSkydiveService` 负责实时会话编排，不拥有独立的密钥、审批库或运行事件库。
- `ComputerControlService` 仍是唯一的桌面输入和授权所有者。
- `RealtimeProvider` 只负责媒体发送、动作接收和模型会话状态，不直接访问 Windows 输入 API。
- `ActionGate` 是所有动作到达执行器之前的最后一道同步检查。
- UI 只显示实时状态和请求用户确认，不能绕过 AppCore 调用原生输入。

## 四 模块和文件规划

### 1. 新增 `deepagent-realtime`

建议新增 `crates/deepagent-realtime/`，隔离实时媒体协议和会话数据结构。

```text
src/
  lib.rs
  clock.rs              主机时间和 NTP 风格时间戳
  envelope.rs           Frame、Audio、Action、Control 信封
  transport.rs          RealtimeTransport trait
  websocket.rs          公开 WebSocket 实现
  webrtc.rs             后续 WebRTC 实现
  provider.rs           RealtimeComputerProvider trait
  backpressure.rs       有界队列和丢帧策略
  telemetry.rs          延迟阶段和安全计数
```

初期不引入私有 Skydive 端点。第一版实现公开 WebSocket 或官方实时 API 能支持的媒体输入，后续再添加经过审计的 WebRTC 传输。

### 2. AppCore 实时服务

建议新增 `crates/deepagent-app-core/src/platform/skydive/`。

```text
mod.rs
service.rs             DasSkydiveService
session.rs             SkydiveSession 与状态机
arbiter.rs             用户输入优先级和桌面租约
scheduler.rs           app/window lane 和前台全局锁
frame_audio.rs         捕获、采样、时间戳和背压
action_gate.rs         来源帧、display_generation、steering_revision 校验
approval.rs            复用 ApprovalGate 的高风险动作映射
projection.rs          RuntimeEvent 和 HarnessEvent 投影
redaction.rs           密码窗口、secure field 和敏感区域遮罩
tests.rs               纯逻辑和 fake provider 测试
```

### 3. Tauri 和前端

- `apps/desktop/src-tauri/src/skydive.rs` 提供 `skydive_start`、`skydive_steer`、`skydive_stop`、`skydive_status`、`skydive_approve` 和 `skydive_takeover`。
- `apps/desktop/src-tauri/src/lib.rs` 只负责构造服务、注入 AppState、注册命令和转发事件。
- `apps/desktop/src/skydive/` 提供浮动命令栏、语音状态、动作时间线、审批卡片、接管提示和调试指标。
- UI 视觉和交互按当前 `docs/design/DESIGN.md` 与 Figma 规范实现，方案不新增独立设计系统。

## 五 核心数据契约

### 1. 会话请求

```rust
pub struct SkydiveStartRequest {
    pub thread_id: String,
    pub workspace: PathBuf,
    pub target: WindowScope,
    pub provider: String,
    pub model: String,
    pub input_mode: SkydiveInputMode,
    pub speed: SkydiveSpeed,
    pub allowed_apps: Vec<AppIdentity>,
    pub capture_policy: CapturePolicy,
}
```

`WindowScope` 必须包含经过授权的 PID、window id、可执行文件哈希和窗口边界。不能只接受模型返回的应用名称。

### 2. 帧和音频信封

```rust
pub struct FrameEnvelope {
    pub session_id: String,
    pub sequence: u64,
    pub captured_at_ms: u64,
    pub display_generation: u64,
    pub window_id: u64,
    pub width: u32,
    pub height: u32,
    pub codec: FrameCodec,
    pub keyframe: bool,
    pub payload: Bytes,
}

pub struct AudioEnvelope {
    pub session_id: String,
    pub sequence: u64,
    pub captured_at_ms: u64,
    pub sample_rate: u32,
    pub channels: u8,
    pub payload: Bytes,
}
```

媒体 payload 只在内存和传输缓冲中存在，禁止进入 `run_events`、普通日志和错误消息。

### 3. 动作信封

```rust
pub struct ActionEnvelope {
    pub action_id: String,
    pub source_frame_at_ms: u64,
    pub display_generation: u64,
    pub steering_revision: u64,
    pub target: WindowScope,
    pub action: DesktopAction,
    pub risk: ActionRisk,
    pub confidence: Option<f32>,
}
```

执行前必须通过以下检查。

1. 会话仍处于 `Executing` 或允许执行的审批状态。
2. `steering_revision` 等于当前版本。
3. 来源帧没有超过本地设计的时效阈值，初始建议为 350 ms，必须通过真实机器数据调参。
4. `display_generation`、PID、window id 和窗口边界仍匹配。
5. 人类输入仲裁器没有处于接管状态。
6. 动作风险已经通过自动策略或用户审批。
7. 目标应用和可执行文件仍在授权范围内。

## 六 全双工运行流程

### 1. 状态机

```text
Idle
  → Preparing
  → Streaming
  → Executing
  → WaitingApproval
  → Steered
  → Stopping
  → Completed | Failed | Cancelled
```

### 2. 启动

1. UI 提交窗口范围、模型、输入方式和安全策略。
2. AppCore 检查插件启用状态、电脑授权、驱动完整性、窗口身份和音频设备。
3. 创建一个可恢复的 RunStore 运行记录，但不创建媒体文件。
4. 获取桌面输入租约，启动事件投影和实时 provider。
5. 先发送系统能力、窗口范围、快捷键和安全限制，再开始媒体流。

### 3. 流式输入

- 音频从现有 `RecordingService` 的 chunk listener 进入有界内存队列。初期使用 10 到 20 ms PCM 块和本地 VAD。
- 窗口捕获优先使用目标窗口，暂不把整块桌面作为默认数据源。
- MVP 使用 2 到 5 fps 的自适应 JPEG/WebP 帧。窗口变化、动作后和模型请求关键帧时提高采样率。
- 后续 native helper 增加 H.264 硬件编码和 10 到 15 fps 档位。30 fps 只作为压力测试配置，不作为首发承诺。
- 队列背压时丢弃中间帧，保留最新帧和最近关键帧。音频不静默丢弃，必须记录丢包计数并让会话进入降级状态。

### 4. 流式输出和执行

1. Provider 返回增量动作或完整动作信封。
2. `ActionGate` 绑定来源帧和指令修订版本。
3. 风险动作先进入 `WaitingApproval`，低风险动作进入应用分道队列。
4. 执行器通过现有 `ComputerControlService` 发送点击、键盘、文本、滚轮或拖拽。
5. 每个动作产生开始、完成、失败或取消收据，并附带延迟阶段。
6. 动作后的新帧继续回到 provider，慢速验证器判断目标状态是否满足。

### 5. 改向和停止

- 用户说话、输入文字、移动鼠标、点击或按下停止快捷键时，`DesktopInputArbiter` 立即阻止尚未派发的动作。
- 改向操作递增 `steering_revision`，清除待执行动作和音频尾部，但不伪造已经发生的回滚。
- 停止操作取消 provider、释放键鼠按压状态、释放桌面租约并写入唯一终态。
- 原生 helper 无响应时，沿用现有紧急停止通道，随后标记驱动需要重新健康检查。

## 七 调度和并发

现有电脑控制服务有一个主机级串行锁，适合普通工具调用，无法直接表达 Skydive 的多应用并发。DAS-Skydive 增加独立的 `AppLaneScheduler`，同时保留现有路径。

| 场景 | 调度规则 |
| --- | --- |
| 同一窗口的点击、键盘、文本和拖拽 | 独占窗口 lane |
| 同一窗口的只读观察和帧捕获 | 可并行，但捕获使用同一个 display_generation |
| 不同窗口的后台操作 | 可以并行 |
| 任何前台操作和真实鼠标绘制 | 全局前台锁，一次只允许一个 |
| 用户输入 | 最高优先级，抢占待执行 agent 动作 |
| Stop、Esc 双击和紧急停止 | 无条件抢占 |

调度器不替代 `InputLeaseRegistry`。前者管理桌面资源，后者管理会话输入排队。两者通过 `RunId` 和 `SessionId` 关联。

## 八 模型和传输策略

### Provider 接口

```rust
#[async_trait]
pub trait RealtimeComputerProvider: Send + Sync {
    async fn open(&self, context: SessionContext) -> Result<ProviderSession>;
    async fn send_audio(&self, session: &mut ProviderSession, audio: AudioEnvelope) -> Result<()>;
    async fn send_video(&self, session: &mut ProviderSession, frame: FrameEnvelope) -> Result<()>;
    async fn send_steering(&self, session: &mut ProviderSession, input: SteeringInput) -> Result<()>;
    async fn recv(&self, session: &mut ProviderSession) -> Result<ProviderEvent>;
    async fn interrupt(&self, session: &mut ProviderSession) -> Result<()>;
    async fn close(&self, session: ProviderSession) -> Result<()>;
}
```

### 首发适配器

1. OpenAI Realtime 或兼容 WebSocket provider，使用公开文档中的音频、图像和事件协议。
2. 本地 fake provider，用于离线测试和安全回归。
3. 现有普通模型的降级适配器。它使用短窗口截图和转写文本，保持可用性但不宣称全双工。

### 后续适配器

- Gemini Live 或其他公开实时 API。
- 本地音视频模型或本地视觉决策器。
- WebRTC transport。只有在依赖、许可证、出口安全和运行时支持完成审计后进入正式包。

OpenAI 的私有 `/realtime/sd` 端点、闭源 action 编码和逆向得到的内部字段不进入产品契约。这样可以避免服务端变更导致不可维护，也避免把用户凭据和屏幕数据交给未声明的路径。

## 九 安全和隐私

### 必须复用的安全边界

- 电脑权限继续走 `ComputerControlService` 的 grant、插件开关、文件哈希和撤销逻辑。
- 密码管理器、终端、远程控制和高风险应用默认禁止输入。
- secure field 和密码窗口在发送前遮罩，无法可靠遮罩时拒绝发送帧。
- 服务只监听 loopback，外部调用需要明确的 bearer token 和来源校验。
- 日志只保存动作类型、目标摘要、时间和结果，不保存原始屏幕、音频、密码和完整文本。
- 发送消息、删除文件、购买、付款、授权变更和外部网络提交必须进入审批。
- 用户输入优先于模型输入。接管时清除待发送动作并释放按住的键。

### 数据保留策略

| 数据 | 默认行为 | 可配置范围 |
| --- | --- | --- |
| 原始视频帧 | 只存在内存 | 明确的本地调试开关，自动过期 |
| 原始音频 | 只存在内存 | 明确的本地诊断开关，不得默认开启 |
| 动作收据 | 持久化 | 只保留脱敏摘要和延迟 |
| 安全事件 | 持久化 | 保留审批、拒绝、接管和停止原因 |
| provider 错误 | 脱敏后保留 | 去除 token、媒体内容和敏感字段 |

## 十 运行时事件和持久化

建议在 `deepagent-harness-protocol` 增加稳定的 `skydive.*` 事件，底层继续由 `RuntimeEvent` 和 `RunStore` 投影。

```text
skydive.session.started
skydive.session.ready
skydive.frame.stats
skydive.action.proposed
skydive.action.started
skydive.action.completed
skydive.action.failed
skydive.action.cancelled
skydive.approval.requested
skydive.user.interrupted
skydive.user.steered
skydive.session.completed
skydive.session.failed
```

持久化最少包含 `session_id`、`run_id`、`action_id`、`source_frame_at_ms`、`steering_revision`、`display_generation`、风险级别、审批结果、执行结果和延迟阶段。原始媒体和完整模型输入不进入事件表。

重连时先从 `RunStore.events_after` 重放事件，再订阅实时事件。终态只写一次，动作收据使用 `action_id` 幂等去重。

## 十一 分阶段交付

### P0 契约和安全基线

- 新增 `deepagent-realtime` 的 envelope、provider trait 和 fake provider。
- 定义 `skydive.*` 事件、运行记录和状态机。
- 完成风险矩阵、媒体保留策略、窗口身份和审批映射。
- 不连接真实模型，不发送真实输入。

### P1 单窗口文字模式

- 使用现有窗口捕获和电脑控制驱动。
- 采用 2 到 5 fps 自适应帧和公开 WebSocket provider。
- 支持点击、键盘、文本和滚轮。
- 先完成来源帧校验、指令修订、用户接管和动作收据。

### P2 推送说话和可中断动作

- 接入 `RecordingService` 的 PCM chunk listener。
- 增加本地 VAD、push-to-talk、语音静音和实时转写显示。
- 支持说话期间执行已经稳定的前置动作，后续动作保留在可修订队列。
- 完成发送、删除和外部提交的审批暂停。

### P3 原生低延迟媒体路径

- 在受控 native helper 中增加窗口捕获流、时间戳、H.264 编码和健康检查。
- 增加音视频队列指标和自适应帧率。
- 只在真实机器数据证明收益后启用硬件编码和更高帧率。

### P4 多应用调度和 provider 扩展

- 引入 `AppLaneScheduler` 和全局前台锁。
- 支持跨应用后台任务、窗口切换和重新绑定。
- 添加第二个公开实时 provider 和本地 provider。
- 完成 provider 失败切换和恢复。

### P5 发布验收

- Windows 10 19041+ 和 Windows 11 构建、签名、升级和卸载验证。
- 通过安全、权限、恢复、重连、数据保留和高风险动作验收。
- 用固定任务集测量延迟、成功率、误点击率和用户接管时间。
- 更新 `docs/design/DESIGN.md`、用户手册和隐私说明。

## 十二 测试和验收指标

### 单元和契约测试

- 同一 `steering_revision` 的动作可以执行，旧版本动作必定取消。
- 来源帧过期、窗口移动、PID 变化和 display_generation 变化必定拒绝动作。
- 队列背压只丢中间帧，不静默丢音频，并能发出降级事件。
- 用户接管会清空待执行动作并释放所有按键。
- 高风险动作在自动审批关闭时只能产生一个审批请求。
- 动作收据幂等，重复事件不会重复执行。
- 任何错误、日志和事件都不包含媒体 payload、密钥或安全字段内容。

### 集成和桌面验收

- fake provider 驱动计算器和记事本完成确定性动作。
- 真实 Windows 桌面使用隔离数据目录运行。覆盖窗口捕获、遮挡、最小化、焦点变化、锁屏、驱动退出和重新启动。
- 在用户输入、鼠标移动、停止快捷键和语音改向时验证动作不会越权继续。
- 通过现有 Tauri 事件订阅和 `start_chat_v2` 并行验证，确保普通聊天路径不被实时会话改变。

### 性能指标

首发只承诺可测量指标，不把 OpenAI 的 17 倍或 26 倍直接当作本地目标。

| 指标 | P1 目标 | P3 目标 |
| --- | --- | --- |
| 帧捕获到发送 P95 | 小于 150 ms | 小于 80 ms |
| provider 首个动作 P50 | 小于 1.5 s | 小于 800 ms |
| 动作到目标窗口 P95 | 小于 250 ms | 小于 120 ms |
| 用户 Stop 到输入停止 P95 | 小于 150 ms | 小于 100 ms |
| 过期或错版本动作误执行 | 0 | 0 |
| 原始媒体写入持久化目录 | 0 | 0 |

这些数值是本地设计的验收起点，必须在目标机器、目标网络和具体 provider 上重新测量。

## 十三 主要风险和取舍

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| 模型不支持真正的增量音视频输入 | 无法获得 Skydive 级别体验 | 先做普通模型降级适配，实时 provider 通过 trait 隔离 |
| 视频带宽和费用过高 | 延迟、成本和隐私压力上升 | 目标窗口、变化触发抽帧、有界队列和本地模型选项 |
| 坐标来自旧帧 | 误点击和误输入 | 来源帧时间戳、显示代数、窗口身份和执行前二次观察 |
| 用户和 agent 同时输入 | 输入串线 | `DesktopInputArbiter` 以用户输入和 Stop 为最高优先级 |
| 高风险动作不可逆 | 数据和资金损失 | 风险分类、审批、短暂暂停和完整收据 |
| 原生 helper 崩溃 | 会话卡死或键位残留 | 健康探测、释放按键、紧急停止、重新绑定和失败终态 |
| 直接复刻私有协议 | 兼容性和合规风险 | 仅使用公开接口，私有端点不进入产品契约 |
| 追求高帧率过早 | 工期和复杂度失控 | 先完成 P1、P2，再用数据决定 P3 |

## 十四 推荐决策

DAS-Skydive 应采用“现有 Harness 安全执行层 + 新增实时会话层”的路线。

第一版只做 Windows 单窗口、目标窗口后台操作、文字和 push-to-talk、公开实时 provider、可中断动作和审批闭环。不要从一开始做整桌面 30 fps、私有协议兼容、多平台原生捕获和不可逆动作自动化。

这样可以最大化复用当前 `ComputerControlService`、`RecordingService`、`RuntimeEngine`、`RuntimeEvent`、`RunStore` 和 Tauri 事件链路，同时把最难的模型实时能力封装在 provider 边界内。等 P1 和 P2 的延迟、误动作、接管和隐私指标稳定后，再投入原生 H.264/WebRTC 和多应用并发。

