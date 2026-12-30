import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronUp, FileCode, Undo2, LoaderCircle } from "lucide-react";
import type { EditedFile } from "../../types";
import { HoverInfo } from "../ui/HoverInfo";
import { Button } from "../shadcn/button";

const COLLAPSED_ROWS = 3;

function basename(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/");
  return parts[parts.length - 1] || path;
}

function Counts({
  added,
  deleted,
  available = true,
}: {
  added: number;
  deleted: number;
  available?: boolean;
}) {
  const { t } = useTranslation();
  if (!available) return <span className="text-[11px] text-text-secondary">{t("changes.untrackedStats")}</span>;
  return (
    <span className="inline-flex gap-1.5 font-mono text-[11px] leading-4">
      <span className="theme-diff-added text-[#2b7745] dark:text-green-400">+{added}</span>
      <span className="theme-diff-removed text-[#a43433] dark:text-red-400">-{deleted}</span>
    </span>
  );
}

export function EditedFilesList({ files, onOpenChanges, onUndoChanges, undoing = false, undone = false }: {
  files: EditedFile[];
  onOpenChanges?: () => void;
  onUndoChanges?: () => void;
  undoing?: boolean;
  undone?: boolean;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);

  if (!files || files.length === 0) return null;

  const totalAdded = files.reduce((s, f) => s + f.lines_added, 0);
  const totalDeleted = files.reduce((s, f) => s + f.lines_removed, 0);
  const foldable = files.length > COLLAPSED_ROWS;
  const rows = foldable && !expanded ? files.slice(0, COLLAPSED_ROWS) : files;

  return (
    <div className="mt-2 flex flex-col overflow-hidden rounded-2xl border border-[var(--theme-border)]">
      {/* Header */}
      <div className="flex min-h-14 items-center gap-2.5 bg-[var(--theme-elevated,var(--theme-bg))] px-3 py-2">
        <span className="grid size-[34px] flex-none place-items-center rounded-[10px] border border-[var(--theme-border)] bg-[var(--theme-bg)]">
          <FileCode size={18} className="text-[var(--theme-text-secondary)]" />
        </span>
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13px] font-medium leading-[18px] text-[var(--theme-fg)]">
            {t("chatTimeline.editedFiles", { count: files.length })}
          </span>
          <span className="flex text-[11px] leading-4 text-[var(--theme-text-secondary)]">
            <Counts added={totalAdded} deleted={totalDeleted} available={files.every(file => file.statsAvailable !== false)} />
          </span>
        </span>
        <div className="flex shrink-0 items-center gap-1.5">
          {(onUndoChanges || undone) && <Button variant="ghost" size="sm" className="h-8 gap-1.5 rounded-[10px] px-2 text-[13px]"
            disabled={undoing || undone} onClick={onUndoChanges}>
            {undone ? t("chatTimeline.undone") : t("chatTimeline.undo")}{undoing ? <LoaderCircle size={14} className="animate-spin" /> : <Undo2 size={14} />}
          </Button>}
          {onOpenChanges && <Button variant="outline" size="sm" className="h-8 rounded-full px-3 text-sm shadow-none" onClick={onOpenChanges}>{t("changes.viewChanges")}</Button>}
        </div>
      </div>

      {/* One file follows the same summary/list structure as many files. */}
      <ul className="m-0 list-none border-t border-[var(--theme-border)] px-0 pt-0 pb-[5px]">
        {rows.map((file) => (
          <li key={file.path}>
            <HoverInfo content={file.path}>
              <div className="flex w-full items-center justify-between gap-2.5 px-3.5 py-2 text-left text-xs leading-4 text-text-secondary hover:bg-hover-bg">
                <span className="flex min-w-0 flex-1">
                  <span className="truncate">{file.path.slice(0, -basename(file.path).length)}</span>
                  <span className="max-w-full shrink-0 truncate text-text-base">{basename(file.path)}</span>
                </span>
                <span className="flex flex-none">
                  <Counts added={file.lines_added} deleted={file.lines_removed} available={file.statsAvailable !== false} />
                </span>
              </div>
            </HoverInfo>
          </li>
        ))}
      </ul>

      {/* Fold toggle */}
      {foldable && (
        <Button
          variant="ghost"
          aria-expanded={expanded}
          onClick={() => setExpanded((v) => !v)}
          className="flex w-full items-center justify-start gap-1 border-t border-[var(--theme-border)] px-3 py-2.5 text-left text-[12px] leading-[18px] text-[var(--theme-text-secondary)] transition-colors hover:bg-[var(--theme-hover,rgba(0,0,0,0.04))]"
        >
          <span>
            {expanded
              ? t("changes.collapse")
              : t("chatTimeline.showMoreFiles", { count: files.length - COLLAPSED_ROWS })}
          </span>
          {expanded ? (
            <ChevronUp size={14} />
          ) : (
            <ChevronDown size={14} />
          )}
        </Button>
      )}
    </div>
  );
}
