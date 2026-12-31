import { Copy } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../components/shadcn/button";
import { message } from "../../../components/message";
import type { ProfessionalNodeData } from "../types";
import { getNodeOutputs } from "../utils/nodeRegistry";
import { variableReference } from "../utils/workflowVariables";
import { CANVAS_FIELD_ACTION } from "./CanvasFields";

export function NodeOutputPanel({ nodeId, data }: { nodeId: string; data: ProfessionalNodeData }) {
  const { t } = useTranslation();
  const outputs = getNodeOutputs(data.kind, data);
  const copy = async (name: string) => {
    try {
      await navigator.clipboard.writeText(variableReference(nodeId, name));
      message.success(t("canvas.nodeOutput.copied"));
    } catch (error) {
      message.error(t("canvas.nodeOutput.copyFailed", { error: String(error) }));
    }
  };
  return (
    <section aria-label={t("canvas.nodeOutput.title")} className="mt-4 border-t border-white/[0.06] pt-3">
      <h3 className="mb-2 text-xs font-medium text-white/85">{t("canvas.nodeOutput.variables")}</h3>
      {outputs.length ? outputs.map((output) => (
        <div key={output.name} className="flex items-center gap-2 py-1">
          <div className="min-w-0 flex-1"><span className="break-all font-mono text-[12px] text-white/75">{output.name}</span>{output.description && <p className="text-xs text-[var(--wf-muted)]">{output.description}</p>}</div>
          <span className="rounded-full bg-[var(--wf-control)] px-2.5 py-1 text-xs text-[var(--wf-muted)]">{output.type}</span>
          <Button size="icon" variant="ghost" className={CANVAS_FIELD_ACTION} aria-label={t("canvas.nodeOutput.copyAria", { name: output.name })} onClick={() => void copy(output.name)}><Copy className="h-4 w-4" /></Button>
        </div>
      )) : <p className="text-xs text-[var(--wf-muted)]">{t("canvas.nodeOutput.none")}</p>}
      {data.errorMessage && <p role="alert" className="mt-2 break-words text-xs text-red-300">{data.errorMessage}</p>}
      {data.result !== undefined && <><h4 className="mt-3 text-[11px] text-white/45">{t("canvas.nodeOutput.latestResult")}{data.executionTime !== undefined ? ` · ${data.executionTime} ms` : ""}</h4><pre className="mt-1 max-h-48 overflow-auto whitespace-pre-wrap break-words text-[11px] text-white/70">{JSON.stringify(data.result, null, 2)}</pre></>}
    </section>
  );
}
