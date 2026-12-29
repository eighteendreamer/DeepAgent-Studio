import { FileText, GitBranch, GitCommitHorizontal, LoaderCircle, type LucideIcon } from "lucide-react";
import { HoverInfo } from "../ui/HoverInfo";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { gitCommitDiff, gitCreateBranch, gitLog } from "../../api";
import type { GitCommitFile, GitDiff, GitLogEntry } from "../../types";
import { DiffText } from "./GitDiffViewer";
import { getGitUiSettings } from "./gitSettings";
import { GitCreateBranchDialog } from "./GitCreateBranchDialog";

interface Props {
  projectPath: string;
  onRefresh?: () => Promise<void> | void;
}

type GitLogViewCache = {
  version: 1;
  projectPath: string;
  cachedAt: number;
  entries: GitLogEntry[];
  selectedHash: string | null;
  selectedFile: string | null;
  diffCommitHash: string | null;
  diffFilePath: string | null;
  diff: GitDiff | null;
};

const GIT_LOG_VIEW_CACHE_PREFIX = "deepagent:git-log-view:";

function gitLogViewCacheKey(projectPath: string): string {
  return `${GIT_LOG_VIEW_CACHE_PREFIX}${encodeURIComponent(projectPath)}`;
}

function readGitLogViewCache(projectPath: string): GitLogViewCache | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(gitLogViewCacheKey(projectPath));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<GitLogViewCache>;
    if (parsed.version !== 1 || parsed.projectPath !== projectPath || !Array.isArray(parsed.entries)) return null;
    return parsed as GitLogViewCache;
  } catch {
    return null;
  }
}

function writeGitLogViewCache(
  projectPath: string,
  entries: GitLogEntry[],
  selectedHash: string | null,
  selectedFile: string | null,
  diff: GitDiff | null,
) {
  if (typeof window === "undefined" || entries.length === 0) return;
  try {
    window.localStorage.setItem(
      gitLogViewCacheKey(projectPath),
      JSON.stringify({
        version: 1,
        projectPath,
        cachedAt: Date.now(),
        entries,
        selectedHash,
        selectedFile,
        diffCommitHash: diff ? selectedHash : null,
        diffFilePath: diff ? selectedFile : null,
        diff,
      } satisfies GitLogViewCache),
    );
  } catch {
    // Best-effort UI cache.
  }
}

export function GitLogView({ projectPath, onRefresh }: Props) {
  const { t } = useTranslation();
  const cached = readGitLogViewCache(projectPath);
  const [entries, setEntries] = useState<GitLogEntry[]>(() => cached?.entries ?? []);
  const [selectedHash, setSelectedHash] = useState<string | null>(() => cached?.selectedHash ?? cached?.entries[0]?.full_hash ?? null);
  const [selectedFile, setSelectedFile] = useState<string | null>(() => cached?.selectedFile ?? null);
  const [diff, setDiff] = useState<GitDiff | null>(() => cached?.diff ?? null);
  const [diffMeta, setDiffMeta] = useState<{ commitHash: string; filePath: string } | null>(() =>
    cached?.diffCommitHash && cached.diffFilePath
      ? { commitHash: cached.diffCommitHash, filePath: cached.diffFilePath }
      : null,
  );
  const [loading, setLoading] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [operation, setOperation] = useState<string | null>(null);
  const [operationMessage, setOperationMessage] = useState<string | null>(null);
  const [createBranchOpen, setCreateBranchOpen] = useState(false);
  const [createBranchError, setCreateBranchError] = useState<string | null>(null);
  const [suggestedBranchName, setSuggestedBranchName] = useState("");

  const loadLog = useCallback(
    (preserveSelection: boolean) => {
      setLoading(true);
      setError(null);
      return gitLog(projectPath, 200)
        .then((next) => {
          setEntries(next);
          setSelectedHash((current) =>
            preserveSelection && current && next.some((entry) => entry.full_hash === current)
              ? current
              : next[0]?.full_hash ?? null,
          );
          setSelectedFile(null);
        })
        .catch((err) => {
          setError(err instanceof Error ? err.message : String(err));
        })
        .finally(() => {
          setLoading(false);
        });
    },
    [projectPath],
  );

  useEffect(() => {
    let cancelled = false;
    const nextCache = readGitLogViewCache(projectPath);
    if (nextCache) {
      setEntries(nextCache.entries);
      setSelectedHash(nextCache.selectedHash ?? nextCache.entries[0]?.full_hash ?? null);
      setSelectedFile(nextCache.selectedFile);
      setDiff(nextCache.diff);
      setDiffMeta(
        nextCache.diffCommitHash && nextCache.diffFilePath
          ? { commitHash: nextCache.diffCommitHash, filePath: nextCache.diffFilePath }
          : null,
      );
      setLoading(false);
      return () => {
        cancelled = true;
      };
    }
    loadLog(false).finally(() => {
      if (cancelled) return;
    });
    return () => {
      cancelled = true;
    };
  }, [loadLog]);

  useEffect(() => {
    const matchingDiff =
      diffMeta?.commitHash === selectedHash && diffMeta.filePath === selectedFile ? diff : null;
    writeGitLogViewCache(projectPath, entries, selectedHash, selectedFile, matchingDiff);
  }, [diff, diffMeta, entries, projectPath, selectedFile, selectedHash]);

  const selectedCommit = useMemo(
    () => entries.find((entry) => entry.full_hash === selectedHash) ?? entries[0] ?? null,
    [entries, selectedHash],
  );

  useEffect(() => {
    if (!selectedCommit) {
      setSelectedFile(null);
      return;
    }
    setSelectedFile((current) =>
      current && selectedCommit.files.some((file) => file.path === current)
        ? current
        : selectedCommit.files[0]?.path ?? null,
    );
  }, [selectedCommit]);

  useEffect(() => {
    if (!selectedCommit || !selectedFile) {
      setDiff(null);
      return;
    }
    const nextCache = readGitLogViewCache(projectPath);
    const cachedDiff = nextCache?.diff;
    if (
      cachedDiff &&
      selectedHash === nextCache?.diffCommitHash &&
      selectedFile === nextCache.diffFilePath &&
      cachedDiff.file_path === selectedFile &&
      selectedCommit.full_hash === selectedHash
    ) {
      setDiff(cachedDiff);
      setDiffMeta({ commitHash: selectedCommit.full_hash, filePath: selectedFile });
      setDiffLoading(false);
      return;
    }
    let cancelled = false;
    setDiff(null);
    setDiffMeta(null);
    setDiffLoading(true);
    gitCommitDiff(projectPath, selectedCommit.full_hash, selectedFile)
      .then((next) => {
        if (!cancelled) {
          setDiff(next);
          setDiffMeta({ commitHash: selectedCommit.full_hash, filePath: selectedFile });
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setDiff({
            project_path: projectPath,
            repo_root: null,
            file_path: selectedFile,
            staged: false,
            is_repo: true,
            text: err instanceof Error ? err.message : String(err),
            truncated: false,
          });
          setDiffMeta({ commitHash: selectedCommit.full_hash, filePath: selectedFile });
        }
      })
      .finally(() => {
        if (!cancelled) setDiffLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectPath, selectedCommit, selectedFile]);

  const openCreateBranchDialog = () => {
    if (!selectedCommit || operation) return;
    const settings = getGitUiSettings();
    setOperationMessage(null);
    setCreateBranchError(null);
    setSuggestedBranchName(`${settings.branchPrefix}${slugBranchName(selectedCommit.subject) || selectedCommit.hash}`);
    setCreateBranchOpen(true);
  };

  const createBranchFromCommit = async (name: string) => {
    if (!selectedCommit || operation) return;
    setOperationMessage(null);
    setCreateBranchError(null);
    setOperation("branch");
    try {
      const result = await gitCreateBranch(projectPath, name, selectedCommit.full_hash);
      if (!result.ok) throw new Error(result.stderr || result.stdout || result.command);
      setOperationMessage(t("git.logPanel.branchCreated", { name }));
      setCreateBranchOpen(false);
      await loadLog(true);
      await onRefresh?.();
    } catch (err) {
      setCreateBranchError(err instanceof Error ? err.message : String(err));
    } finally {
      setOperation(null);
    }
  };

  return (
    <div className="grid h-full min-h-0 grid-cols-1 grid-rows-[minmax(210px,40%)_minmax(300px,1fr)] gap-y-4 overflow-y-auto bg-bg-base lg:grid-cols-[min(376px,40%)_minmax(0,1fr)] lg:grid-rows-1">
      <div className="flex min-h-0 min-w-0 flex-col border-b border-border-theme lg:border-b-0 lg:border-r lg:pr-1">
        <div className="mb-3 flex h-9 shrink-0 items-center justify-between gap-2">
          <div className="flex items-center text-base font-semibold text-text-base">
            <GitCommitHorizontal aria-hidden size={16} className="sr-only" />
            {t("git.logPanel.title")}
          </div>
          <span className="text-[11px] text-text-secondary">{t("git.logPanel.commitsCount", { count: entries.length })}</span>
        </div>
        <div className="min-h-0 flex-1 space-y-1 overflow-y-auto">
          {loading ? (
            <div className="px-4 py-3 text-[13px] text-text-secondary">{t("git.logPanel.loadingLog")}</div>
          ) : error ? (
            <div className="px-4 py-3 text-[13px] text-red-500">{error}</div>
          ) : entries.length === 0 ? (
            <div className="px-4 py-3 text-[13px] text-text-secondary">{t("git.logPanel.noCommitsFound")}</div>
          ) : (
            entries.map((entry, index) => (
              <CommitRow
                key={entry.full_hash}
                entry={entry}
                index={index}
                total={entries.length}
                active={selectedCommit?.full_hash === entry.full_hash}
                onClick={() => {
                  setSelectedHash(entry.full_hash);
                  setSelectedFile(entry.files[0]?.path ?? null);
                }}
              />
            ))
          )}
        </div>
      </div>

      <div className="flex min-h-0 flex-col">
        {selectedCommit ? (
          <>
            <div className="pb-4 lg:px-5">
              <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex min-h-9 min-w-0 items-center text-base font-semibold text-text-base">
                    <span className="truncate">{selectedCommit.subject}</span>
                    <span className="ml-2 rounded-md bg-ui-tint px-1.5 py-0.5 font-mono text-[11px] text-text-secondary">
                      {selectedCommit.hash}
                    </span>
                    {selectedCommit.parents.length > 1 && (
                      <span className="ml-2 rounded bg-purple-50 px-1.5 py-0.5 text-[10px] text-purple-600">
                        {t("git.logPanel.mergeCount", { count: selectedCommit.parents.length })}
                      </span>
                    )}
                  </div>
                  <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-text-secondary">
                    <span>{selectedCommit.author_name}</span>
                    <span>{formatDate(selectedCommit.date)}</span>
                    {selectedCommit.refs.map((ref) => (
                      <span key={ref} className="rounded-md bg-ui-tint px-1.5 py-0.5 text-text-secondary">
                        {ref}
                      </span>
                    ))}
                  </div>
                  {operationMessage && (
                    <HoverInfo content={operationMessage}><div className="mt-1 max-w-full truncate text-[11px] text-text-secondary" >
                      {operationMessage}
                    </div></HoverInfo>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  <LogActionButton
                    label={t("git.logPanel.createBranch")}
                    icon={GitBranch}
                    disabled={!!operation}
                    busy={operation === "branch"}
                    onClick={openCreateBranchDialog}
                  />
                </div>
              </div>
            </div>
            <div className="grid min-h-0 flex-1 grid-rows-[auto_minmax(0,1fr)] lg:pl-5">
              <div className="max-h-[min(240px,40vh)] overflow-y-auto rounded-2xl bg-ui-tint">
                {selectedCommit.files.length === 0 ? (
                  <div className="flex min-h-[min(240px,40vh)] flex-col items-center justify-center gap-3 px-4 text-sm font-medium text-text-base">
                    <FileText aria-hidden size={22} className="text-text-secondary" />
                    {t("git.logPanel.noFileList")}
                  </div>
                ) : (
                  selectedCommit.files.map((file) => (
                    <CommitFileRow
                      key={`${selectedCommit.full_hash}:${file.path}`}
                      file={file}
                      active={file.path === selectedFile}
                      onClick={() => setSelectedFile(file.path)}
                    />
                  ))
                )}
              </div>
              {selectedCommit.files.length > 0 && <div className="min-h-0 overflow-auto bg-bg-base">
                {diffLoading ? (
                  <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">
                    {t("git.logPanel.loadingCommitDiff")}
                  </div>
                ) : diff?.text ? (
                  <DiffText text={diff.text} />
                ) : (
                  <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">
                    {t("git.logPanel.selectFile")}
                  </div>
                )}
              </div>}
            </div>
          </>
        ) : (
          <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">
            {t("git.logPanel.selectCommit")}
          </div>
        )}
      </div>

      <GitCreateBranchDialog
        open={createBranchOpen}
        title={t("git.createBranchDialog.title")}
        label={t("git.logPanel.newBranchName")}
        initialValue={suggestedBranchName}
        confirmLabel={t("git.logPanel.createBranch")}
        loading={operation === "branch"}
        error={createBranchError}
        onClose={() => {
          if (operation === "branch") return;
          setCreateBranchOpen(false);
          setCreateBranchError(null);
        }}
        onConfirm={createBranchFromCommit}
      />
    </div>
  );
}

function CommitRow({
  entry,
  index,
  total,
  active,
  onClick,
}: {
  entry: GitLogEntry;
  index: number;
  total: number;
  active: boolean;
  onClick: () => void;
}) {
  const { t } = useTranslation();
  const parentCount = entry.parents.length;
  const merge = parentCount > 1;
  return (
    <HoverInfo content={entry.subject}><button
      type="button"
      className={`grid min-h-[66px] w-full grid-cols-[28px_minmax(0,1fr)] items-center rounded-xl px-2 py-2 text-left transition-colors ${
        active ? "bg-hover-bg text-text-base" : "text-text-base hover:bg-ui-tint"
      }`}
      onClick={onClick}

    >
      <CommitGraphRail first={index === 0} last={index === total - 1} active={active} merge={merge} />
      <div className="min-w-0">
        <div className="flex min-w-0 items-center">
          <span className="truncate text-[13px] font-medium">{entry.subject}</span>
          {merge && (
            <span className="ml-1.5 shrink-0 rounded bg-purple-50 px-1.5 py-0.5 text-[10px] text-purple-600">
              {t("git.logPanel.mergeCount", { count: parentCount })}
            </span>
          )}
          {entry.refs.slice(0, 2).map((ref) => (
            <span key={ref} className="ml-1.5 shrink-0 rounded-md bg-bg-base px-1.5 py-0.5 text-xs text-text-secondary">
              {ref}
            </span>
          ))}
        </div>
        <div className="mt-0.5 flex items-center gap-2 text-[11px] text-text-secondary">
          <span className="font-mono">{entry.hash}</span>
          <span>{entry.author_name}</span>
          <span>{formatDate(entry.date)}</span>
          <span>{t("git.logPanel.filesCount", { count: entry.files.length })}</span>
        </div>
      </div>
    </button></HoverInfo>
  );
}

function CommitGraphRail({
  first,
  last,
  active,
  merge,
}: {
  first: boolean;
  last: boolean;
  active: boolean;
  merge: boolean;
}) {
  const stroke = active ? "var(--theme-accent)" : "currentColor";
  const muted = "#d1d5db";
  return (
    <div className="flex h-full items-center justify-center">
      <svg width="24" height="40" viewBox="0 0 40 40" aria-hidden="true" className="shrink-0 text-text-tertiary">
        {!first && <line x1="16" y1="0" x2="16" y2="16" stroke={muted} strokeWidth="2" />}
        {!last && <line x1="16" y1="24" x2="16" y2="40" stroke={muted} strokeWidth="2" />}
        {merge && (
          <>
            <path d="M16 20 C23 20 25 8 34 8" fill="none" stroke={muted} strokeWidth="2" />
            <path d="M16 20 C23 20 25 32 34 32" fill="none" stroke={muted} strokeWidth="2" />
            <circle cx="34" cy="8" r="2.5" fill={muted} />
            <circle cx="34" cy="32" r="2.5" fill={muted} />
          </>
        )}
        <circle cx="16" cy="20" r={active ? "5" : "4"} fill={stroke} />
        <circle cx="16" cy="20" r="7" fill="none" stroke={active ? "#bfdbfe" : "transparent"} strokeWidth="2" />
      </svg>
    </div>
  );
}

function CommitFileRow({
  file,
  active,
  onClick,
}: {
  file: GitCommitFile;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <HoverInfo content={file.old_path ? `${file.old_path} -> ${file.path}` : file.path}><button
      type="button"
      className={`flex w-full items-center justify-between gap-3 px-4 py-2 text-left text-[12px] transition-colors ${
        active ? "bg-white text-text-base shadow-sm" : "text-text-secondary hover:bg-white/70 hover:text-text-base"
      }`}
      onClick={onClick}

    >
      <div className="flex min-w-0 items-center">
        <FileText aria-hidden size={14} className="mr-2 w-4 text-text-secondary" />
        <span className="truncate">{file.path}</span>
      </div>
      <div className="flex shrink-0 items-center gap-1 text-[11px] font-medium tabular-nums">
        <span className="text-green-600">+{file.additions}</span>
        <span className="text-red-500">-{file.deletions}</span>
      </div>
    </button></HoverInfo>
  );
}

function LogActionButton({
  label,
  icon: Icon,
  disabled,
  busy,
  onClick,
}: {
  label: string;
  icon: LucideIcon;
  disabled: boolean;
  busy: boolean;
  onClick: () => void;
}) {
  const ActionIcon = busy ? LoaderCircle : Icon;
  return (
    <HoverInfo content={label}><button
      type="button"
      className="ui-button-sm inline-flex h-8 items-center bg-black/5 px-2 text-[12px] font-medium text-text-secondary transition-colors hover:bg-black/5 hover:text-text-base disabled:cursor-not-allowed disabled:opacity-50"
      disabled={disabled}
      onClick={onClick}

    >
      <ActionIcon aria-hidden size={14}
        className={`mr-1.5 ${busy ? "animate-spin" : ""}`}
      />
      {label}
    </button></HoverInfo>
  );
}

function slugBranchName(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 48);
}

function formatDate(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
