import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronUp, FileCode, Undo2, LoaderCircle } from "lucide-react";
import type { EditedFile } from "../../types";
import { Button } from "../shadcn/button";

const COLLAPSED_FILE_COUNT = 3;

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
  onOpenChanges?: (path?: string) => void;
  onUndoChanges?: () => void;
  undoing?: boolean;
  undone?: boolean;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(files.length <= COLLAPSED_FILE_COUNT);
  if (!files || files.length === 0) return null;

  const totalAdded = files.reduce((s, f) => s + f.lines_added, 0);
  const totalDeleted = files.reduce((s, f) => s + f.lines_removed, 0);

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
          {onOpenChanges && <Button variant="outline" size="sm" className="h-8 rounded-full px-3 text-sm shadow-none" onClick={() => onOpenChanges()}>{t("changes.viewChanges")}</Button>}
        </div>
      </div>

      <ul className="m-0 list-none border-t border-[var(--theme-border)] px-0 pt-0 pb-[5px]">
        {(expanded ? files : files.slice(0, COLLAPSED_FILE_COUNT)).map((file) => (
          <li key={file.path}>
            <div role={onOpenChanges ? "button" : undefined} tabIndex={onOpenChanges ? 0 : undefined}
              onClick={() => onOpenChanges?.(file.path)}
              onKeyDown={event => {
                if (onOpenChanges && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault(); onOpenChanges(file.path);
                }
              }}
              className="flex w-full items-center justify-between gap-2.5 px-3.5 py-2 text-left text-xs leading-4 text-text-secondary hover:bg-hover-bg">
                <span className="flex min-w-0 flex-1">
                  <span className="truncate">{file.path.slice(0, -basename(file.path).length)}</span>
                  <span className="max-w-full shrink-0 truncate text-text-base">{basename(file.path)}</span>
                </span>
                <span className="flex flex-none">
                  <Counts added={file.lines_added} deleted={file.lines_removed} available={file.statsAvailable !== false} />
                </span>
            </div>
          </li>
        ))}
      </ul>
      {files.length > COLLAPSED_FILE_COUNT && <Button variant="ghost" size="sm" className="h-9 justify-start gap-1.5 rounded-none border-t border-[var(--theme-border)] px-3.5 text-xs text-text-secondary"
        aria-expanded={expanded} onClick={() => setExpanded(value => !value)}>
        <span>{expanded ? t("changes.collapse") : t("chatTimeline.showMoreFiles", { count: files.length - COLLAPSED_FILE_COUNT })}</span>
        {expanded ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
      </Button>}
    </div>
  );
}
