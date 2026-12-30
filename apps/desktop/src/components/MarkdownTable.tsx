import { createContext, useContext, useEffect, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { Maximize2, X } from "lucide-react";
import { CopyIndicator, useCopyFeedback } from "./ui/CopyFeedback";
import { writeClipboardHtml, writeClipboardText } from "../clipboard";
import { tableClipboardContent } from "./markdownTableClipboard";
import { Button } from "./shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent } from "./shadcn/dialog";
import { HoverInfo } from "./ui/HoverInfo";
import { cn } from "./shadcn/utils";
import { useTranslation } from "react-i18next";

// Keep renderer callbacks stable while streamed source and table ranges update.
export const MarkdownTableSource = createContext("");

type Props = ComponentProps<"table"> & { sourceStart?: number; sourceEnd?: number };

export function MarkdownTable({ children, className, sourceStart, sourceEnd, ...props }: Props) {
  const markdown = useContext(MarkdownTableSource);
  const table = useRef<HTMLTableElement>(null);
  const expandedTable = useRef<HTMLTableElement>(null);
  const expandButton = useRef<HTMLButtonElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const [expanded, setExpanded] = useState(false);
  const { t } = useTranslation();
  const feedback = useCopyFeedback(t("markdown.tableCopied"));
  useEffect(() => {
    if (!expanded) return;
    closeButton.current?.focus();
    return () => expandButton.current?.focus();
  }, [expanded]);
  const copy = (source: HTMLTableElement | null) => {
    if (!source) return;
    void feedback.run(async () => {
      if (sourceStart == null || sourceEnd == null) throw new Error(t("markdown.tableSourceUnavailable"));
      const { html, text } = tableClipboardContent(source, markdown.slice(sourceStart, sourceEnd));
      // Markdown is the primary copy format; rich HTML remains an enhancement.
      await writeClipboardHtml(html, text).catch(() => writeClipboardText(text));
    });
  };
  const copyButton = (source: typeof table) => <HoverInfo suspended={feedback.state !== "idle"} content={t("markdown.copyTableMarkdown")}>
    <Button variant="ghost" size="icon" aria-label={t("markdown.copyTable")} className="size-7 rounded-md" onClick={() => void copy(source.current)}>
      <CopyIndicator feedback={feedback} />
    </Button>
  </HoverInfo>;
  const trapFocus = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Tab") return;
    const elements = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('button, a[href], [tabindex="0"]'));
    const first = elements[0], last = elements[elements.length - 1];
    if ((event.shiftKey && document.activeElement === first) || (!event.shiftKey && document.activeElement === last)) {
      event.preventDefault(); (event.shiftKey ? last : first)?.focus();
    }
  };
  const tableClass = cn("m-0 w-full text-left text-[14px]", className);
  return <div className="my-5 w-full max-w-full min-w-0" data-markdown-table>
    <div className="not-prose mb-1 flex h-7 items-center justify-end gap-1">
      {copyButton(table)}
    <HoverInfo content={t("markdown.expandTable")}><Button ref={expandButton} variant="ghost" size="icon" aria-label={t("markdown.expandTable")}
        className="size-7 rounded-md" onClick={() => setExpanded(true)}><Maximize2 size={14} /></Button></HoverInfo>
    </div>
    <div className="w-full max-w-full overflow-x-auto"><table ref={table} className={tableClass} {...props}>{children}</table></div>
    <Dialog open={expanded} onOpenChange={setExpanded}>
    <DialogContent aria-label={t("markdown.tablePreview")} backdropClassName="!bg-black/80" onKeyDown={trapFocus}
        className="markdown-body prose dark:prose-invert !w-[min(1200px,92vw)] !max-w-none !max-h-[86dvh] text-text-base">
        <div className="not-prose flex shrink-0 items-center justify-end gap-1 border-b border-border-theme px-3 py-2">
          {copyButton(expandedTable)}
    <DialogCloseIcon ref={closeButton} aria-label={t("markdown.closeTablePreview")}><X size={18} /></DialogCloseIcon>
        </div>
        <div className="min-h-0 overflow-auto p-6"><table ref={expandedTable} className={tableClass} {...props}>{children}</table></div>
      </DialogContent>
    </Dialog>
  </div>;
}
