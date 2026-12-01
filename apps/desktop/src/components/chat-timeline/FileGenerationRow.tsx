import { FileCode, LoaderCircle } from "lucide-react";
import type { TurnProgress } from "./processDisclosure";

/** A draft is visible work, but never an executable or completed tool call. */
export function FileGenerationRow({ processing, progress }: {
  processing: boolean;
  progress?: TurnProgress;
}) {
  if (!processing || progress?.kind !== "tool_arguments" ||
    !["write_file", "edit_file", "multi_edit"].includes(progress.name ?? "")) return null;
  return <div data-file-generation role="status" className="flex min-w-0 items-center gap-2 rounded-md px-1 py-1 text-[13px] text-text-secondary">
    <FileCode size={13} aria-hidden="true" />
    <span>{progress.complete ? "文件内容已生成，等待执行" : "正在生成文件内容"}</span>
    <span className="ml-auto text-xs tabular-nums">{(progress.argumentChars ?? 0).toLocaleString()} 字符</span>
    <LoaderCircle size={12} className="animate-spin motion-reduce:animate-none" aria-hidden="true" />
  </div>;
}
