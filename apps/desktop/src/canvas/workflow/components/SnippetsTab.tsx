import { useTranslation } from "react-i18next";
import { HoverInfo } from "../../../components/ui/HoverInfo";
import { useEffect, useId, useState } from "react";
import { Layers, MoreHorizontal, Plus, Save, Trash2 } from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../../../components/shadcn/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../../../components/shadcn/dropdown-menu";
import { message } from "../../../components/message";
import { useProfessionalStore } from "../store/professionalStore";
import { useSnippetStore } from "../store/snippetStore";
import { onCanvasPreferenceChanged } from "../utils/canvasPreferences";
import { instantiateWorkflowFragment, SNIPPET_LIMITS, SNIPPET_EXCLUDED_HEADERS, type WorkflowSnippet } from "../utils/workflowSnippets";
import { CANVAS_BUTTON_CLASS, CANVAS_MENU_CLASS, CanvasField, CanvasInput } from "./CanvasFields";

export function SnippetsTab({ worldX, worldY, onInserted }: { worldX: number; worldY: number; onInserted: () => void }) {
  const { t } = useTranslation();
  const snippets = useSnippetStore((state) => state.snippets);
  const error = useSnippetStore((state) => state.error);
  const loaded = useSnippetStore((state) => state.loaded);
  const selectedCount = useProfessionalStore((state) => state.nodes.filter((node) => node.selected && node.type?.startsWith("professional-")).length);
  const [name, setName] = useState("");
  const [query, setQuery] = useState("");
  const [confirmation, setConfirmation] = useState<{ action: "insert" | "delete"; snippet: WorkflowSnippet } | null>(null);
  const nameId = useId();
  const titleId = useId();
  const descriptionId = useId();

  const reload = () => {
    const store = useSnippetStore.getState();
    if (!store.load()) message.error(useSnippetStore.getState().error ?? t("canvas.snippets.loadFailed"));
  };
  useEffect(() => {
    reload();
    return onCanvasPreferenceChanged((key) => {
      // 载入完成或其他画布窗口改动库时重新读取。
      if (key === "workflow-snippets") reload();
    });
  }, [t]);

  const save = () => {
    try {
      const graph = useProfessionalStore.getState();
      useSnippetStore.getState().saveSnippet(name, graph.nodes, graph.edges);
      setName("");
      message.success(t("canvas.snippets.saved"));
    } catch (failure) { message.error(failure instanceof Error ? failure.message : t("canvas.snippets.saveFailed")); }
  };

  const confirm = () => {
    if (!confirmation) return;
    try {
      if (confirmation.action === "delete") {
        useSnippetStore.getState().deleteSnippet(confirmation.snippet.id);
        message.success(t("canvas.snippets.removed"));
      } else {
        // Refresh before using the item; a stale dialog must not resurrect deleted/invalid data.
        const library = useSnippetStore.getState();
        if (!library.load()) throw new Error(useSnippetStore.getState().error ?? t("canvas.snippets.loadFailed"));
        const snippet = useSnippetStore.getState().snippets.find((item) => item.id === confirmation.snippet.id);
        if (!snippet) throw new Error(t("canvas.snippets.missing"));
        const graph = useProfessionalStore.getState();
        const fragment = instantiateWorkflowFragment({ nodes: snippet.nodes, edges: snippet.edges }, worldX, worldY, graph.nodes, graph.edges);
        graph.insertFragment(fragment);
        message.success(t("canvas.snippets.inserted"));
        onInserted();
      }
      setConfirmation(null);
    } catch (failure) { message.error(failure instanceof Error ? failure.message : t("canvas.snippets.failed")); }
  };

  const visible = snippets.filter((snippet) => snippet.name.toLowerCase().includes(query.trim().toLowerCase()));
  return (
    <section aria-label={t("canvas.snippets.library")} className="space-y-3 p-2 text-white/80">
      <div className="space-y-2 border-b border-white/10 pb-3">
        <CanvasField label={t("canvas.snippets.saveSelection")} htmlFor={nameId}>
          <CanvasInput id={nameId} value={name} onChange={(event) => setName(event.target.value)} placeholder={t("canvas.snippets.name")} maxLength={SNIPPET_LIMITS.name} onKeyDown={(event) => { event.stopPropagation(); if (event.key === "Enter" && selectedCount && name.trim() && loaded && !error) save(); }} />
        </CanvasField>
        <Button size="sm" variant="ghost" className={`${CANVAS_BUTTON_CLASS} w-full`} disabled={!selectedCount || !name.trim() || !loaded || Boolean(error)} onClick={save}>
          <Save className="h-4 w-4" />{t("canvas.snippets.saveNodes", { nodes: selectedCount })}
        </Button>
        <p className="text-xs leading-[17px] text-[var(--wf-muted)]">{t("canvas.snippets.safety", { headers: SNIPPET_EXCLUDED_HEADERS.join(" / ") })}</p>
      </div>
      {error ? (
        <div role="alert" className="space-y-2 text-xs text-red-300">
          <p className="break-words">{error}</p>
          <p className="text-xs text-[var(--wf-muted)]">{t("canvas.snippets.preserved")}</p>
          <Button size="sm" variant="ghost" className={CANVAS_BUTTON_CLASS} onClick={reload}>{t("common.refresh")}</Button>
        </div>
      ) : (
        <>
          <div className="flex items-center justify-between text-[10px] text-white/45"><span>{t("canvas.snippets.local")} · {snippets.length}/{SNIPPET_LIMITS.items}</span><span>{t("canvas.snippets.independent")}</span></div>
          <CanvasInput aria-label={t("canvas.snippets.search")} placeholder={t("canvas.snippets.search")} value={query} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => event.stopPropagation()} />
          {!loaded ? <p role="status" className="py-4 text-center text-xs text-white/45">{t("canvas.snippets.loading")}</p> : visible.length ? (
            <div className="space-y-1">
              {visible.map((snippet) => (
                <div key={snippet.id} className="flex items-center gap-2 rounded-lg border border-white/[0.06] p-2">
                  <Layers className="h-4 w-4 shrink-0 text-white/40" />
                  <div className="min-w-0 flex-1"><HoverInfo content={snippet.name}><p className="truncate text-xs" >{snippet.name}</p></HoverInfo><p className="mt-1 text-[10px] text-white/40">{t("canvas.snippets.stats", { nodes: snippet.nodes.length, edges: snippet.edges.length })}</p></div>
                  <Button size="icon" variant="ghost" className={`${CANVAS_BUTTON_CLASS} !size-7 !rounded-lg !p-0`} aria-label={t("canvas.snippets.insert", { name: snippet.name })} onClick={() => setConfirmation({ action: "insert", snippet })}><Plus className="h-4 w-4" /></Button>
                  <DropdownMenu>
                    <DropdownMenuTrigger asChild><Button size="icon" variant="ghost" className={`${CANVAS_BUTTON_CLASS} !size-7 !rounded-lg !p-0`} aria-label={t("canvas.snippets.manage", { name: snippet.name })}><MoreHorizontal className="h-4 w-4" /></Button></DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className={`wf-floating-layer ${CANVAS_MENU_CLASS}`}>
                      <DropdownMenuItem className="!text-red-300 data-[highlighted]:!bg-white/10" onSelect={() => setConfirmation({ action: "delete", snippet })}><Trash2 className="mr-2 h-4 w-4" />{t("canvas.snippets.remove")}</DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </div>
              ))}
            </div>
          ) : (
            <div className="space-y-2 py-5 text-center">
              <Layers className="mx-auto h-5 w-5 text-white/30" />
              <p className="text-xs text-white/65">{snippets.length ? t("canvas.snippets.noMatch") : t("canvas.snippets.empty")}</p>
              <p className="text-[11px] leading-relaxed text-white/40">{snippets.length ? t("canvas.snippets.tryAgain") : t("canvas.snippets.howTo")}</p>
            </div>
          )}
        </>
      )}
      <Dialog open={confirmation !== null} onOpenChange={(open) => { if (!open) setConfirmation(null); }}>
        <DialogContent zIndexClass="z-[21000]" className="wf-floating-layer w-[min(420px,calc(100vw-32px))] rounded-2xl border border-white/10 bg-[#1c1d20] p-5 text-white" aria-labelledby={titleId} aria-describedby={descriptionId}>
          <DialogHeader><DialogTitle id={titleId}>{confirmation?.action === "delete" ? t("canvas.snippets.removeTitle") : t("canvas.snippets.insertTitle")}</DialogTitle></DialogHeader>
          <DialogDescription id={descriptionId} className="my-3 break-words !text-white/60">
            {confirmation?.action === "delete"
              ? t("canvas.snippets.removeBody", { name: confirmation.snippet.name })
              : t("canvas.snippets.insertBody", { name: confirmation?.snippet.name ?? "" })}
          </DialogDescription>
          <DialogFooter>
            <Button size="sm" variant="ghost" className={CANVAS_BUTTON_CLASS} onClick={() => setConfirmation(null)}>{t("common.cancel")}</Button>
            <Button size="sm" variant={confirmation?.action === "delete" ? "destructive" : "ghost"} className={confirmation?.action === "insert" ? CANVAS_BUTTON_CLASS : undefined} onClick={confirm}>{confirmation?.action === "delete" ? t("canvas.snippets.confirmRemove") : t("canvas.snippets.confirmInsert")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}
