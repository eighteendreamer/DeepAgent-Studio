import { useTranslation } from "react-i18next";
import { useMemo, useState } from "react";
import { Braces, Search } from "lucide-react";
import { cn } from "../../../components/shadcn/utils";
import { Button } from "../../../components/shadcn/button";
import { DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem } from "../../../components/shadcn/dropdown-menu";
import { useProfessionalStore } from "../store/professionalStore";
import { getAvailableVariables } from "../utils/workflowVariables";
import { CANVAS_BUTTON_CLASS, CANVAS_FIELD_ACTION, CANVAS_MENU_CLASS, CanvasInput } from "./CanvasFields";

export function VariablePicker({ nodeId, onSelect, types, label: customLabel, compact = false }: {
  nodeId: string;
  onSelect: (reference: string) => void;
  types?: string[];
  label?: string;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const label = customLabel ?? t("canvas.nodeSchema.insertVariable");
  const nodes = useProfessionalStore((state) => state.nodes);
  const edges = useProfessionalStore((state) => state.edges);
  const [query, setQuery] = useState("");
  const variables = useMemo(() => getAvailableVariables(nodeId, nodes, edges, types), [nodeId, nodes, edges, types, t]);
  const filtered = variables.filter((variable) => `${variable.nodeLabel} ${variable.name} ${variable.type}`.toLowerCase().includes(query.toLowerCase()));
  return (
    <DropdownMenu onOpenChange={() => setQuery("")}>
      <DropdownMenuTrigger asChild>
        <Button size={compact ? "icon" : "sm"} variant="ghost" className={compact ? CANVAS_FIELD_ACTION : CANVAS_BUTTON_CLASS} aria-label={label}><Braces className="h-4 w-4" />{compact ? null : label}</Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align={compact ? "end" : "start"} sideOffset={6} className={cn(CANVAS_MENU_CLASS, "!w-[296px] !p-2")} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()} onContextMenu={(event) => event.stopPropagation()}>
        <div className="flex items-center gap-2"><Search className="size-4 shrink-0 text-[var(--wf-muted)]" /><CanvasInput className="!min-w-0 !rounded-xl !border-transparent !bg-transparent !text-sm" autoFocus aria-label={t("canvas.nodeSchema.searchUpstreamVariables")} placeholder={t("canvas.nodeSchema.searchNodesOrVariables")} value={query} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => event.stopPropagation()} /></div>
        {filtered.map((variable) => (
          <DropdownMenuItem key={variable.reference} onSelect={() => onSelect(variable.reference)} className="!flex !items-start !gap-2 !rounded-lg !px-2.5 !py-2 !text-white/85 data-[highlighted]:!bg-white/10">
            <div className="min-w-0 flex-1"><div className="truncate text-xs text-[var(--wf-muted)]">{variable.nodeLabel}</div><div className="truncate font-mono text-xs">{variable.name}</div></div><span className="text-xs text-[var(--wf-accent-text)]">{variable.type}</span>
          </DropdownMenuItem>
        ))}
        {!filtered.length && <div className="mt-1.5 px-1 text-center text-xs leading-[18px] text-[var(--wf-muted)]">{variables.length ? t("canvas.nodeSchema.noMatchingVariables") : t("canvas.nodeSchema.connectFirst")}</div>}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
