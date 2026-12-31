# Harness 批量文件任务

在本地会话中可以直接说“把 data 下所有 JSON 数组转成 JSONL，按原目录结构保存到 output，保留原文件”。模型可以从当前工具清单选择 `artifact_task`，通过 Harness 统一执行。这个工具直接使用 Rust 文件接口，无需安装 Node、Python 或调用 Shell。

## 示例

```json
{
  "input_root": "data",
  "file_pattern": "**/*.json",
  "recursive": true,
  "operation": "json_to_jsonl",
  "output_root": "output",
  "preserve_source": true
}
```

输入 `data/华东/订单.json` 包含 `[{"id":1},{"id":2}]` 时，生成的 `output/华东/订单.jsonl` 有两行，每行一个对象。转换保留原始数值字面量。若有文件格式错误，整个批次停止，目标目录不会发布。

| operation | 处理内容 | 输出 |
| --- | --- | --- |
| `inventory` | 统计相对路径、字节数和扩展名分布 | 可选 `report.json` |
| `code_stats` | 按文件及扩展名统计 UTF-8 文本行数，另计二进制和非 UTF-8 文件 | 可选 `report.json` |
| `copy` | 按相对路径复制文件，支持二进制 | 新目录 |
| `json_to_jsonl` | 将 JSON 数组的每个元素写成一行 | 同名 `.jsonl` 文件 |
| `jsonl_to_json` | 跳过空白行，每行解析一个 JSON 值，合并为数组 | 同名 `.json` 文件 |

## 路径和权限

- `input_root` 可以是文件或目录。默认为递归遍历，`recursive: false` 只看第一层。省略 `file_pattern` 时纳入所有符合权限的文件。过滤器使用相对路径和正斜杠，如 `src/**/*.rs`。
- 工作区模式下，外部绝对路径需要单次显式审批，审批绑定项目和完整参数。已有全盘读取权限的模式按现有授权执行。只读模式只提供项目内统计，不能生成文件。远程会话不注册此本地工具。
- 批量遍历跳过链接、受保护的文件与目录，`skipped_entries` 记录跳过的入口数，不展开被跳过的目录。不会读取文件正文作为模型回复。
- `output_root` 必须是项目内尚不存在的目录，父目录须存在。支持在输入目录下新建输出目录。先枚举输入，再分批暂存、逐文件回读比对，最后一次性发布。目标冲突时保留已有内容。只支持 `preserve_source: true`，省略时默认保留原文件。
- 单次最多遍历 50,000 个条目，选中 5,000 个文件。需要读取内容时单文件上限 16 MiB，合计 128 MiB。超过限制时缩小输入目录或过滤范围。

## 核验结果

`matched` 表示匹配文件数，`verified_files` 表示已校验的输出文件数。仅返回统计时后者为 0，生成报告时为 1。工具回复最多预览 40 条文件记录及 40 个扩展名分组，`truncated` 表示是否截断。要查看完整统计，可指定新的输出目录并读取其中的 `report.json`。没有匹配项时统计返回 0，复制和转换会停止，避免创建空结果。
