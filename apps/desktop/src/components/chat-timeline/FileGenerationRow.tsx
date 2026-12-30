import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, FileCode, LoaderCircle } from "lucide-react";
import type { TurnProgress } from "./processDisclosure";
import { Button } from "../shadcn/button";
import { CodeBlock, CodeBlockContent } from "../shadcn/code-block";
import { RollingNumber } from "../arc/input/input";
import { HoverInfo } from "../ui/HoverInfo";

/** A draft is visible work, but never an executable or completed tool call. */
export function FileGenerationRow({ processing, progress }: {
  processing: boolean;
  progress?: TurnProgress;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(true);
  const scroller = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const draft = progress?.draft;
  const retry = progress?.retry;
  useLayoutEffect(() => {
    if (open && follow.current && scroller.current) scroller.current.scrollTop = scroller.current.scrollHeight;
  }, [open, draft?.after, draft?.before]);
  if (!processing || progress?.kind !== "tool_arguments" ||
    !["write_file", "edit_file", "multi_edit"].includes(progress.name ?? "")) return null;
  const editing = progress.name !== "write_file";
  return <div data-file-generation className="min-w-0 rounded-lg border border-border-theme bg-hover-bg/20">
    <Button variant="ghost" onClick={() => setOpen(!open)} aria-expanded={open}
      className="h-auto w-full min-w-0 justify-start gap-2 px-3 py-2 text-[13px] font-normal">
      <FileCode size={13} aria-hidden="true" className="shrink-0" />
      <span className="shrink-0">{editing ? t("chatTimeline.editFile") : t("chatTimeline.writeFile")}</span>
      {draft?.path && <HoverInfo content={draft.path}><code className="min-w-0 truncate text-xs text-text-secondary">{draft.path}</code></HoverInfo>}
      <span className="ml-auto shrink-0 text-xs text-text-secondary">{retry ? t("chatTimeline.generationInterrupted") : progress.complete ? t("chatTimeline.waitingToRun") : t("chatTimeline.generating")}</span>
      <span className="inline-flex shrink-0 text-xs tabular-nums" aria-label={t("chatTimeline.characterCount", { count: progress.argumentChars ?? 0 })}>
        <span aria-hidden="true"><RollingNumber word={(progress.argumentChars ?? 0).toLocaleString()} fast /></span>
        <span className="ml-1">{t("chatTimeline.characters")}</span>
      </span>
      <LoaderCircle size={12} className="shrink-0 animate-spin motion-reduce:animate-none" aria-hidden="true" />
      <ChevronRight size={12} className={`shrink-0 ${open ? "rotate-90" : ""}`} aria-hidden="true" />
    </Button>
    {retry && <div role="status" className="px-3 pb-2 text-xs text-text-secondary">
      {retry.retrying
        ? t("chatTimeline.writeRetrying", { attempt: retry.attempt, maxAttempts: retry.maxAttempts, reason: retry.reason })
        : t("chatTimeline.writeFailed", { attempt: retry.attempt, maxAttempts: retry.maxAttempts, reason: retry.reason })}
    </div>}
    {open && <div className="border-t border-border-theme">
      <div ref={scroller} className="max-h-52 overflow-auto" data-file-draft-code
        onScroll={() => { const element = scroller.current; if (element) follow.current = element.scrollHeight - element.scrollTop - element.clientHeight < 24; }}>
        {draft?.before && <CodeBlock size="sm" className="rounded-none border-0 shadow-none">
          <CodeBlockContent className="max-h-none overflow-visible bg-red-500/5 text-red-800 dark:text-red-200"><span>{draft.before}</span></CodeBlockContent>
        </CodeBlock>}
        {draft?.after ? <CodeBlock size="sm" className="rounded-none border-0 shadow-none">
          <CodeBlockContent className="max-h-none overflow-visible bg-emerald-500/5"><span>{draft.after}</span></CodeBlockContent>
        </CodeBlock> : null}
      </div>
    </div>}
  </div>;
}
