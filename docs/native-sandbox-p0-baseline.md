# 原生沙箱替换 P0 基线记录

记录时间为 2026-12-27。本文只记录本机可复查的探测结果，不把“工具存在”当作隔离能力已验证。

## 工作区状态

- 基线方案文件为 `docs/native-sandbox-execution-plan.md`
- 本轮只推进 P0、P1、P2
- 现有未提交的桌面、脚本和文档改动保留，未纳入本轮

## Windows 主机探测

| 项目 | 结果 |
| --- | --- |
| 系统 | Windows 11 家庭版 |
| 版本 | `10.0.26300` |
| 架构 | AMD64，64 位 |
| Sandboxie-Plus | `Start.exe` 与 `SbieIni.exe` 存在 |
| `bwrap` | 未在 Windows PATH 中发现 |
| Docker | `C:\Users\Eighteen\AppData\Local\Kiri\bin\docker.exe` |
| Docker Engine | 28.0.0，Linux amd64 |
| Docker 内核 | `6.18.58.1-microsoft-standard-WSL2` |

Sandboxie-Plus 的文件存在只说明旧组件仍安装在本机。P0 不把它作为新后端的能力证明。MXC 与 Restricted Token 尚未完成 P3 的真实创建和边界验证，因此本轮没有声明 Windows 原生后端可用。

## Docker 探测

Docker Engine 可访问，但本机没有缓存 `debian:bookworm-slim` 镜像。首次拉取镜像需要联网，P0 记录为受阻。没有使用特权容器替代真实应用沙箱验证。

## 当前实现结论

1. 权限配置现在分成审批策略、人工询问偏好和文件沙箱范围三个字段。
2. 每次运行可以生成不可变 `SandboxPolicy`，包含工作区、工作目录、读写根、网络约束、交互能力和进程上限。
3. 受限执行的注册表仍然拒绝缺失或不可用后端，不会自动改用 Direct。
4. 取消、超时和回收错误使用稳定错误码，进入现有命令执行链。
5. P3 之前不把 Windows Sandbox、Sandboxie、MXC 或 Restricted Token 标记为已验收的替代实现。

## P0 后续复查

- 在有缓存或允许联网的 Docker 环境补齐 bubblewrap、命名空间、`no_new_privs` 和 seccomp 对照。
- 在 Windows P3 记录 MXC 与 Restricted Token 的真实创建、文件边界、网络和后代回收结果。
- 组件随安装包分发与 Release 修复下载属于 P6 打包阶段，本轮不提前写入安装器。

