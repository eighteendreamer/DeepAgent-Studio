import { HoverInfo } from "./ui/HoverInfo";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { useState, useEffect, useMemo, useRef } from "react";
import { VirtualList, type VirtualListPosition } from "./ui/VirtualList";
import { Archive, ArrowDownToLine, CalendarPlus, Check, ChevronDown, Clock, Ellipsis, Folder, FolderClock, FolderOpen, FolderPlus, ListOrdered, LoaderCircle, PanelLeftClose, SquarePen } from "lucide-react";
import { useTranslation } from "react-i18next";
import { motion } from "framer-motion";
import { SidebarProjectMenu } from "./SidebarProjectMenu";
import { SidebarSectionGroup } from "./SidebarSectionGroup";
import { EditProjectDialog, type EditingProject } from "./EditProjectDialog";
import { SidebarSessionMenu, type SidebarSessionActions } from "./SidebarSessionMenu";
import type { SessionMenuOptions } from "./ChatSessionMenu";
import { useSidebarPreferences } from "./sidebarPreferences";
import { partitionSidebarSessions, type SidebarSortCriterion } from "./sidebarSessions";
import { Button } from "./shadcn/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "./shadcn/collapsible";
import { Panel } from "./ui/Panel";
import { TintButton } from "./ui/TintButton";
import { PinThumbtackIcon } from "./ui/PinThumbtackIcon";
import { cn } from "./shadcn/utils";
import { AnimatedFileTree } from "./ui/animated-file-tree";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "./shadcn/dropdown-menu";
import type { Project, SessionSummary } from "../types";

const sessionKey = (session: SessionSummary) => session.id;
const PROJECT_CHAT_PREVIEW_LIMIT = 5;

interface Props {
  recentTasks?: { id: string; title: string }[];
  onOpenTask?: (id: string) => void;
  sessions: SessionSummary[];
  projects: Project[];
  activeProjectPath: string | null;
  activeId: string | null;
  newChatSelected?: boolean;
  onSelect: (id: string) => void;
  onPrepareSession?: (session: SessionSummary) => void;
  onSelectProject: (path: string | null) => void;
  onNewChat: (projectPath?: string | null) => void;
  onNewSectionChat?: (sectionId: string) => void;
  onArchiveSection?: (sectionId: string) => Promise<void>;
  onCreateProject: () => void;
  onPinSession: (id: string, pinned: boolean) => void;
  onArchiveSession: (id: string) => void;
  sessionActions?: SidebarSessionActions;
  sessionMenuOptions?: (id: string) => SessionMenuOptions;
  onArchiveAllSessions: () => void;
  onRemoveProject: (path: string) => void;
  onPinProject: (path: string, pinned: boolean) => void;
  onOpenProject: (path: string) => void;
  onOpenProjectMap: (path: string) => void;
  onEditProject: (path: string, name: string, folder: string) => Promise<void>;
  onAddProjectSection: () => void;
  onArchiveProject: (path: string, name: string) => void;
  onCollapse: () => void;
  /** Session ids with currently-running agent runs (show spinners). */
  runningSessionIds?: Set<string>;
}

function formatTimeAgo(timestamp: number, t: (key: string, options?: Record<string, unknown>) => string) {
  const diff = Date.now() - timestamp;
  const minutes = Math.floor(diff / 60000);
  if (minutes < 60) return t("sidebar.timeAgo.minutes", { count: minutes || 1 });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("sidebar.timeAgo.hours", { count: hours });
  const days = Math.floor(hours / 24);
  if (days < 7) return t("sidebar.timeAgo.days", { count: days });
  const weeks = Math.floor(days / 7);
  if (weeks < 4) return t("sidebar.timeAgo.weeks", { count: weeks });
  const months = Math.floor(days / 30);
  return t("sidebar.timeAgo.months", { count: months });
}

type SidebarOrganizeMode = "project" | "recent" | "time" | "down";
const SIDEBAR_ORGANIZE_MODES = ["project", "recent", "time", "down"] as const;
const SIDEBAR_SORT_CRITERIA = ["updated", "created"] as const;
const SIDEBAR_EXPANDED_PROJECTS_KEY = "deepagent:sidebar-expanded-projects";
const SIDEBAR_PROJECTS_COLLAPSED_KEY = "deepagent:sidebar-projects-collapsed";
const SIDEBAR_RECENT_COLLAPSED_KEY = "deepagent:sidebar-recent-collapsed";

const organizeOptions = [
  { id: "project", icon: Folder, label: "organizeByProject" },
  { id: "recent", icon: FolderClock, label: "organizeRecentProjects" },
  { id: "time", icon: ListOrdered, label: "organizeByTime" },
  { id: "down", icon: ArrowDownToLine, label: "organizeMoveDown" },
] as const;
const sortOptions = [
  { id: "created", icon: CalendarPlus, label: "sortByCreated" },
  { id: "updated", icon: Clock, label: "sortByUpdated" },
] as const;
const optionClass = "min-h-8 gap-2.5 rounded-md px-2.5 py-1.5 text-[13px] leading-5 data-[highlighted]:bg-hover-bg";

function SidebarMoreMenu({ open, onOpenChange, sort, onSort, project }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  sort: SidebarSortCriterion;
  onSort: (value: SidebarSortCriterion) => void;
  project?: { mode: SidebarOrganizeMode; onOrganize: (value: SidebarOrganizeMode) => void; onArchive: () => void };
}) {
  const { t } = useTranslation();
  const title = t(project ? "sidebar.projectOptions" : "sidebar.recentOptions");
  const sortItems = <DropdownMenuRadioGroup value={sort} aria-label={t("sidebar.sortCriteria")}>
    {sortOptions.map(({ id, icon: Icon, label }) => (
      <DropdownMenuRadioItem key={id} value={id} className={optionClass} onSelect={() => {
        project?.onOrganize("time");
        onSort(id);
      }}>
        <Icon className="size-4 shrink-0 text-text-secondary" />
        {t(`sidebar.${label}`)}
        {sort === id && <Check className="ml-auto size-3.5 shrink-0" />}
      </DropdownMenuRadioItem>
    ))}
  </DropdownMenuRadioGroup>;
  return <DropdownMenu open={open} onOpenChange={onOpenChange} modal={false}>
    <MenuTriggerOpenContext.Provider value={open}>
      <HoverInfo content={title} side="top">
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" size="icon" aria-label={title}
            className="sidebar-action-button data-[state=open]:text-text-base">
            <Ellipsis className="size-4" />
          </Button>
        </DropdownMenuTrigger>
      </HoverInfo>
    </MenuTriggerOpenContext.Provider>
    <DropdownMenuContent reveal="liquid" aria-label={title} motionTone="compact" side="bottom" align="end" sideOffset={6}
      collisionPadding={8} hideWhenDetached
      className={cn("custom-scrollbar max-w-[calc(100vw-16px)] overflow-y-auto overscroll-contain rounded-xl p-1.5 shadow-[0_6px_22px_rgba(0,0,0,0.16)]",
        project ? "w-52" : "w-44")}
      style={{ maxHeight: "var(--radix-dropdown-menu-content-available-height)" }}>
      {project ? <>
        <DropdownMenuLabel className="px-2.5 py-1 font-medium">{t("sidebar.organizeSidebar")}</DropdownMenuLabel>
        <DropdownMenuRadioGroup value={project.mode} aria-label={t("sidebar.organizeSidebar")}>
          {organizeOptions.map(({ id, icon: Icon, label }) => id === "time" ? (
            <DropdownMenuSub key={id}>
              <DropdownMenuSubTrigger className={cn(optionClass, "data-[state=open]:bg-hover-bg")}>
                <Icon className="size-4 shrink-0 text-text-secondary" />
                <span className="flex-1">{t(`sidebar.${label}`)}</span>
                {project.mode === id && <Check className="size-3.5 shrink-0" />}
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent aria-label={t("sidebar.sortCriteria")} sideOffset={12} collisionPadding={8}
                className="z-[20001] w-44 rounded-xl p-1.5">
                {sortItems}
              </DropdownMenuSubContent>
            </DropdownMenuSub>
          ) : (
            <DropdownMenuRadioItem key={id} value={id} className={optionClass} onSelect={() => project.onOrganize(id)}>
              <Icon className="size-4 shrink-0 text-text-secondary" />
              {t(`sidebar.${label}`)}
              {project.mode === id && <Check className="ml-auto size-3.5 shrink-0" />}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        <DropdownMenuSeparator className="mx-1.5" />
        <DropdownMenuItem className={optionClass} onSelect={project.onArchive}>
          <Archive className="size-4 shrink-0 text-text-secondary" />
          {t("sidebar.archiveAll")}
        </DropdownMenuItem>
      </> : <>
        <DropdownMenuLabel className="px-2.5 py-1 font-medium">{t("sidebar.organizeByTime")}</DropdownMenuLabel>
        {sortItems}
      </>}
    </DropdownMenuContent>
  </DropdownMenu>;
}

function readSidebarPreference<T extends string>(key: string, fallback: T, allowed: readonly T[]): T {
  if (typeof window === "undefined") return fallback;
  const value = window.localStorage.getItem(key);
  return allowed.includes(value as T) ? (value as T) : fallback;
}

function readExpandedProjects(): Record<string, boolean> {
  if (typeof window === "undefined") return {};
  try {
    const value = window.localStorage.getItem(SIDEBAR_EXPANDED_PROJECTS_KEY);
    if (!value) return {};
    const parsed = JSON.parse(value);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed).filter((entry): entry is [string, boolean] => typeof entry[1] === "boolean")
    );
  } catch {
    return {};
  }
}

function writeExpandedProjects(value: Record<string, boolean>) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(SIDEBAR_EXPANDED_PROJECTS_KEY, JSON.stringify(value));
}

function readProjectsCollapsed(): boolean {
  if (typeof window === "undefined") return false;
  return window.localStorage.getItem(SIDEBAR_PROJECTS_COLLAPSED_KEY) === "1";
}

function writeProjectsCollapsed(collapsed: boolean) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(SIDEBAR_PROJECTS_COLLAPSED_KEY, collapsed ? "1" : "0");
}

function readRecentCollapsed(): boolean {
  if (typeof window === "undefined") return false;
  return window.localStorage.getItem(SIDEBAR_RECENT_COLLAPSED_KEY) === "1";
}

function writeRecentCollapsed(collapsed: boolean) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(SIDEBAR_RECENT_COLLAPSED_KEY, collapsed ? "1" : "0");
}

export function Sidebar({ recentTasks = [], onOpenTask, sessions, projects, activeProjectPath, activeId, newChatSelected, onSelect, onPrepareSession, onSelectProject, onNewChat, onNewSectionChat, onArchiveSection, onCreateProject, onPinSession, onArchiveSession, sessionActions, sessionMenuOptions, onArchiveAllSessions, onRemoveProject, onPinProject, onOpenProject, onOpenProjectMap, onEditProject, onAddProjectSection, onArchiveProject, onCollapse, runningSessionIds }: Props) {
  const { t } = useTranslation();

  const [isMoreMenuOpen, setIsMoreMenuOpen] = useState(false);
  const [isRecentMenuOpen, setIsRecentMenuOpen] = useState(false);
  const [sessionMenu, setSessionMenu] = useState<{
    id: string; position: { left: number; top: number }; open: boolean;
  } | null>(null);
  const [hoveredTreeId, setHoveredTreeId] = useState<string | null>(null);
  const menuSession = sessions.find((session) => session.id === sessionMenu?.id);
  const pinFocus = useRef<{ path: string; pinned: boolean } | null>(null);
  const [activeProjectMenu, setActiveProjectMenu] = useState<{
    project: string;
    position?: { top: number; left: number };
  } | null>(null);
  const [archiveProject, setArchiveProject] = useState<{ path: string; name: string } | null>(null);
  const [editingProject, setEditingProject] = useState<EditingProject | null>(null);
  const [removeProject, setRemoveProject] = useState<{ path: string; name: string } | null>(null);
  const [organizeMode, setOrganizeMode] = useState<SidebarOrganizeMode>(() =>
    readSidebarPreference("deepagent:sidebar-organize-mode", "project", SIDEBAR_ORGANIZE_MODES)
  );
  const [sortCriterion, setSortCriterion] = useState<SidebarSortCriterion>(() =>
    readSidebarPreference("deepagent:sidebar-sort-criterion", "updated", SIDEBAR_SORT_CRITERIA)
  );

  useEffect(() => {
    window.localStorage.setItem("deepagent:sidebar-organize-mode", organizeMode);
  }, [organizeMode]);

  useEffect(() => {
    window.localStorage.setItem("deepagent:sidebar-sort-criterion", sortCriterion);
  }, [sortCriterion]);

  const preferences = useSidebarPreferences((state) => state.preferences);
  const [collapsedSections, setCollapsedSections] = useState<Record<string, boolean>>({});
  const [sessionScroll, setSessionScroll] = useState<HTMLDivElement | null>(null);
  const listPositions = useRef(new Map<string, VirtualListPosition>());
  const sessionSortValue = (session: SessionSummary) =>
    sortCriterion === "created" ? session.created_at : session.updated_at;

  const { projectSessions, recentSessions } = useMemo(
    () => partitionSidebarSessions(sessions.filter((session) => !preferences.session_sections[session.id]), sortCriterion),
    [sessions, sortCriterion, preferences.session_sections]
  );

  // Group sessions by their project (display name). Seed the map from the real
  // projects list so projects with no sessions yet still appear.
  const groupedSessions = useMemo(() => {
    const groups: Record<string, SessionSummary[]> = {};
    for (const p of projects) {
      groups[p.name] = [];
    }
    for (const s of projectSessions) {
      const proj = s.project;
      if (!proj) continue;
      if (!groups[proj]) groups[proj] = [];
      groups[proj].push(s);
    }
    return groups;
  }, [projectSessions, projects]);

  // Map a project display name back to its path (for selecting the active one).
  const nameToPath = useMemo(() => {
    const m: Record<string, string> = {};
    for (const p of projects) m[p.name] = p.path;
    return m;
  }, [projects]);

  const projectByName = useMemo(() => {
    const m: Record<string, Project> = {};
    for (const p of projects) m[p.name] = p;
    return m;
  }, [projects]);

  const pinnedProjectNames = useMemo(() => {
    return new Set(projects.filter((p) => p.pinned).map((p) => p.name));
  }, [projects]);

  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>(() => readExpandedProjects());
  const [showAllProjectChats, setShowAllProjectChats] = useState<Record<string, boolean>>({});
  const [projectsCollapsed, setProjectsCollapsed] = useState<boolean>(readProjectsCollapsed);
  const [recentCollapsed, setRecentCollapsed] = useState<boolean>(readRecentCollapsed);

  // Default only newly discovered projects to expanded; preserve user-collapsed state across view changes.
  // During view switches the sidebar can mount before projects are loaded. Do not treat
  // that transient empty list as a signal to clear the persisted expansion map.
  useEffect(() => {
    if (projects.length === 0) return;
    setExpandedProjects((prev) => {
      let changed = false;
      const next: Record<string, boolean> = {};
      for (const p of projects) {
        if (p.name in prev) {
          next[p.name] = prev[p.name];
        } else {
          next[p.name] = true;
          changed = true;
        }
      }
      if (Object.keys(prev).some((name) => !projects.some((p) => p.name === name))) changed = true;
      if (changed) writeExpandedProjects(next);
      return next;
    });
  }, [projects]);

  const toggleProject = (proj: string) => {
    setExpandedProjects((prev) => {
      const next = { ...prev, [proj]: !prev[proj] };
      writeExpandedProjects(next);
      return next;
    });
  };

  const toggleProjectsSection = () => {
    setProjectsCollapsed((prev) => {
      const next = !prev;
      writeProjectsCollapsed(next);
      return next;
    });
  };

  const toggleRecentSection = () => {
    setRecentCollapsed((prev) => {
      const next = !prev;
      writeRecentCollapsed(next);
      return next;
    });
  };

  const projectSessionsByTime = useMemo(
    () => [...projectSessions].sort((a, b) =>
      Number(pinnedProjectNames.has(b.project ?? "")) - Number(pinnedProjectNames.has(a.project ?? ""))
    ),
    [projectSessions, pinnedProjectNames]
  );

  const sectionMembers = useMemo(() => {
    const groups = new Map<string, SessionSummary[]>();
    for (const session of sessions) {
      const id = preferences.session_sections[session.id];
      if (!id) continue;
      const members = groups.get(id);
      if (members) members.push(session);
      else groups.set(id, [session]);
    }
    return groups;
  }, [sessions, preferences.session_sections]);

  const orderProjectEntries = (entries: [string, SessionSummary[]][]) => {
    const ordered = [...entries];
    if (organizeMode === "recent") {
      ordered.sort((a, b) => {
        const aTime = Math.max(
          projectByName[a[0]]?.updated_at ?? 0,
          ...a[1].map((s) => sessionSortValue(s))
        );
        const bTime = Math.max(
          projectByName[b[0]]?.updated_at ?? 0,
          ...b[1].map((s) => sessionSortValue(s))
        );
        return bTime - aTime || a[0].localeCompare(b[0], "zh-CN");
      });
    } else if (organizeMode === "down") {
      ordered.sort((a, b) => {
        const aEmpty = a[1].filter((s) => s.title).length === 0 ? 1 : 0;
        const bEmpty = b[1].filter((s) => s.title).length === 0 ? 1 : 0;
        return aEmpty - bEmpty || a[0].localeCompare(b[0], "zh-CN");
      });
    }
    ordered.sort((a, b) => Number(pinnedProjectNames.has(b[0])) - Number(pinnedProjectNames.has(a[0])));
    return ordered;
  };

  const projectEntries =
    organizeMode === "time"
      ? []
      : orderProjectEntries(Object.entries(groupedSessions));
  const pinnedProjectEntries = projectEntries.filter(([name]) => pinnedProjectNames.has(name));
  const regularProjectEntries = projectEntries.filter(([name]) => !pinnedProjectNames.has(name));
  const pinnedRecentSessions = recentSessions.filter(session => session.pinned);
  const regularRecentSessions = recentSessions.filter(session => !session.pinned);

  const renderSessionItem = (s: SessionSummary, isTopLevel: boolean = false) => {
    const active = s.id === activeId;
    const isPinned = s.pinned;
    const isRunning = runningSessionIds?.has(s.id) ?? false;
    return (
      <div
        key={s.id}
        data-session-id={s.id}
        data-running={isRunning}
        data-tree-node={!isTopLevel || undefined}
        data-tree-active={!isTopLevel && active ? "true" : undefined}
        data-custom-contextmenu={sessionActions ? "1" : undefined}
        onMouseEnter={() => !isTopLevel && setHoveredTreeId(s.id)}
        onMouseLeave={() => !isTopLevel && setHoveredTreeId(null)}
        onContextMenu={(event) => {
          if (!sessionActions) return;
          event.preventDefault();
          event.stopPropagation();
          setActiveProjectMenu(null);
          setSessionMenu({ id: s.id, position: { left: event.clientX, top: event.clientY }, open: true });
        }}
        className={cn(
          "sidebar-session-row group/session relative flex items-center transition-colors duration-150",
          active
            ? "bg-sidebar-highlight text-text-base"
            : "text-text-base hover:bg-sidebar-highlight",
        )}
      >
        {!isTopLevel && active && (
          <motion.span
            layoutId="sidebar-project-active-session"
            className="sidebar-tree-active-pill"
            initial={{ opacity: 0, scale: 0.96 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ type: "spring", stiffness: 480, damping: 34 }}
            aria-hidden="true"
          />
        )}
        {!isTopLevel && hoveredTreeId === s.id && !active && (
          <motion.span
            layoutId="sidebar-project-hover-session"
            className="sidebar-tree-hover-pill"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            transition={{ duration: 0.14 }}
            aria-hidden="true"
          />
        )}
        <HoverInfo content={`${s.title?.trim() || t("sidebar.newChat")} · ${formatTimeAgo(s.updated_at, t)}`} side="right">
        <Button variant="ghost" onClick={() => onSelect(s.id)} aria-current={active ? "page" : undefined}
          onPointerDown={event => { if (event.button === 0) onPrepareSession?.(s); }}
          className={cn("sidebar-session-trigger min-w-0 w-full justify-start py-1.5 text-sm font-normal text-text-base hover:!bg-transparent",
            isTopLevel ? "px-2.5" : "pl-[26px] pr-2.5")}>
        <span className="sidebar-session-content flex min-w-0 flex-1 items-center gap-1.5">
          {isRunning && (
            <LoaderCircle aria-hidden="true" className="size-3 shrink-0 animate-spin text-blue-500" />
          )}
          {preferences.unread[s.id] && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-blue-500" aria-label={t("sidebar.unread")}/>}
          <span className={cn("truncate", preferences.unread[s.id] && "font-medium text-text-base")}>{s.title?.trim() || t("sidebar.newChat")}</span>
        </span>
        </Button>
        </HoverInfo>

        <div className="pointer-events-none absolute right-2 top-1/2 h-7 w-[58px] -translate-y-1/2">
          {isRunning ? (
            <span className="absolute inset-0 flex items-center justify-end text-[10px] text-blue-500 whitespace-nowrap">
              {t("sidebar.running")}
            </span>
          ) : (
            <>
              <div
                className={cn(
                  "absolute inset-0 flex items-center justify-end gap-0.5 transition-opacity duration-150",
                  "pointer-events-none opacity-0 group-hover/session:pointer-events-auto group-hover/session:opacity-100 group-focus-within/session:pointer-events-auto group-focus-within/session:opacity-100",
                )}
              >
                <HoverInfo content={isPinned ? t("sidebar.unpin") : t("sidebar.pin")}><Button variant="ghost" size="icon" aria-label={isPinned ? t("sidebar.unpin") : t("sidebar.pin")}
                  type="button"
                  onClick={(e) => { e.stopPropagation(); onPinSession(s.id, !isPinned); }}
                  className={cn(
                    "sidebar-action-button",
                    isPinned ? "text-text-base" : "text-text-secondary",
                  )}

                >
                  <PinThumbtackIcon pinned={isPinned} />
                </Button></HoverInfo>
                <HoverInfo content={t("sidebar.archive")}><Button variant="ghost" size="icon" aria-label={t("sidebar.archive")}
                  type="button"
                  onClick={(e) => { e.stopPropagation(); onArchiveSession(s.id); }}
                  className="sidebar-action-button text-text-secondary"

                >
                  <Archive className="h-4 w-4 shrink-0" />
                </Button></HoverInfo>
              </div>
            </>
          )}
        </div>
      </div>
    );
  };

  const renderSessionList = (items: SessionSummary[], group: string, topLevel = false) => {
    if (items.length <= 150) return items.map(session => renderSessionItem(session, topLevel));
    let position = listPositions.current.get(group);
    if (!position) {
      position = { filter: "", top: 0, width: 0, heights: new Map() };
      listPositions.current.set(group, position);
    }
    return <VirtualList items={items} itemKey={sessionKey} renderItem={session => renderSessionItem(session, topLevel)}
      estimatedHeight={40} itemHeight={40} position={position} scrollContainer={sessionScroll}
      label={t("sidebar.projectsAndChats")} empty={null} />;
  };

  const renderProjectGroup = (proj: string, projSessions: SessionSummary[]) => {
    const isExpanded = expandedProjects[proj];
    const projectKey = nameToPath[proj] ?? proj;
    const showAll = showAllProjectChats[projectKey] ?? false;
    const visibleSessions = showAll ? projSessions : projSessions.slice(0, PROJECT_CHAT_PREVIEW_LIMIT);
    const project = projectByName[proj];
    const isProjectPinned = project?.pinned ?? false;
    return (
      <div key={proj} className="flex flex-col">
        <div
          data-custom-contextmenu="1"
          data-tree-parent="true"
          data-tree-expanded={isExpanded}
          className={`sidebar-project-row relative flex items-center px-2.5 py-1.5 cursor-pointer hover:bg-sidebar-highlight transition-colors group/proj ${activeProjectMenu?.project === proj ? 'bg-sidebar-highlight text-text-base' : 'text-text-secondary hover:text-text-base'}`}
          data-current-project={nameToPath[proj] === activeProjectPath || undefined}
          data-actions-visible={activeProjectMenu?.project === proj || isProjectPinned}
          onContextMenu={(event) => {
            event.preventDefault();
            event.stopPropagation();
            setActiveProjectMenu({
              project: proj,
              position: { top: event.clientY, left: event.clientX },
            });
          }}
          onClick={() => {
            const path = nameToPath[proj];
            if (path) onSelectProject(path);
            toggleProject(proj);
          }}
        >
          <ChevronDown className={cn("sidebar-project-chevron mr-1.5 shrink-0", !isExpanded && "-rotate-90")} aria-hidden="true" />
          {isExpanded && projSessions.length > 0 ? <FolderOpen className="mr-2 shrink-0" /> : <Folder className="mr-2 shrink-0" />}
          <span className="sidebar-project-title truncate flex-1">{proj}</span>

          <div className={`absolute right-2 flex items-center space-x-0.5 transition-opacity ${activeProjectMenu?.project === proj || isProjectPinned ? 'opacity-100' : 'pointer-events-none opacity-0 group-hover/proj:pointer-events-auto group-hover/proj:opacity-100 group-focus-within/proj:pointer-events-auto group-focus-within/proj:opacity-100'}`}>
            <HoverInfo content={isProjectPinned ? t("sidebar.unpinProject") : t("sidebar.pinProject")}><Button variant="ghost" size="icon" aria-label={isProjectPinned ? t("sidebar.unpinProject") : t("sidebar.pinProject")}
              type="button"
              className={cn(
                "sidebar-action-button",
                isProjectPinned && "text-text-base",
              )}

              onClick={(e) => {
                e.stopPropagation();
                const path = nameToPath[proj];
                if (path) onPinProject(path, !isProjectPinned);
              }}
            >
              <PinThumbtackIcon pinned={isProjectPinned} />
            </Button></HoverInfo>
            <SidebarProjectMenu
              isPinned={isProjectPinned}
              open={activeProjectMenu?.project === proj}
              contextMenuPosition={activeProjectMenu?.project === proj ? activeProjectMenu.position : undefined}
              onOpenChange={(next) => setActiveProjectMenu(next ? { project: proj } : null)}
              onTriggerReady={(button) => {
                // Pinning moves a project between groups and remounts its opener after refresh.
                if (pinFocus.current?.path !== projectKey || pinFocus.current.pinned !== isProjectPinned) return;
                pinFocus.current = null;
                if (document.activeElement === document.body) button.focus({ preventScroll: true });
              }}
              onPin={() => {
                const path = nameToPath[proj];
                if (!path) return;
                pinFocus.current = { path, pinned: !isProjectPinned };
                onPinProject(path, !isProjectPinned);
              }}
              onOpenExplorer={() => {
                const path = nameToPath[proj];
                if (path) onOpenProject(path);
              }}
              onOpenMap={() => {
                const path = nameToPath[proj];
                if (path) onOpenProjectMap(path);
              }}
              onEdit={() => {
                const path = nameToPath[proj];
                if (path) setEditingProject({ path, name: proj });
              }}
              onAddSection={onAddProjectSection}
              onArchive={() => {
                const path = nameToPath[proj];
                if (path) setArchiveProject({ path, name: proj });
              }}
              onRemove={() => {
                const path = nameToPath[proj];
                if (path) setRemoveProject({ path, name: proj });
              }}
            />
            <HoverInfo content={t("sidebar.newChat")}><Button variant="ghost" size="icon" aria-label={t("sidebar.newChat")}
              className="sidebar-action-button"

              onClick={(e) => {
                e.stopPropagation();
                const path = nameToPath[proj];
                if (path) onNewChat(path);
              }}
            >
              <SquarePen className="size-4" />
            </Button></HoverInfo>
          </div>
        </div>
        {isExpanded && (
          <motion.div
            initial={{ opacity: 0, height: 0, y: -4 }}
            animate={{ opacity: 1, height: "auto", y: 0 }}
            transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
            className="sidebar-project-tree-children"
          >
            <AnimatedFileTree>
              {projSessions.length === 0 ? (
                <div className="sidebar-project-tree-empty">{t("sidebar.noChats")}</div>
              ) : (
                renderSessionList(visibleSessions, `project:${proj}`)
              )}
              {projSessions.length > PROJECT_CHAT_PREVIEW_LIMIT && (
                <Button variant="ghost" size="sm"
                  className="sidebar-project-tree-more h-7 w-full justify-start rounded-md pr-2.5 text-[13px] font-normal"
                  aria-expanded={showAll}
                  onClick={() => setShowAllProjectChats((prev) => ({ ...prev, [projectKey]: !prev[projectKey] }))}>
                  {showAll ? t("sidebar.showFewerChats") : t("sidebar.showAllChats")}
                </Button>
              )}
            </AnimatedFileTree>
          </motion.div>
        )}
      </div>
    );
  };

  return (
    <aside className="app-conversation-sidebar no-select" aria-label={t("sidebar.projectsAndChats")}>
      <div className="app-conversation-sidebar-header">
        <strong className="sidebar-wordmark">
          <img src="/logo.png" width={28} height={28} alt="" draggable={false} />
          <span>DeepAgent</span>
        </strong>
        <HoverInfo content={t("sidebar.collapseSidebar")}><Button variant="ghost" size="icon" className="size-7" onClick={onCollapse}
          aria-label={t("sidebar.collapseSidebar")}>
          <PanelLeftClose className="sidebar-main-icon" />
        </Button></HoverInfo>
      </div>
      <div className="sidebar-primary-action px-3">
        <Button variant="ghost" aria-current={newChatSelected ? "page" : undefined}
          className={cn("sidebar-create-button w-full justify-start gap-2 px-2.5 py-1.5 text-sm font-medium duration-150 hover:bg-sidebar-highlight hover:text-text-base",
            newChatSelected ? "bg-sidebar-highlight text-text-base" : "text-text-secondary")}
          onClick={() => onNewChat()}>
          <SquarePen className="sidebar-main-icon" />{t("sidebar.newChat")}
        </Button>
      </div>

      {/* Project / session list */}
      <div ref={setSessionScroll} className="sidebar-directory stable-scrollbar-gutter min-h-0 flex-1 overflow-y-auto pl-3 space-y-1.5 pb-3 custom-scrollbar">
        {(pinnedProjectEntries.length > 0 || pinnedRecentSessions.length > 0) && <section aria-label={t("sidebar.pinned")}>
          <div className="sidebar-section-heading mb-1 flex items-center px-2.5">{t("sidebar.pinned")}</div>
          <div className="space-y-1.5">
            {pinnedProjectEntries.map(([proj, items]) => renderProjectGroup(proj, items))}
            {renderSessionList(pinnedRecentSessions, "pinned", true)}
          </div>
        </section>}
        <Collapsible className="flex flex-col" open={!projectsCollapsed} onOpenChange={toggleProjectsSection}>
          <div
            className="sidebar-section-heading flex items-center justify-between px-2.5 mb-1.5 group cursor-pointer select-none"
          >
            <CollapsibleTrigger render={<Button variant="ghost" className="sidebar-section-trigger" />}>
              {t("sidebar.projects")}
              <ChevronDown
                className={cn("sidebar-section-chevron", projectsCollapsed && "-rotate-90")}
              />
            </CollapsibleTrigger>
            <div
              className={cn("flex shrink-0 items-center space-x-1 transition-opacity", isMoreMenuOpen ? "opacity-100" : "opacity-0 group-hover:opacity-100 focus-within:opacity-100")}
              onClick={(e) => e.stopPropagation()}
            >
              <SidebarMoreMenu open={isMoreMenuOpen} onOpenChange={setIsMoreMenuOpen}
                sort={sortCriterion} onSort={setSortCriterion}
                project={{ mode: organizeMode, onOrganize: setOrganizeMode, onArchive: onArchiveAllSessions }} />

              <HoverInfo content={t("sidebar.newProject")}><Button
                variant="ghost"
                size="icon"
                className="sidebar-action-button"
                aria-label={t("sidebar.newProject")}
                onClick={() => {
                  setIsMoreMenuOpen(false);
                  onCreateProject();
                }}
              >
                <FolderPlus className="h-4 w-4" />
              </Button></HoverInfo>
            </div>
          </div>
          <CollapsibleContent className="sidebar-section-content">
            <div className="space-y-1.5">
              {projects.length === 0 && projectEntries.length === 0 && (
                <div className="px-2.5 py-1 text-[13px] text-text-secondary">{t("sidebar.noProjects")}</div>
              )}
              {organizeMode === "time" && projectSessionsByTime.length === 0 && (
                <div className="px-2.5 py-1 text-[13px] text-text-secondary">{t("sidebar.noChats")}</div>
              )}
              {organizeMode === "time" &&
                renderSessionList(projectSessionsByTime, "time", true)}
              {regularProjectEntries.map(([proj, projSessions]) => renderProjectGroup(proj, projSessions))}
            </div>
          </CollapsibleContent>
        </Collapsible>

        <Collapsible className="flex flex-col" open={!recentCollapsed} onOpenChange={toggleRecentSection}>
          <div
            className="sidebar-section-heading flex items-center justify-between px-2.5 mb-1.5 group cursor-pointer select-none"
          >
            <CollapsibleTrigger render={<Button variant="ghost" className="sidebar-section-trigger" />}>
              {t("sidebar.recent")}
              <ChevronDown
                className={cn("sidebar-section-chevron", recentCollapsed && "-rotate-90")}
              />
            </CollapsibleTrigger>
            <div
              className={cn("flex shrink-0 items-center space-x-1 transition-opacity", isRecentMenuOpen ? "opacity-100" : "opacity-0 group-hover:opacity-100 focus-within:opacity-100")}
              onClick={(e) => e.stopPropagation()}
            >
              <SidebarMoreMenu open={isRecentMenuOpen} onOpenChange={setIsRecentMenuOpen}
                sort={sortCriterion} onSort={setSortCriterion} />
              <HoverInfo content={t("sidebar.newChat")}><Button variant="ghost" size="icon" aria-label={t("sidebar.newChat")}
                type="button"
                className="sidebar-action-button"

                onClick={() => {
                  onNewChat(null);
                }}
              >
                <SquarePen className="h-4 w-4" />
              </Button></HoverInfo>
            </div>
          </div>
          <CollapsibleContent className="sidebar-section-content">
            <div className="space-y-1.5">
              {recentTasks.map(task => <button key={task.id} type="button" data-recent-task={task.id}
                className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] hover:bg-black/5 dark:hover:bg-white/10"
                onClick={() => onOpenTask?.(task.id)}>
                <span className="flex-1 truncate">{task.title}</span>
                <Clock size={13} className="text-text-secondary" aria-label={t("sidebar.automation")} />
              </button>)}
              {!recentTasks.length && regularRecentSessions.length === 0 && (
                <div className="px-2.5 py-1 text-[13px] text-text-secondary">{t("sidebar.noChats")}</div>
              )}
              {renderSessionList(regularRecentSessions, "recent", true)}
            </div>
          </CollapsibleContent>
        </Collapsible>
        {[...preferences.sections].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)).map((section) => {
          const members = sectionMembers.get(section.id) ?? [];
          return <SidebarSectionGroup key={section.id} section={section} collapsed={!!collapsedSections[section.id]} sessionCount={members.length}
            onToggle={() => setCollapsedSections((prev) => ({ ...prev, [section.id]: !prev[section.id] }))}
            onNewChat={onNewSectionChat ? () => { setCollapsedSections((prev) => ({ ...prev, [section.id]: false })); onNewSectionChat(section.id); } : undefined}
            onArchive={onArchiveSection ? () => onArchiveSection(section.id) : undefined}
            onAddSection={onAddProjectSection}>
            {renderSessionList(members, `section:${section.id}`, true)}
          </SidebarSectionGroup>;
        })}
      </div>

      {sessionMenu && menuSession && sessionActions && (
        <SidebarSessionMenu key={menuSession.id} session={menuSession} position={sessionMenu.position}
          open={sessionMenu.open} onOpenChange={(open) => setSessionMenu((prev) => prev ? { ...prev, open } : null)}
          options={sessionMenuOptions?.(menuSession.id) ?? {}}
          actions={sessionActions} onPin={() => onPinSession(menuSession.id, !menuSession.pinned)}
          onArchive={() => onArchiveSession(menuSession.id)}/>
      )}
      <EditProjectDialog
        open={editingProject !== null}
        project={editingProject}
        onClose={() => setEditingProject(null)}
        onSave={async (name, folder) => {
          if (!editingProject) return;
          await onEditProject(editingProject.path, name, folder);
        }}
      />

      {removeProject && (
        <div className="app-modal-layer z-[100] flex items-center justify-center bg-black/20 px-4">
          <Panel menu={false} className="w-full max-w-[340px] p-5 shadow-none">
            <div className="text-[15px] font-semibold text-text-base">
              {t("sidebar.removeProjectDialog.title")}
            </div>
            <p className="mt-2 text-[13px] leading-relaxed text-text-secondary">
              {t("sidebar.removeProjectDialog.description", {
                project: removeProject.name,
              })}
            </p>
            <div className="mt-5 flex justify-end gap-2">
              <TintButton
                type="button"
                className="px-4 py-2 text-[13px]"
                onClick={() => setRemoveProject(null)}
              >
                {t("sidebar.removeProjectDialog.cancel")}
              </TintButton>
              <TintButton
                type="button"
                className="px-4 py-2 text-[13px] font-semibold"
                onClick={() => {
                  onRemoveProject(removeProject.path);
                  setRemoveProject(null);
                }}
              >
                {t("sidebar.removeProjectDialog.confirm")}
              </TintButton>
            </div>
          </Panel>
        </div>
      )}

      {archiveProject && (
        <div className="app-modal-layer z-[100] flex items-center justify-center bg-black/20 px-4">
          <Panel menu={false} className="w-full max-w-[340px] p-5 shadow-none">
            <div className="text-[15px] font-semibold text-text-base">
              {t("sidebar.archiveProjectDialog.title")}
            </div>
            <p className="mt-2 text-[13px] leading-relaxed text-text-secondary">
              {t("sidebar.archiveProjectDialog.description", {
                project: archiveProject.name,
              })}
            </p>
            <div className="mt-5 flex justify-end gap-2">
              <TintButton
                type="button"
                className="px-4 py-2 text-[13px]"
                onClick={() => setArchiveProject(null)}
              >
                {t("sidebar.archiveProjectDialog.cancel")}
              </TintButton>
              <TintButton
                type="button"
                className="px-4 py-2 text-[13px] font-semibold"
                onClick={() => {
                  onArchiveProject(archiveProject.path, archiveProject.name);
                  setArchiveProject(null);
                }}
              >
                {t("sidebar.archiveProjectDialog.confirm")}
              </TintButton>
            </div>
          </Panel>
        </div>
      )}
    </aside>
  );
}
