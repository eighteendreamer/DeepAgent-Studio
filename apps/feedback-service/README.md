# DeepAgent 飞书反馈服务部署指南

把本目录上传到服务器，使用 Node.js 24.12+ 或 Docker Compose 启动一个实例。桌面端只连接自己的 HTTPS 地址。飞书负责表格、附件和私聊工作流。发布包不含任何实际凭证。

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

将自己的域名解析到服务器，配置有效 TLS 证书，在对应的 Nginx HTTPS `server` 块中加入以下位置。代理有且仅有一个受控入口时，可配合 `TRUST_PROXY=1`。不要对外暴露 8787 端口。确保服务器能出站访问 `accounts.feishu.cn` 和 `open.feishu.cn` 的 HTTPS 服务。

```nginx
location = /api/v1/feedback {
    client_max_body_size 16m;
    proxy_pass http://127.0.0.1:8787;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_read_timeout 95s;
    proxy_send_timeout 95s;
}
```

该接口供匿名用户提交。CORS 控制浏览器来源，无法证明对方是官方客户端。建议网关另外设置频率限制、请求体限制和用量告警。服务默认每自然分钟每来源 10 次、全局 60 次，最多同时接收 6 个请求，写入队列最多 4 项。请勿在代理或 APM 中记录请求正文、响应凭证和附件。

## 4. 连接桌面端

在编译 DeepAgent 的机器上，进入仓库 `apps/desktop`，在 `.env.production.local` 里加入这一项，替换示例域名，保留文件中其他设置。若使用发布流水线，也可以写入构建环境中同名变量。不要在桌面环境中配置飞书密钥。

```dotenv
VITE_FEEDBACK_URL=https://feedback.example.com/api/v1/feedback
```

这是编译期配置。配置后用项目现有发布流程重新构建并分发客户端。未配置或路径不匹配时发送按钮禁用。开发模式允许使用 `http://127.0.0.1:8787/api/v1/feedback`，用 `.env.development.local` 配置后重启 Vite，接收端的 `ALLOWED_ORIGINS` 加入对应开发来源。测试应用接收地址无需经飞书后台设置。

## 5. 上线验收

1. 先在测试表验证。以下命令会实际写入一条工单并可能触发真实私聊，请在准备好后执行。把示例域名换成你的域名。

```sh
id=$(node -p 'crypto.randomUUID()')
curl -sS https://feedback.example.com/api/v1/feedback \
  -F "id=$id" -F 'kind=bug' -F 'description=DeepAgent 部署联调' -F 'consent=false'
```

无 Node 的 Docker 宿主机可以用 `id=$(cat /proc/sys/kernel/random/uuid)`。成功响应中有 `feedbackId`。使用原 id 和相同表单再发一次，表里应只有一条记录。确认工作流私聊与表记录一致。

2. 在新桌面包打开「设置」上方的反馈图标。选择建议，提交纯文字，确认没有诊断字段或附件。实际数据仅保存在表格和用户自己的客户端草稿中，服务端仅保存去重所需的状态。
3. 从对话更多菜单打开「反馈此轮对话」，勾选两轮，预览后授权。粘贴一张无敏感信息的测试图，发送后核实表格内截图与 JSON 附件能打开。修改范围或类别后必须重新授权。模拟断网重试，应保留草稿和编号。草稿仅保存在当前窗口内，重启丢弃。
4. 生产表与测试表分开配置。确认访问权限、通知收件人和工单删除责任人，正式上线后再做一次非敏感测试。

## 6. 运行边界与排错

- `POST /api/v1/feedback` 仅收 multipart，字段为 UUID v4 的 `id`、`kind`（`bug`、`idea`、`other`）、`description`、可选 `email`、`consent`（`true` 或 `false`）、重复的 `screenshot` 和可选 `snapshot`。日志必须同时满足问题反馈、明确授权、严格的结构校验。预览文本经换行还原后按原文上传。诊断最多 5 轮、每轮最近 120 条相关事件，时间相对该轮所保留的首事件，截断标记为 `truncated`。用户选择的图片和描述需自行检查隐私。
- 截图限 3 张 PNG、JPEG、WebP，每张 5 MiB 和 2400 万像素以内。服务端解码后重新编码为静态 WebP，移除原始名称和元数据。诊断 JSON 上限 256 KiB，整体请求上限 16 MiB。
- `data/feedback.db` 保存提交 ID、内容摘要、处理状态、时间和失败重试所需的临时附件标识。成功后清空素材标识，超过 7 天的记录按小时清理。服务不会自动清理飞书工单或未关联素材，请自行配置保留和删除流程。收到回执表示飞书已创建记录，私聊是否送达请查看工作流运行日志。
- `auth` 检查服务端应用凭证和新版访问凭证接口连通性。`upload` 检查素材上传权限、表格标识与附件类型。`record` 检查表格授权、列名、字段类型与飞书错误码。`origin` 检查实际 WebView 来源。`busy` 等待限流窗口后重试。写入结果不明确时先查看表格，保留原内容重试。若工单已存在、通知没到，修复工作流即可。
- 本地开发自测执行 `npm ci`、`npm run check`、`npm test`。自动测试注入模拟飞书传输，不读取你的凭证或写入真实表格。
