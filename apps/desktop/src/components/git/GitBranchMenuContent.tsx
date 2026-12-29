import { ArrowDown, Check, Cloud, GitBranch as GitBranchIcon, GitMerge, Plus, Search, type LucideIcon } from "lucide-react";
import { useMemo } from "react";

import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import type { GitBranch } from "../../types";
import { Panel } from "../ui/Panel";
import { ListItem } from "../ui/ListItem";
import { MENU_LIST } from "../ui/motion";
import { MENU_ITEM_ATTR, SlidingMenuList } from "../ui/SlidingMenuList";
import { cn } from "../shadcn/utils";
/** Git 分支菜单 —— 与摘要卡片同宽同对齐（px-2 外框 + px-2.5 内容列） */
const GIT_MENU = {
  padX: "px-2",
  contentX: "px-2.5",
  searchWrap: "mx-2 mt-2",
  searchBar: "flex h-10 items-center gap-2 rounded-xl border border-border-theme px-3 text-sm text-text-secondary focus-within:border-text-secondary",
  icon: "mr-2.5 size-4 shrink-0 text-text-secondary",
  summaryCard: "flex min-h-11 items-center justify-between gap-2 px-2.5",
  section: "flex h-4 items-center text-xs font-medium leading-4 text-text-secondary",
  row: "flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-1 text-left text-sm",
  pill: "left-0 right-0 rounded-xl",
} as const;
interface GitBranchMenuContentProps {
  branches: GitBranch[];
  loading: boolean;
  busy: string | null;
  query: string;
  onQueryChange: (query: string) => void;
  currentBranch: string | null;
  additions: number;
  deletions: number;
  filesChanged: number;
  rebaseState: string | null;
  mergeState: boolean;
  operationError: string | null;
  operationResult: string | null;
  onCheckout: (branch: GitBranch) => void;
  onFetch: () => void;
  onCreateBranch: () => void;
  onOpenWorkbench?: () => void;
  className?: string;
  compact?: boolean;
  small?: boolean;
  /** 嵌套在 DropdownMenuContent 内时为 true，避免双层阴影/动效 */
  embedded?: boolean;
}
export function GitBranchMenuContent({
  branches,
  loading,
  busy,
  query,
  onQueryChange,
  currentBranch,
  additions,
  deletions,
  filesChanged,
  rebaseState,
  mergeState,
  operationError,
  operationResult,
  onCheckout,
  onFetch,
  onCreateBranch,
  onOpenWorkbench,
  className = "",
  compact = false,
  small = false,
  embedded = false,
}: GitBranchMenuContentProps) {
  const { t } = useTranslation();
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return branches;
    return branches.filter(
      (branch) =>
        branch.name.toLowerCase().includes(q) ||
        branch.subject?.toLowerCase().includes(q) ||
        branch.upstream?.toLowerCase().includes(q),
    );
  }, [branches, query]);
  const local = filtered.filter((branch) => branch.kind === "local");
  const remote = filtered.filter((branch) => branch.kind === "remote");
  const widthClass = small || compact ? "w-[308px]" : "w-[380px]";
  const listHeightClass = "max-h-[clamp(96px,calc(100dvh-300px),280px)]";
  const rowClass = GIT_MENU.row;
  const textSizeClass = "text-[13px]";
  const subTextClass = "text-xs leading-4";
  const menuRow = (extra?: string) => cn(rowClass, "min-h-[38px] text-text-base", extra);
  return (
    <Panel
      menu={!embedded}
      className={cn(`${widthClass} max-w-[calc(100vw-48px)] max-h-[calc(100dvh-24px)] space-y-1 overflow-y-auto rounded-2xl border border-border-theme shadow-none`, className)}
    >
      <div className={cn(GIT_MENU.searchWrap, GIT_MENU.searchBar)}>
        <Search aria-hidden size={16} className="order-last shrink-0" />
        <input
          value={query}
          onChange={(e) => onQueryChange(e.target.value)}
          onKeyDown={(e) => { if (e.key !== "Escape") e.stopPropagation(); }}
          placeholder={t("git.searchBranches")}
          aria-label={t("git.searchBranches")}
          className={cn(MENU_LIST.searchInput, "min-w-0 text-text-base")}
          autoFocus
        />
      </div>


      <div className={GIT_MENU.padX}>
        <div className={GIT_MENU.summaryCard}>
          <div className="flex min-w-0 flex-wrap items-center gap-x-2">
            <div className={cn("flex min-w-0 items-center font-medium text-text-base", textSizeClass)}>
              <GitBranchIcon aria-hidden size={14} className={GIT_MENU.icon} />
              <span className="truncate">{currentBranch ?? t("git.detachedHead")}</span>
              {(rebaseState || mergeState) && (
                <span className="ml-2 rounded bg-amber-100 px-1.5 py-0.5 text-[10px] text-amber-700">
                  {rebaseState ? t("git.rebasing") : t("git.merging")}
                </span>
              )}
            </div>
            <div className="truncate text-sm text-text-base">
              {filesChanged > 0 ? t("git.changedFilesCount", { count: filesChanged }) : t("git.workingTreeClean")}
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2 text-xs font-medium tabular-nums">
            <span className="rounded-full bg-green-500/15 px-2.5 py-1 text-green-800 dark:text-green-300">+{additions}</span>
            <span className="rounded-full bg-red-500/15 px-2.5 py-1 text-red-800 dark:text-red-300">-{deletions}</span>
          </div>
        </div>
        {operationError && <Message tone="error">{operationError}</Message>}
        {operationResult && <Message tone="success">{operationResult}</Message>}
      </div>
      <div className={cn(GIT_MENU.padX, listHeightClass, "overflow-y-auto overscroll-contain")}>
      <SlidingMenuList
        activeId={currentBranch ?? ""}
        pillClassName={GIT_MENU.pill}
        className="w-full space-y-1"
      >
        {loading && <div className={cn(GIT_MENU.contentX, "py-2 text-[12px] text-text-secondary")}>{t("git.loadingState")}</div>}
        {!loading && branches.length === 0 && (
          <div className={cn(GIT_MENU.contentX, "py-2 text-[12px] text-text-secondary")}>{t("git.noBranchesFound")}</div>
        )}
        <BranchSection
          title={t("git.localBranches")}
          icon={GitBranchIcon}
          branches={local}
          busy={busy}
          onCheckout={onCheckout}
          rowClass={rowClass}
          subTextClass={subTextClass}
        />
        <BranchSection
          title={t("git.remoteBranches")}
          icon={Cloud}
          branches={remote}
          busy={busy}
          onCheckout={onCheckout}
          rowClass={rowClass}
          subTextClass={subTextClass}
        />
      </SlidingMenuList>
      </div>


      <div className={cn(GIT_MENU.padX, "pb-2")}>
      <SlidingMenuList activeId="" pillClassName={GIT_MENU.pill} className="w-full space-y-1">
        <ListItem
          {...{ [MENU_ITEM_ATTR]: "fetch" }}
          sliding
          className={menuRow(busy ? "cursor-default text-text-secondary" : "cursor-pointer")}
          onClick={busy ? undefined : onFetch}
        >
          <span className="flex min-w-0 items-center">
            <ArrowDown aria-hidden size={16} className={GIT_MENU.icon} />
            {busy === "fetch" ? t("git.fetching") : t("git.fetch")}
          </span>
        </ListItem>
        <ListItem
          {...{ [MENU_ITEM_ATTR]: "create" }}
          sliding
          className={menuRow(busy ? "cursor-default text-text-secondary" : "cursor-pointer")}
          onClick={busy ? undefined : onCreateBranch}
        >
          <span className="flex min-w-0 items-center">
            <Plus aria-hidden size={14} className={GIT_MENU.icon} />
            {t("git.createAndCheckoutBranch")}
          </span>
        </ListItem>
        <ListItem
          {...{ [MENU_ITEM_ATTR]: "open-git" }}
          sliding
          className={menuRow(
            onOpenWorkbench ? "cursor-pointer text-text-base" : "cursor-default text-text-secondary",
          )}
          title={onOpenWorkbench ? t("git.openGit") : t("git.openGitUnavailable")}
          onClick={onOpenWorkbench}
        >
          <span className="flex min-w-0 items-center">
            <GitMerge aria-hidden size={16} className={GIT_MENU.icon} />
            {t("git.openGit")}
          </span>
        </ListItem>
      </SlidingMenuList>
      </div>
    </Panel>
  );
}

function BranchSection({
  title,
  icon: Icon,
  branches,
  busy,
  onCheckout,
  rowClass,
  subTextClass,
}: {
  title: string;
  icon: LucideIcon;
  branches: GitBranch[];
  busy: string | null;
  onCheckout: (branch: GitBranch) => void;
  rowClass: string;
  subTextClass: string;
}) {
  const { t } = useTranslation();
  if (branches.length === 0) return null;
  return (
    <div className="space-y-1">
      <div className={GIT_MENU.section}>
        <span>{title}</span>
      </div>
      {branches.map((branch) => {
        const disabled = !!busy || branch.current || !!branch.worktree_path;
        return (
          <ListItem
            key={branch.full_name}
            {...{ [MENU_ITEM_ATTR]: branch.name }}
            sliding
            selected={branch.current}
            className={cn(
              rowClass,
              "min-h-[46px] items-center px-1.5 text-text-base",
              branch.current && "bg-[color-mix(in_srgb,var(--theme-accent)_15%,transparent)]",
              disabled ? "cursor-default" : "cursor-pointer",
            )}
            title={branch.worktree_path ? t("git.worktreeAt", { path: branch.worktree_path }) : branch.subject ?? branch.name}
            onClick={disabled ? undefined : () => onCheckout(branch)}
          >
            <div className="flex min-w-0 items-center">
              <Icon aria-hidden size={16} className="mr-1.5 shrink-0 text-text-secondary" />
              <div className="min-w-0">
                <div className="truncate font-medium">{branch.name}</div>
                <div className={cn(subTextClass, "truncate text-text-secondary")}>
                  {branch.worktree_path ? t("git.worktreeAt", { path: branch.worktree_path }) : branch.subject ?? branch.upstream ?? ""}
                </div>
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-2 pt-0.5">
              {(branch.ahead > 0 || branch.behind > 0) && (
                <span className={cn(subTextClass, "font-medium text-text-secondary")}>
                  {formatAheadBehind(branch.ahead, branch.behind, t)}
                </span>
              )}
              {branch.current && <Check aria-hidden size={14} className="text-text-base" />}
            </div>
          </ListItem>
        );
      })}
    </div>
  );
}

function Message({ children, tone }: { children: string; tone: "error" | "success" }) {
  const cls = tone === "error" ? "bg-red-50 text-red-600" : "bg-green-50 text-green-700";
  return <div className={cn("mt-2 rounded-lg px-2.5 py-2 text-[12px]", cls)}>{children}</div>;
}
export function formatAheadBehind(ahead: number, behind: number, t: TFunction): string {
  return [
    ahead > 0 ? t("git.aheadCount", { count: ahead }) : "",
    behind > 0 ? t("git.behindCount", { count: behind }) : "",
  ]
    .filter(Boolean)
    .join(" ");
}
