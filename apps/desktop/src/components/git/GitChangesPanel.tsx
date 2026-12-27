import { Check, File, ListChecks, Pencil, Sparkles, TriangleAlert, X } from "lucide-react";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type CSSProperties, type MouseEvent as ReactMouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { gitCommit, gitCommitMessageDraft, gitStage, gitUnstage } from "../../api";
import type { GitChangedFile, GitChanges } from "../../types";
import { GitDiffViewer } from "./GitDiffViewer";
import { Checkbox } from "../shadcn/checkbox";
import { getGitUiSettings } from "./gitSettings";
import { RollingNumber } from "../arc/input/input";
import { shouldReduceMotion, subscribeInteractionPreferences } from "../settings/interactionPreferences";
import styles from "./GitChangesPanel.module.css";

interface Props {
  projectPath: string;
  changes: GitChanges | null;
  loading?: boolean;
  onRefresh?: () => Promise<void> | void;
  onClose?: () => void;
}

const GROUPS = [
  { id: "conflicted", labelKey: "git.groups.conflicted", icon: TriangleAlert },
  { id: "staged", labelKey: "git.groups.staged", icon: Check },
  { id: "unstaged", labelKey: "git.groups.unstaged", icon: Pencil },
  { id: "untracked", labelKey: "git.groups.untracked", icon: File },
] as const;

const BASE_SIDEBAR_WIDTH = 320;
const WIDE_SIDEBAR_WIDTH = 344;

function defaultSidebarWidth() {
  if (typeof window !== "undefined" && window.innerWidth >= 1280) {
    return WIDE_SIDEBAR_WIDTH;
  }
  return BASE_SIDEBAR_WIDTH;
}

function SelectionCount({ label, count }: { label: string; count: number }) {
  const reduced = useSyncExternalStore(subscribeInteractionPreferences, shouldReduceMotion);
  const digits = String(count);
  const start = label.indexOf(digits);
  if (reduced || start < 0) return label;
  return <>
    <span className="sr-only">{label}</span>
    <span aria-hidden="true">
      {label.slice(0, start)}
      <RollingNumber word={digits} fast transition={{ duration: .46 * .8, ease: [.25, .5, .25, 1] }} />
      {label.slice(start + digits.length)}
    </span>
  </>;
}

export function GitChangesPanel({ projectPath, changes, loading = false, onRefresh, onClose }: Props) {
  const { t } = useTranslation();
  const [localChanges, setLocalChanges] = useState<GitChanges | null>(changes);
  const files = localChanges?.files ?? [];
  const originalSidebarWidth = useMemo(() => defaultSidebarWidth(), []);
  const minSidebarWidth = originalSidebarWidth / 2;
  const maxSidebarWidth = originalSidebarWidth;
  const [sidebarWidth, setSidebarWidth] = useState(originalSidebarWidth);
  const [selectedPath, setSelectedPath] = useState<string | null>(files[0]?.path ?? null);
  const [commitMessage, setCommitMessage] = useState("");
  const [draftSource, setDraftSource] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [operationError, setOperationError] = useState<string | null>(null);
  const [selectedPathsByCategory, setSelectedPathsByCategory] = useState<Record<string, Set<string>>>(() => ({}));
  // Loading Git status also checks files. Only animate a selection the user actually made.
  const [selectionGesture, setSelectionGesture] = useState<{ category: string; path?: string }>();
  const knownPathsByCategoryRef = useRef<Record<string, Set<string>>>({});

  useEffect(() => {
    setLocalChanges(changes);
  }, [changes]);

  useEffect(() => {
    if (files.length === 0) {
      setSelectedPath(null);
      return;
    }
    setSelectedPath((current) => (current && files.some((file) => file.path === current) ? current : files[0].path));
  }, [files]);

  const selected = useMemo(() => {
    if (!files.length) return null;
    return files.find((file) => file.path === selectedPath) ?? files[0];
  }, [files, selectedPath]);

  const totals = {
    additions: localChanges?.additions ?? 0,
    deletions: localChanges?.deletions ?? 0,
  };
  const stagedFiles = useMemo(() => files.filter((file) => file.category === "staged"), [files]);
  const filesSelectionKey = useMemo(
    () => files.map((file) => `${file.category}:${file.path}`).join("\0"),
    [files],
  );
  const selectedStagedFiles = useMemo(
    () => stagedFiles.filter((file) => selectedPathsByCategory.staged?.has(file.path)),
    [selectedPathsByCategory, stagedFiles],
  );

  useEffect(() => {
    setSelectionGesture(undefined);
    const nextKnown: Record<string, Set<string>> = {};
    for (const file of files) {
      nextKnown[file.category] ??= new Set();
      nextKnown[file.category].add(file.path);
    }
    setSelectedPathsByCategory((current) => {
      const next: Record<string, Set<string>> = {};
      for (const [category, paths] of Object.entries(nextKnown)) {
        const previousKnown = knownPathsByCategoryRef.current[category] ?? new Set<string>();
        const previousSelected = current[category] ?? new Set<string>();
        const selected = new Set([...previousSelected].filter((path) => paths.has(path)));
        for (const path of paths) {
          if (!previousKnown.has(path)) {
            selected.add(path);
          }
        }
        next[category] = selected;
      }
      return next;
    });
    knownPathsByCategoryRef.current = nextKnown;
  }, [filesSelectionKey]);

  const runOperation = async (
    action: "stage" | "unstage" | "commit",
    fn: () => Promise<{ ok: boolean; stderr: string; stdout: string }>,
    options?: {
      optimisticFiles?: GitChangedFile[];
      optimisticCategory?: "staged" | "unstaged" | "untracked";
      backgroundRefresh?: boolean;
    },
  ) => {
    setBusyAction(action);
    setOperationError(null);
    try {
      const result = await fn();
      if (!result.ok) {
        setOperationError(result.stderr || result.stdout || t("git.operationFailed", { action: t(`git.actions.${action}`) }));
        return false;
      }
      if (options?.optimisticFiles?.length && options.optimisticCategory) {
        applyOptimisticCategory(options.optimisticFiles, options.optimisticCategory);
      }
      const refresh = onRefresh?.();
      if (!options?.backgroundRefresh) {
        await refresh;
      }
      return true;
    } catch (error) {
      setOperationError(error instanceof Error ? error.message : String(error));
      return false;
    } finally {
      setBusyAction(null);
    }
  };

  const applyOptimisticCategory = (targets: GitChangedFile[], category: "staged" | "unstaged" | "untracked") => {
    const targetPaths = new Set(targets.map((file) => file.path));
    setLocalChanges((current) => {
      if (!current) return current;
      const nextFiles = current.files.map((file) =>
        targetPaths.has(file.path) ? optimisticGitFile(file, category) : file,
      );
      const totals = nextFiles.reduce(
        (sum, file) => ({
          additions: sum.additions + file.additions,
          deletions: sum.deletions + file.deletions,
        }),
        { additions: 0, deletions: 0 },
      );
      return { ...current, files: nextFiles, additions: totals.additions, deletions: totals.deletions };
    });
  };

  const stageFile = (file: GitChangedFile) =>
    runOperation("stage", () => gitStage(projectPath, [file.path]), {
      optimisticFiles: [file],
      optimisticCategory: "staged",
      backgroundRefresh: true,
    });
  const unstageFile = (file: GitChangedFile) =>
    runOperation("unstage", () => gitUnstage(projectPath, [file.path]), {
      optimisticFiles: [file],
      optimisticCategory: file.status[0] === "A" ? "untracked" : "unstaged",
      backgroundRefresh: true,
    });
  const toggleFileSelection = (category: string, path: string, selected: boolean) => {
    setSelectionGesture({ category, path });
    setSelectedPathsByCategory((current) => {
      const next = { ...current };
      const categorySelected = new Set(next[category] ?? []);
      if (selected) {
        categorySelected.add(path);
      } else {
        categorySelected.delete(path);
      }
      next[category] = categorySelected;
      return next;
    });
  };
  const toggleAllGroupFiles = (category: string, groupFiles: GitChangedFile[]) => {
    setSelectionGesture({ category });
    const paths = groupFiles.map((file) => file.path);
    setSelectedPathsByCategory((current) => ({
      ...current,
      [category]: (current[category]?.size ?? 0) === paths.length ? new Set() : new Set(paths),
    }));
  };
  const stageSelectedFiles = async (targets: GitChangedFile[]) => {
    if (targets.length === 0) {
      setOperationError(t("git.selectFilesBeforeStage"));
      return;
    }
    await runOperation("stage", () => gitStage(projectPath, targets.map((file) => file.path)), {
      optimisticFiles: targets,
      optimisticCategory: "staged",
      backgroundRefresh: true,
    });
  };
  const unstageSelectedFiles = async (targets: GitChangedFile[]) => {
    if (targets.length === 0) {
      setOperationError(t("git.selectStagedFilesBeforeUnstage"));
      return;
    }
    await runOperation("unstage", () => gitUnstage(projectPath, targets.map((file) => file.path)), {
      optimisticFiles: targets,
      optimisticCategory: targets.some((file) => file.status[0] !== "A") ? "unstaged" : "untracked",
      backgroundRefresh: true,
    });
  };

  const startSidebarResize = (event: ReactMouseEvent<HTMLDivElement>) => {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = sidebarWidth;
    const previousCursor = document.body.style.cursor;
    const previousUserSelect = document.body.style.userSelect;

    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";

    const onMouseMove = (moveEvent: MouseEvent) => {
      const nextWidth = startWidth + moveEvent.clientX - startX;
      setSidebarWidth(Math.max(minSidebarWidth, Math.min(maxSidebarWidth, nextWidth)));
    };

    const onMouseUp = () => {
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;
      document.removeEventListener("mousemove", onMouseMove);
      document.removeEventListener("mouseup", onMouseUp);
    };

    document.addEventListener("mousemove", onMouseMove);
    document.addEventListener("mouseup", onMouseUp);
  };

  const commitStaged = async () => {
    const message = commitMessage.trim();
    if (!message) {
      setOperationError(t("git.commitMessageRequired"));
      return;
    }
    if (stagedFiles.length === 0) {
      setOperationError(t("git.stageBeforeCommit"));
      return;
    }
    if (selectedStagedFiles.length === 0) {
      setOperationError(t("git.selectStagedFilesBeforeCommit"));
      return;
    }
    const selectedPaths = selectedStagedFiles.map((file) => file.path);
    if (selectedPaths.length < stagedFiles.length && selectedStagedFiles.some(hasUnstagedPart)) {
      setOperationError(t("git.selectedFileHasUnstagedChanges"));
      return;
    }
    const ok = window.confirm(t("git.commitConfirm", { count: selectedPaths.length }));
    if (!ok) return;
    const committed = await runOperation("commit", () =>
      gitCommit(projectPath, message, selectedPaths.length === stagedFiles.length ? undefined : selectedPaths),
    );
    if (committed) setCommitMessage("");
  };

  const draftCommitMessage = async () => {
    setBusyAction("draft");
    setOperationError(null);
    setDraftSource(null);
    try {
      const draft = await gitCommitMessageDraft(projectPath, getGitUiSettings().commitInstructions);
      if (draft.blocked_reason) {
        setOperationError(draft.blocked_reason);
        return;
      }
      const message = [draft.title, draft.body].filter(Boolean).join("\n\n");
      setCommitMessage(message);
      setDraftSource(draft.source);
    } catch (error) {
      setOperationError(error instanceof Error ? error.message : String(error));
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-[18px] bg-bg-base">
      <div className="flex h-9 shrink-0 items-center justify-between">
        <div className="flex min-w-0 items-center">
          <ListChecks aria-hidden size={16} className="sr-only" />
          <span className="text-base font-semibold leading-6 text-text-base">{t("git.changesTitle")}</span>
          <span className="ml-2 text-[12px] text-text-secondary">{t("git.filesCount", { count: files.length })}</span>
          <span className="ml-3 text-[12px] font-medium tabular-nums">
            <span className="text-green-600">+{totals.additions}</span>
            <span className="ml-1.5 text-red-500">-{totals.deletions}</span>
          </span>
        </div>
        {onClose && (
          <button
            type="button"
            className="inline-flex items-center justify-center h-7 w-7 rounded-md text-text-secondary hover:bg-black/5 hover:text-text-base"
            onClick={onClose}
            aria-label={t("git.closeChanges")}
          >
            <X aria-hidden size={14} />
          </button>
        )}
      </div>

      <div
        className="grid min-h-0 flex-1 grid-cols-1 grid-rows-[minmax(410px,auto)_minmax(260px,1fr)] gap-y-4 overflow-y-auto lg:grid-cols-[var(--git-sidebar-width)_20px_minmax(0,1fr)] lg:grid-rows-1 lg:gap-y-0"
        style={{ "--git-sidebar-width": `${sidebarWidth}px` } as CSSProperties}
      >
        <div className="flex min-h-0 min-w-0 flex-col gap-3">
          <div className="min-h-0 max-h-72 flex-1 overflow-x-hidden overflow-y-auto lg:max-h-none">
            {loading && files.length === 0 ? (
              <div className="px-4 py-3 text-[13px] text-text-secondary">{t("git.loadingChanges")}</div>
            ) : files.length === 0 ? (
              <div className="px-4 py-3 text-[13px] text-text-secondary">{t("git.workingTreeClean")}</div>
            ) : (
              GROUPS.map((group) => {
                const groupFiles = files.filter((file) => file.category === group.id);
                if (groupFiles.length === 0) return null;
                const selectedInGroup = groupFiles.filter((file) => selectedPathsByCategory[group.id]?.has(file.path));
                const canBatchStage = group.id === "unstaged" || group.id === "untracked";
                const canBatchUnstage = group.id === "staged";
                const GroupIcon = group.icon;
                return (
                  <div key={group.id} className="mb-4 space-y-2.5">
                    <div className="flex min-h-9 flex-wrap items-center justify-between gap-1 text-sm font-medium text-text-base">
                      <div className="flex min-w-0 items-center">
                        <GroupIcon aria-hidden size={14} className="mr-2 w-3" />
                        {t(group.labelKey)}
                        <span className="ml-1.5">{groupFiles.length}</span>
                      </div>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          className="h-8 rounded-xl px-2 text-xs text-text-secondary transition-colors hover:bg-ui-tint hover:text-text-base"
                          onClick={() => toggleAllGroupFiles(group.id, groupFiles)}
                        >
                          {selectedInGroup.length === groupFiles.length ? t("git.deselectAll") : t("git.selectAll")}
                        </button>
                        {canBatchStage && (
                          <button
                            type="button"
                            disabled={busyAction !== null || selectedInGroup.length === 0}
                            className="h-8 rounded-full bg-hover-bg px-3 text-xs text-text-base transition-colors hover:bg-ui-tint-strong disabled:opacity-50"
                            onClick={() => stageSelectedFiles(selectedInGroup)}
                          >
                            <SelectionCount label={t("git.stageSelected", { count: selectedInGroup.length })} count={selectedInGroup.length} />
                          </button>
                        )}
                        {canBatchUnstage && (
                          <button
                            type="button"
                            disabled={busyAction !== null || selectedInGroup.length === 0}
                            className="h-8 rounded-full bg-hover-bg px-3 text-xs text-text-base transition-colors hover:bg-ui-tint-strong disabled:opacity-50"
                            onClick={() => unstageSelectedFiles(selectedInGroup)}
                          >
                            <SelectionCount label={t("git.unstageSelected", { count: selectedInGroup.length })} count={selectedInGroup.length} />
                          </button>
                        )}
                      </div>
                    </div>
                    {groupFiles.map((file) => (
                      <ChangedFileRow
                        key={`${file.category}:${file.path}`}
                        file={file}
                        animateSelection={selectionGesture?.category === file.category && (!selectionGesture.path || selectionGesture.path === file.path)}
                        active={selected?.path === file.path}
                        busy={busyAction !== null}
                        checked={isSelectableChange(file) ? (selectedPathsByCategory[file.category]?.has(file.path) ?? false) : undefined}
                        onClick={() => setSelectedPath(file.path)}
                        onToggleChecked={
                          isSelectableChange(file) ? (checked) => toggleFileSelection(file.category, file.path, checked) : undefined
                        }
                        onStage={() => stageFile(file)}
                        onUnstage={() => unstageFile(file)}
                      />
                    ))}
                  </div>
                );
              })
            )}
          </div>
          <div className="rounded-2xl bg-ui-tint p-4">
            <div className="mb-3 flex items-center justify-between gap-2">
              <div className="min-w-0 text-sm font-medium text-text-base">
                {draftSource === "staged"
                  ? t("git.draftedFromStaged")
                  : draftSource === "working_tree"
                    ? t("git.draftedFromWorkingTree")
                    : t("git.commitMessage")}
              </div>
              <button
                type="button"
                disabled={busyAction !== null || files.length === 0}
                onClick={draftCommitMessage}
                className="inline-flex h-7 items-center rounded-xl px-2 text-[13px] font-medium text-text-base transition-colors hover:bg-hover-bg disabled:opacity-50"
              >
                <Sparkles aria-hidden size={14} className="mr-1.5" />
                {busyAction === "draft" ? t("git.draftingMessage") : t("git.draftMessage")}
              </button>
            </div>
            <textarea
              value={commitMessage}
              onChange={(event) => setCommitMessage(event.target.value)}
              placeholder={t("git.commitMessage")}
              className="block h-24 w-full resize-none rounded-xl border border-border-theme bg-bg-base px-3 py-2 text-sm text-text-base outline-none focus:border-text-secondary"
            />
            {operationError && (
              <div className="mt-2 rounded-md bg-red-50 px-2 py-1.5 text-[11px] text-red-600">
                {operationError}
              </div>
            )}
            <Button
              disabled={busyAction !== null || selectedStagedFiles.length === 0 || !commitMessage.trim()}
              onClick={commitStaged}
              className="mt-3 w-full"
            >
              {busyAction === "commit" ? t("git.committing") : <SelectionCount label={t("git.commitStagedFiles", { count: selectedStagedFiles.length })} count={selectedStagedFiles.length} />}
            </Button>
          </div>
        </div>

        <HoverInfo content="拖动调整宽度"><div
          className="group relative hidden min-h-0 cursor-col-resize items-center justify-center lg:flex"
          onMouseDown={startSidebarResize}
          role="separator"
          aria-orientation="vertical"
          aria-valuemin={minSidebarWidth}
          aria-valuemax={maxSidebarWidth}
          aria-valuenow={Math.round(sidebarWidth)}

        >
          <div className="h-8 w-1 rounded-full bg-transparent transition-colors group-hover:bg-text-secondary" />
        </div></HoverInfo>

        <div className="min-h-0 min-w-0 overflow-hidden">
          {selected ? (
            <GitDiffViewer projectPath={projectPath} file={selected} onRefresh={onRefresh} />
          ) : (
            <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">
              {t("git.selectFileToViewDiff")}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function ChangedFileRow({
  file,
  active,
  animateSelection,
  busy,
  checked,
  onClick,
  onToggleChecked,
  onStage,
  onUnstage,
}: {
  file: GitChangedFile;
  active: boolean;
  animateSelection: boolean;
  busy: boolean;
  checked?: boolean;
  onClick: () => void;
  onToggleChecked?: (checked: boolean) => void;
  onStage: () => void;
  onUnstage: () => void;
}) {
  const { t } = useTranslation();
  const canStage = file.category === "unstaged" || file.category === "untracked";
  const canUnstage = file.category === "staged";

  return (
    <HoverInfo content={file.old_path ? `${file.old_path} -> ${file.path}` : file.path}><div
      data-selection-feedback={animateSelection || undefined}
      className={`${styles.fileRow} group flex min-h-11 w-full items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-[13px] transition-colors ${
        active ? "bg-hover-bg text-text-base" : "text-text-base hover:bg-ui-tint"
      }`}

    >
      {onToggleChecked && (
        <Checkbox
          checked={Boolean(checked)}
          disabled={busy}
          onCheckedChange={(checked) => onToggleChecked(checked === true)}
          onClick={(event) => event.stopPropagation()}
          className={`${styles.fileCheck} mr-2 h-3.5 w-3.5`}
          aria-label={file.path}
        />
      )}
      <button type="button" className="flex min-w-0 flex-1 items-center text-left" onClick={onClick}>
        <span className={`mr-2 w-4 shrink-0 text-xs font-semibold ${statusColor(file.status)}`}>{file.status.trim() || "M"}</span>
        <span className="truncate">{file.path}</span>
      </button>
      <div className="ml-2 grid shrink-0 items-center">
        <div className={`col-start-1 row-start-1 flex items-center justify-end gap-1 text-xs font-medium tabular-nums transition-opacity ${canStage || canUnstage ? "group-hover:opacity-0 group-focus-within:opacity-0" : ""}`}>
          <span className="text-green-600">+{file.additions}</span>
          <span className="text-red-500">-{file.deletions}</span>
        </div>
        {canStage && (
          <button
            type="button"
            disabled={busy}
            onClick={onStage}
            className="pointer-events-none col-start-1 row-start-1 rounded-lg bg-bg-base px-2 py-1 text-xs text-text-base opacity-0 transition-opacity hover:bg-hover-bg disabled:cursor-not-allowed group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100"
          >
            {t("git.stage")}
          </button>
        )}
        {canUnstage && (
          <button
            type="button"
            disabled={busy}
            onClick={onUnstage}
            className="pointer-events-none col-start-1 row-start-1 rounded-lg bg-bg-base px-2 py-1 text-xs text-text-base opacity-0 transition-opacity hover:bg-hover-bg disabled:cursor-not-allowed group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100"
          >
            {t("git.unstage")}
          </button>
        )}
      </div>
    </div></HoverInfo>
  );
}

function statusColor(status: string): string {
  if (status.includes("U")) return "text-red-600";
  if (status.includes("?")) return "text-blue-600";
  if (status.includes("A")) return "text-green-600";
  if (status.includes("D")) return "text-red-500";
  if (status.includes("R")) return "text-purple-600";
  return "text-amber-600";
}

function hasUnstagedPart(file: GitChangedFile): boolean {
  return file.status.length > 1 && file.status[1] !== " ";
}

function isSelectableChange(file: GitChangedFile): boolean {
  return file.category === "staged" || file.category === "unstaged" || file.category === "untracked";
}

function optimisticGitFile(
  file: GitChangedFile,
  targetCategory: "staged" | "unstaged" | "untracked",
): GitChangedFile {
  if (targetCategory === "staged") {
    return {
      ...file,
      category: "staged",
      status: file.category === "untracked" ? "A " : `${file.status.trim()[0] || "M"} `,
    };
  }
  if (targetCategory === "untracked" || file.status[0] === "A") {
    return {
      ...file,
      category: "untracked",
      status: "??",
    };
  }
  return {
    ...file,
    category: "unstaged",
    status: ` ${file.status.trim()[0] || "M"}`,
  };
}
