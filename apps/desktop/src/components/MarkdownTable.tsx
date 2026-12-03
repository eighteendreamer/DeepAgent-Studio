import { createContext, useContext, useEffect, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { Check, CircleAlert, Copy, Maximize2, X } from "lucide-react";
import { writeClipboardHtml, writeClipboardText } from "../clipboard";
import { tableClipboardContent } from "./markdownTableClipboard";
import { Button } from "./shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent } from "./shadcn/dialog";
import { HoverInfo } from "./ui/HoverInfo";
import { cn } from "./shadcn/utils";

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
  const [copyState, setCopyState] = useState<"idle" | "copied" | "error">("idle");
  const copyRevision = useRef(0);
  useEffect(() => () => { copyRevision.current++; }, []);
  useEffect(() => {
    if (copyState === "idle") return;
    const timer = setTimeout(() => setCopyState("idle"), 2000);
    return () => clearTimeout(timer);
  }, [copyState]);
  useEffect(() => {
    if (!expanded) return;
    closeButton.current?.focus();
    return () => expandButton.current?.focus();
  }, [expanded]);
  const copy = async (source: HTMLTableElement | null) => {
    if (!source) return;
    const revision = ++copyRevision.current;
    try {
      if (sourceStart == null || sourceEnd == null) throw new Error("表格源码尚未就绪");
      const { html, text } = tableClipboardContent(source, markdown.slice(sourceStart, sourceEnd));
      // Markdown is the primary copy format; rich HTML remains an enhancement.
      await writeClipboardHtml(html, text).catch(() => writeClipboardText(text));
      if (revision === copyRevision.current) setCopyState("copied");
    } catch {
      if (revision === copyRevision.current) setCopyState("error");
    }
  };
  const copyButton = (source: typeof table) => <HoverInfo content={copyState === "copied" ? "已复制 Markdown 表格" : copyState === "error" ? "复制失败，请重试" : "复制 Markdown 表格"}>
    <Button variant="ghost" size="icon" aria-label="复制表格" className="size-7 rounded-md" onClick={() => void copy(source.current)}>
      {copyState === "copied" ? <Check size={14} /> : copyState === "error" ? <CircleAlert size={14} className="text-red-600" /> : <Copy size={14} />}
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
      <HoverInfo content="放大表格"><Button ref={expandButton} variant="ghost" size="icon" aria-label="放大表格"
        className="size-7 rounded-md" onClick={() => setExpanded(true)}><Maximize2 size={14} /></Button></HoverInfo>
    </div>
    <div className="w-full max-w-full overflow-x-auto"><table ref={table} className={tableClass} {...props}>{children}</table></div>
    <span role="status" className="sr-only">{copyState === "copied" ? "Markdown 表格已复制" : copyState === "error" ? "复制失败，请重试" : ""}</span>
    <Dialog open={expanded} onOpenChange={setExpanded}>
      <DialogContent aria-label="表格预览" backdropClassName="!bg-black/80" onKeyDown={trapFocus}
        className="markdown-body prose dark:prose-invert !w-[min(1200px,92vw)] !max-w-none !max-h-[86dvh] text-text-base">
        <div className="not-prose flex shrink-0 items-center justify-end gap-1 border-b border-border-theme px-3 py-2">
          {copyButton(expandedTable)}
          <DialogCloseIcon ref={closeButton} aria-label="关闭表格预览"><X size={18} /></DialogCloseIcon>
        </div>
        <div className="min-h-0 overflow-auto p-6"><table ref={expandedTable} className={tableClass} {...props}>{children}</table></div>
      </DialogContent>
    </Dialog>
  </div>;
}
