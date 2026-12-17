# DeepAgent 飞书反馈服务部署指南

把本目录上传到服务器，使用 Node.js 24.12+ 或 Docker Compose 启动一个实例。桌面端只连接自己的 HTTPS 地址。飞书负责表格、附件和私聊工作流。发布包不含任何实际凭证。

## 诊断附件 v3（本地设计）

上传加速更新兼容现有客户端、表格和收据库。先更新服务，再更新桌面端。新桌面端对长度达到 32,768 个 UTF-16 代码单元的已授权诊断尝试 gzip 压缩，只有压缩后更小时才使用 `snapshot_gzip` 文件字段。旧服务拒绝该字段并返回 `invalid` 时，客户端使用原提交编号与原始 `snapshot` 再发送一次。超时和上传失败不会触发自动重发。服务端解压后仍按原始预览校验、去重和打包，飞书附件格式不变。

先升级反馈服务，再发布桌面端。接口仍是 `/api/v1/feedback`。新服务接受 `schema_version` 1、2 和 3。旧版附件仍为 JSON，v3 通过严格校验后由服务端使用 fflate 生成 ZIP，沿用原飞书附件列。旧服务会拒收 v3。Docker 升级在原项目目录保留原 `.env`、项目名与 `receipts` 卷，执行 `docker compose up -d --build`。Node 部署需重新执行 `npm ci --omit=dev --no-audit --no-fund`。生产包不包含本地联调脚本。

先看 `summary.json` 中的轮次、模型、异常、缺失项、工具、Skill 和阶段耗时，再以 `run` 和 `index` 定位 `runtime.jsonl`。`number` 是界面轮次，`run` 是本包内的编号，`call` 在同一轮内关联工具和审批。`source` 区分本地运行日志、持久化事件、工具执行和审批记录，同一操作可能有多个来源，不能直接累加。原始事件序号保存在 `sequence`。时间线内 `at_ms` 为绝对时间，`ms` 为相对时间。

`environment.json` 记录系统和运行配置，`operations.jsonl` 记录已关联操作，`model-requests.jsonl` 和 `model-responses.jsonl` 保留消息结构、请求参数、流事件及响应，`tools.jsonl` 包含工具、Skill、MCP 与结果结构，`permissions.jsonl` 列出权限、审批和沙箱记录，`errors.jsonl` 列出异常、分类原因及可用的前端堆栈行列号。某类事件未发生时对应 JSONL 可以为空。用户选中的技能和模型实际调用分别以 `select_skill` 和 `tool_started` 记录。

桌面主窗口将页面切换、控件类别、发送、追问、停止和前端异常写入现有 `runtime_logs`。只有能关联到所选会话和轮次的操作才进入附件。独立页面操作留在本机。`ui_action` 表示界面观察到的操作，判断执行结果还要看后端事件。默认不上传，用户在问题反馈中确认范围并授权后，服务才接收与预览内容相同的 JSON。

排查时按每轮的 `ms` 阅读时间线，用 `step` 和 `attempt` 区分工具循环与重试。先看 `run_*` 终态，再检查最近的 `responses_attempt_receipt`。

- `stage` 区分尚未收到响应头、HTTP 错误、等待输出、流传输中和已组装响应。核对 `http_status`、`error`、首字节和首个可见片段耗时、最大流间隔和重试记录。`retryable` 是错误分类的属性，是否实际重试看下一次尝试。
- `request` 和 `response` 来自逻辑请求和组装结果。`wire` 从 SDK 编码后的请求读取结构，保留消息项、工具名及可用参数。`received=false` 表示未组装出完整响应，可能已收到部分字节。旧轮次未采集的结构无法追补，检查 `missing` 和 `partial`。
- 对话正文、图片、推理正文、工具原始参数和输出、原始异常文本、密钥、本机路径与原始会话 ID 不进入附件。模型、工具及技能标识可见，授权前应检查预览。V3 不再截取末尾 8 个输入输出项或 120 条事件。超出诊断大小限制时需缩小范围。

## 本地联调（无飞书凭证）

本地使用独立的 `compose.local.yaml`，在本目录运行。首次构建需能下载 Node、Nginx 镜像及 npm 依赖。测试服务使用单独的数据卷和隔离网络，飞书响应由容器内的测试模块模拟。只向本机发布 `127.0.0.1:18787`，不读取正式服务的飞书配置，不发送真实通知。

```sh
docker compose -f compose.local.yaml up -d --build --wait
docker compose -f compose.local.yaml ps
curl -i http://127.0.0.1:18787/healthz
```

检查响应中包含 `X-Feedback-Mode: local-simulation`。在桌面端仓库 `apps/desktop/.env.development.local` 中设置 `VITE_FEEDBACK_URL=http://127.0.0.1:18787/api/v1/feedback`。保留其他配置，重启开发模式。如果使用其他 Vite 端口，在 `tests/local.ts` 中同步测试来源。桌面端按钮显示「模拟发送」，成功回执会标明未发送至飞书。该选项仅用于本机开发，正式构建仍默认使用公网 HTTPS 地址。

可在本机 Node.js 环境执行以下测试。脚本固定只连接上述本机地址，使用虚构内容。`--restart` 会重启测试反馈容器，验证相同提交在重启前后只生成一条记录。其他人正在测试时可去掉该参数。日志只显示模拟编号、附件数量、诊断轮数与校验值。停止本地联调时使用下方最后一条命令，保留数据卷。若要恢复原开发行为，从开发配置中移除本次添加的变量并重启 Vite。

```sh
node tests/local-smoke.mjs --restart
docker compose -f compose.local.yaml logs --tail 20 feedback
docker compose -f compose.local.yaml down
```

本地的 `tests/` 通过只读挂载提供，不打入生产镜像。本地和正式 Compose 文件各自独立使用。以下章节仅供正式部署时使用。

## 1. 准备配置

先在飞书开发者后台重置此前分享过的 App Secret。将新值仅填入服务器受控的 `.env` 或密钥管理工具。如果其他服务依赖旧密钥，一并更新。不要把真实值写到仓库、命令行、工单或桌面包中。

在 Linux 服务器的解压目录中操作。首次配置时创建 `.env`，已有配置请保留并直接编辑。

```sh
cd deepagent-feedback
umask 077
cp -n .env.example .env
chmod 600 .env
vi .env
```

| 配置 | 应填内容 |
|---|---|
| `FEISHU_APP_ID` | DeepAgent Feedback 应用的 App ID |
| `FEISHU_APP_SECRET` | 重置后的 App Secret |
| `FEISHU_BASE_APP_TOKEN` | 已通过新增记录测试的多维表格 app_token。知识库链接使用查询得到的 obj_token |
| `FEISHU_TABLE_ID` | 反馈工单数据表的 table_id |
| `ALLOWED_ORIGINS` | 默认已含桌面端常见来源。开发时另加 `http://localhost:1420`，生产移除开发来源 |
| `TRUST_PROXY` | 直接运行保持 0。仅当服务只能经可信代理访问且代理覆盖 X-Real-IP 时设为 1 |

飞书接口固定使用中国版官方地址。应用身份需要 `base:record:create` 和 `docs:document.media:upload` 权限，且已添加到反馈表并有对应文档权限。飞书工作流在添加新记录时触发，要求反馈编号不为空，向你本人发送私聊。工作流独立运行，无需机器人 Webhook。

核对实际列名，文本工单只会用到部分字段。正式启用附件前必须核对两列附件及诊断信息列。

| 字段类型 | 列名与选项 |
|---|---|
| 文本 | 反馈编号、问题描述、联系方式、软件版本、操作系统、错误类型 |
| 单选 | 反馈类型（问题反馈、功能建议、其他）、处理状态（至少含待处理） |
| 附件 | 用户截图、诊断日志 |
| 复选框 | 附带诊断 |
| 数字 | 诊断轮数 |
| 创建时间 | 提交时间（由飞书自动生成） |

## 2. 启动服务

### 方式 A · Node.js

建议用专用的非 root 账户。工作目录需可写 `data/`。`npm ci` 在服务器上安装目标平台的依赖，请保留可选依赖以安装 sharp。生产启动无需安装 TypeScript 编译器。

```sh
node --version
npm ci --omit=dev --no-audit --no-fund
npm start
```

默认监听 `127.0.0.1:8787`。验证通过后可交给服务器的进程管理器。使用 systemd 时，把以下内容保存到 `/etc/systemd/system/deepagent-feedback.service`，按实际情况修改账户、工作目录和 `command -v node` 返回的绝对路径。使用这条命令启动之前，先退出前台测试进程。

```ini
[Unit]
Description=DeepAgent feedback service
After=network-online.target

[Service]
Type=simple
User=deepagent
WorkingDirectory=/opt/deepagent-feedback
ExecStart=/usr/bin/node --env-file=.env src/index.ts
Restart=on-failure
UMask=0077
NoNewPrivileges=yes
PrivateTmp=yes

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now deepagent-feedback
sudo systemctl status deepagent-feedback
```

### 方式 B · Docker Compose

确保服务器能访问 Docker Hub 和 npm 官方源。Compose 将接口仅映射至宿主机回环地址，收据存放于 `receipts` 命名卷。

```sh
docker compose config --quiet
docker compose up -d --build
docker compose ps
```

更新 `.env` 后运行 `docker compose up -d --force-recreate`。单表单实例，避免同一个表被多个进程并发写入。不要把不同表或测试与生产的收据混在同一个数据库里。

### 健康检查

```sh
curl -fsS http://127.0.0.1:8787/healthz
```

预期 `{"ok":true}`。健康检查不调用飞书，也不验证凭证或表格权限。

## 3. 配置 HTTPS 反向代理

正式版桌面端通过 `https://fsnode.pantoria.cn/api/v1/feedback` 提交。下述默认配置适用于宿主机运行 Nginx，反馈服务在同一台机器上运行 Node 或本包的 Docker Compose。外部用户访问 HTTPS 443，Nginx 在服务器内部转发到 `127.0.0.1:8787`。Docker 容器内已监听 `0.0.0.0:8787`，宿主机只在回环地址发布这个端口。无需向公网开放 8787。

1. 将 `fsnode.pantoria.cn` 的 DNS 解析指向部署入口。如配置 IPv6，确认 IPv6 入口同样支持该域名。允许外部通过 TCP 443 访问。服务器需能通过 HTTPS 访问 `accounts.feishu.cn` 和 `open.feishu.cn`。
2. 在对外终止 TLS 的入口配置覆盖 `fsnode.pantoria.cn` 的有效证书和完整证书链。若使用 CDN 或负载均衡器，也要核对该入口的域名绑定。如果证书名称不匹配，在签发或绑定正确的证书前不要上线。
3. 包内 `nginx-fsnode.conf` 是完整的 HTTPS 虚拟主机示例。修改两行证书路径，使用服务器的实际文件。已有同名站点时只合并其中两个精确匹配的 `location`，保留现有其他路由。新站点可将配置放在 Nginx 已加载的 `conf.d/` 目录。先执行 `sudo nginx -t`，通过后执行 `sudo systemctl reload nginx`。
4. 若代理是唯一受控入口且会覆盖 `X-Real-IP`，可设置 `TRUST_PROXY=1` 并重启服务，使限流按客户端 IP 计算。`ALLOWED_ORIGINS` 填桌面 WebView 的来源，保留模板默认值。反馈服务域名是目标地址。
5. 从服务器外测试下方两个地址。第一个应返回 `{"ok":true}`，第二个应返回 HTTP 204，并且响应头允许所示桌面来源。两次检查都不会创建飞书工单。

```sh
curl -fsS https://fsnode.pantoria.cn/healthz
curl -i -X OPTIONS https://fsnode.pantoria.cn/api/v1/feedback \
  -H 'Origin: http://tauri.localhost' -H 'Access-Control-Request-Method: POST'
```

如果 Nginx 运行在另一个容器，`127.0.0.1` 指向代理容器自身。让两个容器加入同一受控 Docker 网络，并将两个 `proxy_pass` 改为 `http://feedback:8787`，其中 `feedback` 是本包的 Compose 服务名。跨服务器则使用受限私网地址，并限制访问来源。

该接口供匿名用户提交。CORS 控制浏览器来源，无法证明对方是官方客户端。建议网关另外设置频率限制、请求体限制和用量告警。服务默认每自然分钟每来源 10 次、全局 60 次，最多同时接收 6 个请求，写入队列最多 4 项。请勿在代理或 APM 中记录请求正文、响应凭证和附件。

## 4. 连接桌面端

本次更新后的正式版默认使用 `https://fsnode.pantoria.cn/api/v1/feedback`。旧客户端需重新构建并分发。若已有 `VITE_FEEDBACK_URL`，请确认构建环境和 `apps/desktop/.env.production.local` 没有旧域名或测试地址。显式设置为空会禁用发送。

开发版默认不向生产服务发送。需要真实提交时，在 `apps/desktop/.env.development.local` 中将模拟地址替换为 `VITE_FEEDBACK_URL=https://fsnode.pantoria.cn/api/v1/feedback`，重启 Vite。开发窗口经本机同源接口转发到固定的正式服务，按钮显示「发送反馈」。无需把 localhost 加入正式服务的允许来源。正式安装包仍直接请求 HTTPS。

独立测试可在 `apps/desktop/.env.development.local` 设置 `VITE_FEEDBACK_URL=http://127.0.0.1:8787/api/v1/feedback`，重启 Vite，测试服务的 `ALLOWED_ORIGINS` 加入对应开发来源。飞书密钥只在反馈接收服务端配置。

## 5. 上线验收

1. 先在测试表验证。以下命令会实际写入一条工单并可能触发真实私聊，请在准备好后执行。

```sh
id=$(node -p 'crypto.randomUUID()')
curl -sS https://fsnode.pantoria.cn/api/v1/feedback \
  -F "id=$id" -F 'kind=bug' -F 'description=DeepAgent 部署联调' -F 'consent=false'
```

无 Node 的 Docker 宿主机可以用 `id=$(cat /proc/sys/kernel/random/uuid)`。成功响应中有 `feedbackId`。使用原 id 和相同表单再发一次，表里应只有一条记录。确认工作流私聊与表记录一致。

2. 在新桌面包打开「设置」上方的反馈图标。选择建议，提交纯文字，确认没有诊断字段或附件。实际数据仅保存在表格和用户自己的客户端草稿中，服务端仅保存去重所需的状态。
3. 从对话更多菜单打开「反馈此轮对话」，勾选两轮，预览后授权。粘贴一张无敏感信息的测试图，发送后核实表格内截图与 JSON 附件能打开。修改范围或类别后必须重新授权。模拟断网重试，应保留草稿和编号。草稿仅保存在当前窗口内，重启丢弃。
4. 生产表与测试表分开配置。确认访问权限、通知收件人和工单删除责任人，正式上线后再做一次非敏感测试。

## 6. 运行边界与排错

- `POST /api/v1/feedback` 仅收 multipart，字段为 UUID v4 的 `id`、`kind`（`bug`、`idea`、`other`）、`description`、可选 `email`、`consent`（`true` 或 `false`）、重复的 `screenshot` 和可选诊断。诊断仅接受 `snapshot` 文本或 `snapshot_gzip`（`application/gzip` 文件）中的一个，解压上限为 12 MiB。日志必须同时满足问题反馈、明确授权、严格的结构校验。诊断最多 5 轮。用户选择的图片和描述需自行检查隐私。
- 截图限 3 张 PNG、JPEG、WebP，每张 5 MiB 和 2400 万像素以内。服务端解码后重新编码为静态 WebP，移除原始名称和元数据。V1、V2 诊断 JSON 上限 256 KiB，V3 上限 12 MiB，整体请求上限 16 MiB。
- `data/feedback.db` 保存提交 ID、内容摘要、处理状态、时间和失败重试所需的临时附件标识。成功后清空素材标识，超过 7 天的记录按小时清理。服务不会自动清理飞书工单或未关联素材，请自行配置保留和删除流程。收到回执表示飞书已创建记录，私聊是否送达请查看工作流运行日志。
- `auth` 检查服务端应用凭证和新版访问凭证接口连通性。`upload` 检查素材上传权限、表格标识与附件类型。`record` 检查表格授权、列名、字段类型与飞书错误码。`origin` 检查实际 WebView 来源。`busy` 等待限流窗口后重试。写入结果不明确时先查看表格，保留原内容重试。若工单已存在、通知没到，修复工作流即可。
- 本地开发自测执行 `npm ci`、`npm run check`、`npm test`。自动测试注入模拟飞书传输，不读取你的凭证或写入真实表格。
