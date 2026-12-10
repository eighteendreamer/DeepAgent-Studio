# DAS 插件贡献协议 v1（R1）

R1 在现有插件清单和就绪快照中定义贡献，不新增安装器、工具注册表或插件状态文件。内置、个人安装、工作区、会话插件使用同一个解析和验证入口。旧包没有扩展字段时，Skills、MCP、Hooks、命令和 `.app.json` 仍按原有方式工作。

在有效的插件清单中使用 `extensions["com.deepagent.studio"]`。以下片段既可放入旧 `.codex-plugin/plugin.json`，也可放入使用既有 `$schema` 的可移植 `plugin.json`。一个包同时带有两份清单时，扩展仅能声明一次。

```json
{
  "name": "example-plugin",
  "version": "0.1.0",
  "extensions": {
    "com.deepagent.studio": {
      "version": 1,
      "contributions": [
        {"kind": "host_tool", "id": "example_tool", "binding": "example.tool"},
        {
          "kind": "page",
          "id": "example_settings",
          "title": "示例设置",
          "placement": "settings",
          "entry": {"kind": "settings_schema", "path": "./settings.json"}
        },
        {
          "kind": "download_resource",
          "id": "example_data",
          "title": "示例数据",
          "version": "1.0.0",
          "artifacts": [
            {
              "platform": "windows-x64",
              "url": "https://example.invalid/data.zip",
              "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
              "archive": "zip",
              "sizeBytes": 42,
              "probe": "bin/data.dat"
            }
          ]
        }
      ]
    }
  }
}
```

示例 URL 和校验和仅用于说明字段，不是可下载的制品。

| 贡献 | v1 接受的声明 |
| --- | --- |
| `host_tool` | 工具 ID 和宿主绑定 ID。声明只引用宿主预先绑定的实现，不包含可执行路径或权限。第三方包不能通过填入第一方绑定 ID 获得宿主工具。 |
| `page` | `settings` 或 `right_sidebar`。`host_component` 引用宿主绑定；`settings_schema` 仅用于设置页，`path` 指向插件包内可验证的 `./` 文件。R1 验证声明及文件位置；读取和渲染设置 Schema 属于后续接入。 |
| `download_resource` | 带 SHA-256、非零大小和相对探测路径的平台制品。初版只描述 HTTPS 的 `zip` 或 `raw`；下载目标由宿主后续分配，清单不能指定主机目录或安装命令。 |

同种贡献的 ID 在一个包内不得重复。版本不支持、字段错误或引用越界时，现有加载诊断会标出失败原因，安装拒绝无效包，运行快照不发布它。只列举插件不会启动进程、下载制品或挂载页面。

快照为每项贡献保留实际插件 ID、安装来源和声明版本。包路径由宿主通过插件 ID 在已发现目录中解析，不把本机绝对路径放进模型可见信息。工具能力目录另外记录 `provenance`：`host`、`plugin_tool` 或 `mcp`，MCP 工具仅在实际选择的服务路由来自该插件时附带插件归属。工具来源不改变模型请求的工具 Schema，也不授予权限。

本阶段完成声明和来源标注；没有把电脑控制的工具、页面或 Cua Driver 迁到新贡献，也未开放外部插件宿主代码、动态前端代码或资源执行。下一阶段接入实现时应复用已就绪快照，并由宿主根据实际插件身份校验绑定。
