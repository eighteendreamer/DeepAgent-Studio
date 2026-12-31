import type { NodeStatus } from "../types";
import { useTranslation } from "react-i18next";

/** 生成节点的正文只接收输出；输入和引用素材留在编辑面板。 */
export function NodeTextOutput({ output, status, monospace = false }: {
  output?: string;
  status: NodeStatus;
  monospace?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className={`nopan nowheel max-h-64 min-h-12 overflow-y-auto whitespace-pre-wrap break-words rounded-lg bg-[var(--wf-card)] px-2.5 py-2 text-xs leading-relaxed ${monospace ? "font-mono" : ""} ${output ? "text-white/85" : "text-[var(--wf-muted)]"}`}>
      {output || (status === "running" ? t("chatTimeline.generating") : t("canvas.nodeOutput.empty"))}
    </div>
  );
}
