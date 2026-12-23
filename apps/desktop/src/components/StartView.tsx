import { HoverInfo } from "./ui/HoverInfo";
import { useState, useRef, useEffect, useCallback, useId, type KeyboardEvent } from "react";
import { Check, ChevronRight, ComponentIcon, Folder, Laptop, Monitor, Plus, Search } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Composer } from "./Composer";
import { stripUserMarkers } from "./chat-timeline/chatMessageMapper";
import { BalanceChip } from "./BalanceChip";
import { WorkbenchWindowActions } from "./WorkbenchWindowActions";
import { PET_DRAFT_KEY, START_DRAFT_KEY } from "../pet/command";
import type { ComposerAttachment, ComposerMention, ComposerSkillSelection, Project } from "../types";
import { openExternalUrl, sshListConnections, type SshConnection } from "../api";
import { resolveMessageTarget } from "./messageTargets";
import { BottomPanelWorkbench, useTerminalToggle } from "./BottomPanelWorkbench";
import { GitBranchChip } from "./git/GitBranchChip";
import { FloatingGitWorkbench } from "./git/GitWorkbench";
import { useGitStatus } from "../hooks/useGitStatus";
import {
  createPluginTab,
  type PluginTab,
  type PluginToolCard,
} from "./plugins/pluginRegistry";
import { usePluginAppCards } from "./plugins/usePluginAppCards";
import { message } from "./message";
import { RightSidebarWorkbench } from "./RightSidebarWorkbench";
import { MENU_LIST } from "./ui/motion";
import { cn } from "./shadcn/utils";
import { Button } from "./shadcn/button";
import { Popover, PopoverContent, PopoverTrigger } from "./shadcn/popover";
import { MorphingToolbarMenu } from "./ui/MorphingToolbarMenu";
import "./StartView.css";

const PROJECT_MAP_OPEN_EVENT = "deepagent:open-project-map";
const PROJECT_MAP_TAB_ID = "project-map";

const PICKER_LIST = "flex flex-col gap-1";
const PROJECT_ROW = cn("h-9 w-full justify-start gap-2 rounded-[10px] px-2 text-[13px] font-normal aria-pressed:font-medium", MENU_LIST.choiceFeedback);
const ENV_ROW = cn("h-auto w-full justify-between rounded-lg px-2.5 py-2 text-left font-normal", MENU_LIST.choiceFeedback);

const SSH_STATUS = {
  connected: { label: "settings.connections.online", color: "bg-green-100 text-green-700" },
  connecting: { label: "settings.connections.checking", color: "bg-yellow-100 text-yellow-700" },
  error: { label: "settings.connections.offline", color: "bg-red-100 text-red-700" },
  disconnected: { label: "settings.connections.unknown", color: "bg-sidebar-bg text-text-secondary" },
} as const;

interface Props {
  petDraft?: boolean;
  onCancelPetDraft?: () => void;
  projectName: string;
  activeProjectPath?: string | null;
  projectMapOpenSignal?: number;
  projects: Project[];
  onSelectProject: (path: string | null) => void;
  onAddProject: () => void;
  onSubmit: (
    text: string,
    attachments: ComposerAttachment[],
    envMode: "local" | "remote",
    connectionId: string | null,
    selectedSkills?: ComposerSkillSelection[],
    mentions?: ComposerMention[],
    displayText?: string,
  ) => void;
}

function ProjectChoices({ projects, activeProjectPath, onSelectProject, onAddProject }: Pick<Props,
  "projects" | "activeProjectPath" | "onSelectProject" | "onAddProject">) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const query = search.trim().toLocaleLowerCase();
  const matches = projects.filter(project => !query ||
    project.name?.toLocaleLowerCase().includes(query) || project.path.toLocaleLowerCase().includes(query));

  useEffect(() => {
    input.current?.focus({ preventScroll: true });
  }, []);

  return <div className={cn("studio-project-picker p-2", PICKER_LIST)} onKeyDown={event => {
    if (event.nativeEvent.isComposing) { event.stopPropagation(); return; }
    if (event.key === "Enter" && event.target === input.current && matches.length && query) {
      event.preventDefault();
      onSelectProject(matches[0].path);
    }
  }}>
    {projects.length > 0 && <label className="studio-picker-search">
      <Search size={16} strokeWidth={1.8} aria-hidden="true" />
      <input ref={input} placeholder={t("startView.searchProject")} aria-label={t("startView.searchProject")}
        value={search} onChange={event => setSearch(event.target.value)} />
    </label>}
    {matches.length > 0 ? <div className={cn("custom-scrollbar max-h-[200px] overflow-y-auto overscroll-contain", PICKER_LIST)}>
      {matches.map(project => <Button key={project.path} variant="ghost" aria-pressed={activeProjectPath === project.path}
        data-menu-item={project.path} className={PROJECT_ROW} onClick={() => onSelectProject(project.path)}>
        <Folder aria-hidden="true" />
        <span className="truncate">{project.name || project.path}</span>
        {activeProjectPath === project.path && <Check className="ml-auto" aria-hidden="true" />}
      </Button>)}
    </div> : query && <div role="status" className="py-3 text-center text-xs text-text-secondary">{t("startView.noMatchingProjects")}</div>}
    {projects.length > 0 && <div className="my-0.5 h-px bg-border-theme opacity-70" role="separator" />}
    <Button variant="ghost" data-menu-item="__add__" className={PROJECT_ROW} onClick={onAddProject}>
      <Plus aria-hidden="true" />
      <span className="truncate">{t("startView.addNewProject")}</span>
    </Button>
    <Button variant="ghost" data-menu-item="__none__" aria-pressed={!activeProjectPath} className={PROJECT_ROW}
      onClick={() => onSelectProject(null)}>
      <Folder aria-hidden="true" />
      <span className="truncate">{t("startView.noProject")}</span>
      {!activeProjectPath && <Check className="ml-auto" aria-hidden="true" />}
    </Button>
  </div>;
}

export function StartView({ petDraft = false, onCancelPetDraft, projectName, activeProjectPath = null, projectMapOpenSignal = 0, projects, onSelectProject, onAddProject, onSubmit }: Props) {
  const { t } = useTranslation();
  const [chatDraft, setChatDraft] = useState(() => sessionStorage.getItem(START_DRAFT_KEY) ?? "");
  const [creationDraft, setCreationDraft] = useState(() => sessionStorage.getItem(PET_DRAFT_KEY) ?? t("desktopPet.creation.draft"));
  const value = petDraft ? creationDraft : chatDraft;
  const setValue = (next: string) => {
    if (petDraft) {
      setCreationDraft(next);
      sessionStorage.setItem(PET_DRAFT_KEY, next);
    } else {
      setChatDraft(next);
      sessionStorage.setItem(START_DRAFT_KEY, next);
    }
  };
  const [isDropdownOpen, setIsDropdownOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const conversationRef = useRef<HTMLDivElement>(null);
  const [isGitMenuOpen, setIsGitMenuOpen] = useState(false);
  const [gitWorkbenchOpen, setGitWorkbenchOpen] = useState(false);
  const git = useGitStatus(activeProjectPath, undefined, { automatic: gitWorkbenchOpen });
  useEffect(() => { setGitWorkbenchOpen(false); }, [activeProjectPath]);
  const [composerOverlayCloseSignal, setComposerOverlayCloseSignal] = useState(0);
  const [isEnvDropdownOpen, setIsEnvDropdownOpen] = useState(false);
  const [envMode, setEnvMode] = useState<"local" | "remote">(() => (localStorage.getItem("envMode") as any) || "local");
  const [selectedConnectionId, setSelectedConnectionId] = useState<string | null>(
    () => localStorage.getItem("ssh_connection_id")
  );
  const [sshConnections, setSshConnections] = useState<SshConnection[]>([]);
  const [isRemoteSubmenuOpen, setIsRemoteSubmenuOpen] = useState(false);
  const remoteTrigger = useRef<HTMLButtonElement>(null);
  const projectMorphLayoutId = useId().replace(/:/g, "");
  const envMorphLayoutId = useId().replace(/:/g, "");

  const closeFooterMenus = useCallback(() => {
    setIsDropdownOpen(false);
    setIsEnvDropdownOpen(false);
    setIsRemoteSubmenuOpen(false);
    setIsGitMenuOpen(false);
  }, []);

  const closeComposerOverlays = useCallback(() => {
    setComposerOverlayCloseSignal((signal) => signal + 1);
  }, []);

  const handleTrayKeys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    const target = event.target as HTMLElement;
    const trigger = target.closest<HTMLButtonElement>("[data-toolbar-menu-trigger]");
    if (trigger && event.key === "ArrowDown") {
      event.preventDefault();
      if (trigger.ariaExpanded !== "true") trigger.click();
      return;
    }
    if (!isDropdownOpen && !isEnvDropdownOpen) return;
    if (event.key === "ArrowRight" && target === remoteTrigger.current) {
      event.preventDefault();
      if (!isRemoteSubmenuOpen) remoteTrigger.current.click();
      return;
    }
    if (isRemoteSubmenuOpen && (event.key === "ArrowLeft" || event.key === "Escape")) {
      event.preventDefault();
      event.stopPropagation();
      setIsRemoteSubmenuOpen(false);
      remoteTrigger.current?.focus({ preventScroll: true });
      return;
    }
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    // The SSH list is portalled, so move focus only within the current menu level.
    const menu = target.closest("[data-start-connections], [data-morph-panel]");
    if (!menu) return;
    const options = Array.from(menu.querySelectorAll<HTMLElement>("input, button[data-menu-item]:enabled"));
    if (!options.length) return;
    event.preventDefault();
    const index = options.indexOf(target);
    const next = event.key === "ArrowDown" ? index + 1 : index < 0 ? options.length - 1 : index - 1;
    options[(next + options.length) % options.length]?.focus();
  };

  const handleEnvModeChange = (mode: "local" | "remote") => {
    setEnvMode(mode);
    localStorage.setItem("envMode", mode);
    if (mode === "local") {
      setSelectedConnectionId(null);
      localStorage.removeItem("ssh_connection_id");
    }
  };

  const handleRemoteConnectionSelect = (connectionId: string) => {
    setEnvMode("remote");
    setSelectedConnectionId(connectionId);
    localStorage.setItem("envMode", "remote");
    localStorage.setItem("ssh_connection_id", connectionId);
    setIsEnvDropdownOpen(false);
    setIsRemoteSubmenuOpen(false);
  };

  const loadSshConnections = useCallback(() => {
    sshListConnections().then(setSshConnections).catch(() => setSshConnections([]));
  }, []);

  const [isBottomPanelOpen, setIsBottomPanelOpen] = useState(false);
  const [isRightSidebarOpen, setIsRightSidebarOpen] = useState(false);
  const [sidebarTabs, setSidebarTabs] = useState<PluginTab[]>([]);
  const [activeSidebarTabId, setActiveSidebarTabId] = useState<string>("new");
  const [bottomTabs, setBottomTabs] = useState<PluginTab[]>([]);
  const [activeBottomTabId, setActiveBottomTabId] = useState<string>("new");

  const handleOpenBottomPlugin = (c: PluginToolCard) => {
    const tabOptions =
      c.pluginAppId || c.pluginId
        ? { id: c.id ? `${c.id}-${Date.now()}` : undefined, title: c.title }
        : undefined;
    const newTab = createPluginTab(c.type, {
      activeProjectPath,
      envMode,
      selectedConnection:
        sshConnections.find((connection) => connection.id === selectedConnectionId) ?? null,
      t,
    }, tabOptions);
    setBottomTabs([...bottomTabs, newTab]);
    setActiveBottomTabId(newTab.id);
  };

  const [pluginAppCards, refreshPluginAppCards] = usePluginAppCards(isBottomPanelOpen);

  const handleToggleBottomTerminalPanel = useTerminalToggle(isBottomPanelOpen, setIsBottomPanelOpen,
    bottomTabs, activeBottomTabId, setActiveBottomTabId, handleOpenBottomPlugin, refreshPluginAppCards);

  const handleOpenSidebarPlugin = (c: PluginToolCard) => {
    const tabOptions =
      c.pluginAppId || c.pluginId
        ? { id: c.id ? `${c.id}-${Date.now()}` : undefined, title: c.title }
        : undefined;
    const newTab = createPluginTab(c.type, {
      activeProjectPath,
      envMode,
      selectedConnection:
        sshConnections.find((connection) => connection.id === selectedConnectionId) ?? null,
      t,
    }, tabOptions);
    setSidebarTabs((tabs) => [...tabs, newTab]);
    setActiveSidebarTabId(newTab.id);
  };

  const openDraftLink = (value: string) => {
    const target = resolveMessageTarget(value, activeProjectPath);
    if (!target) return message.error(t("settings.browser.invalidLink"));
    if (target.kind === "web") {
      void openExternalUrl(target.url).catch(error => message.error(String(error)));
      return;
    }
    if (envMode === "remote") return message.error(t("composer.remoteFileLink"));
    const id = "draft-file:" + target.path;
    const tab = createPluginTab("file_preview", { activeProjectPath, envMode, selectedConnection: null, t }, {
      id, filePath: target.path, fileLine: target.line, title: target.path.split("/").pop(),
    });
    setSidebarTabs(tabs => tabs.some(item => item.id === id)
      ? tabs.map(item => item.id === id ? tab : item)
      : [...tabs, tab]);
    setActiveSidebarTabId(id);
    setIsRightSidebarOpen(true);
  };

  const closeSidebarTab = (tabId: string) => {
    setSidebarTabs((tabs) => {
      const newTabs = tabs.filter((tab) => tab.id !== tabId);
      setActiveSidebarTabId((current) =>
        current === tabId ? (newTabs.length > 0 ? newTabs[newTabs.length - 1].id : "new") : current,
      );
      if (newTabs.length === 0) setIsRightSidebarOpen(false);
      return newTabs;
    });
  };

  const openProjectMapSidebar = useCallback(() => {
    setIsRightSidebarOpen(true);
    setSidebarTabs((tabs) => {
      const existingTab = tabs.find((tab) => tab.type === "project_map");
      setActiveSidebarTabId(existingTab?.id ?? PROJECT_MAP_TAB_ID);
      if (existingTab) return tabs;
      return [
        ...tabs,
        {
          id: PROJECT_MAP_TAB_ID,
          type: "project_map",
          title: t("chatView.tools.project_map", { defaultValue: "项目地图" }),
          icon: ["fas", "share-nodes"],
        },
      ];
    });
  }, [t]);

  useEffect(() => {
    if (projectMapOpenSignal > 0) openProjectMapSidebar();
  }, [openProjectMapSidebar, projectMapOpenSignal]);

  useEffect(() => {
    const onOpen = () => openProjectMapSidebar();
    window.addEventListener(PROJECT_MAP_OPEN_EVENT, onOpen);
    return () => window.removeEventListener(PROJECT_MAP_OPEN_EVENT, onOpen);
  }, [openProjectMapSidebar]);


  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        closeFooterMenus();
      }
    };
    if (isDropdownOpen || isEnvDropdownOpen || isGitMenuOpen) {
      document.addEventListener("mousedown", handleClickOutside);
    }
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, [isDropdownOpen, isEnvDropdownOpen, isGitMenuOpen, closeFooterMenus]);

  useEffect(() => {
    if (!isEnvDropdownOpen) {
      setIsRemoteSubmenuOpen(false);
      return;
    }

    loadSshConnections();
  }, [isEnvDropdownOpen, loadSshConnections]);

  useEffect(() => {
    if (envMode === "remote" || selectedConnectionId) {
      loadSshConnections();
    }
  }, [envMode, selectedConnectionId, loadSshConnections]);

  useEffect(() => {
    if (envMode !== "remote" && !selectedConnectionId && !isEnvDropdownOpen) return;

    const refreshConnections = () => {
      if (document.visibilityState === "visible") {
        loadSshConnections();
      }
    };

    refreshConnections();
    const intervalId = window.setInterval(refreshConnections, 15000);
    document.addEventListener("visibilitychange", refreshConnections);

    return () => {
      window.clearInterval(intervalId);
      document.removeEventListener("visibilitychange", refreshConnections);
    };
  }, [envMode, isEnvDropdownOpen, loadSshConnections, selectedConnectionId]);

  const selectedConnection =
    sshConnections.find((conn) => conn.id === selectedConnectionId) ?? null;
  const envLabel =
    envMode === "local"
      ? t("chatView.localMode")
      : selectedConnection
      ? `${t("chatView.remoteMode")} · ${selectedConnection.name}`
      : t("chatView.remoteMode");

  const submit = (
    attachments: ComposerAttachment[] = [],
    selectedSkills: ComposerSkillSelection[] = [],
    mentions: ComposerMention[] = [],
    displayText?: string,
  ) => {
    if (envMode === "remote" && !selectedConnectionId?.trim()) {
      message.error(t("chatView.selectSshConnection"));
      return;
    }
    onSubmit(displayText === undefined ? value : stripUserMarkers(displayText), attachments,
      envMode, selectedConnectionId, selectedSkills, mentions, displayText);
    if (petDraft) {
      setCreationDraft(t("desktopPet.creation.draft"));
      sessionStorage.removeItem(PET_DRAFT_KEY);
    } else setValue("");
  };

  return (
    <div className="w-full h-full min-w-0 overflow-hidden flex flex-col relative">
      <WorkbenchWindowActions
        isRightSidebarOpen={isRightSidebarOpen}
        onToggleRightSidebar={() => setIsRightSidebarOpen((open) => !open)}
        isBottomPanelOpen={isBottomPanelOpen}
        onToggleBottomPanel={handleToggleBottomTerminalPanel}
      />

      <BottomPanelWorkbench open={isBottomPanelOpen} onOpenChange={setIsBottomPanelOpen}
        tabs={bottomTabs} activeTabId={activeBottomTabId} onSelectTab={setActiveBottomTabId}
        onCloseTab={tabId => {
          const remaining = bottomTabs.filter(tab => tab.id !== tabId);
          setBottomTabs(remaining);
          if (activeBottomTabId === tabId) setActiveBottomTabId(remaining[remaining.length - 1]?.id ?? "new");
        }} cards={pluginAppCards} onOpenPlugin={handleOpenBottomPlugin}
        renderContext={{ activeProjectPath, envMode, selectedConnectionId }}>
      {/* Top half: main content & right sidebar */}
      <div className="relative flex flex-1 min-h-0 min-w-0 w-full overflow-hidden">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <RightSidebarWorkbench
            onToggleTerminal={handleToggleBottomTerminalPanel}
            onCloseOverlay={gitWorkbenchOpen ? () => setGitWorkbenchOpen(false) : undefined}
            onCloseBottom={isBottomPanelOpen ? () => setIsBottomPanelOpen(false) : undefined}
            open={isRightSidebarOpen}
            onOpenChange={setIsRightSidebarOpen}
            tabs={sidebarTabs}
            activeTabId={activeSidebarTabId}
            onSelectTab={setActiveSidebarTabId}
            onCloseTab={closeSidebarTab}
            onShowLauncher={() => setActiveSidebarTabId("new")}
            onSelectPlugin={handleOpenSidebarPlugin}
            renderContext={{ activeProjectPath, envMode, selectedConnectionId }}
          >
            <div ref={conversationRef} data-menu-viewport className="studio-start flex min-h-0 min-w-0 flex-1 flex-col items-center overflow-y-auto px-6">
              <div className="studio-start-stack mx-auto my-auto flex w-full max-w-[752px] shrink-0 flex-col items-center">
        <h1 data-app-surface="caption" className="mb-8 line-clamp-2 max-w-full shrink-0 text-center text-[32px] font-bold leading-10 text-text-base [overflow-wrap:anywhere]">
          {projectName ? t("startView.greeting", { projectName }) : t("startView.greetingNoProject")}
        </h1>

        {petDraft && <div className="mb-2 flex w-full items-center justify-between text-sm text-text-secondary">
          <span>{t("desktopPet.creation.title")}</span>
          <Button variant="ghost" size="sm" onClick={onCancelPetDraft}>{t("desktopPet.creation.returnToChatDraft")}</Button>
        </div>}
        <Composer key={petDraft ? "pet" : "chat"}
          onOpenUrl={openDraftLink}
          value={value} 
          onChange={setValue} 
          onSubmit={submit} 
          placeholder={t("startView.placeholder")}
          activeProjectPath={activeProjectPath}
          textareaMaxHeight={300}
          overlayCloseSignal={composerOverlayCloseSignal}
          onOverlayOpenChange={(open) => {
            if (open) closeFooterMenus();
          }}
          footer={
            <div className="studio-start-tray" ref={dropdownRef} onKeyDown={handleTrayKeys}
              onBlur={event => {
                if ((!isDropdownOpen && !isEnvDropdownOpen) || isRemoteSubmenuOpen || !event.relatedTarget) return;
                const openMenu = event.currentTarget.querySelector('.morph-menu-shell[data-state="open"]');
                if (openMenu && !openMenu.contains(event.relatedTarget)) closeFooterMenus();
              }}>
              <MorphingToolbarMenu
                panelPlacement="below"
                open={isDropdownOpen}
                onOpenChange={(next) => {
                  if (next) {
                    setIsEnvDropdownOpen(false);
                    setIsRemoteSubmenuOpen(false);
                    setIsGitMenuOpen(false);
                    closeComposerOverlays();
                  }
                  setIsDropdownOpen(next);
                }}
                layoutId={projectMorphLayoutId}
                icon={<Folder size={16} strokeWidth={1.8} />}
                label={activeProjectPath ? projectName : t("startView.noProject")}
                title={activeProjectPath ?? undefined}
                panelClassName="flex w-[300px] flex-col"
                horizontalBoundaryRef={conversationRef}
                zIndex={50}
                staggerContent={false}
              >
                <ProjectChoices projects={projects} activeProjectPath={activeProjectPath}
                  onSelectProject={path => { onSelectProject(path); setIsDropdownOpen(false); }}
                  onAddProject={() => { onAddProject(); setIsDropdownOpen(false); }} />
              </MorphingToolbarMenu>

              <MorphingToolbarMenu
                panelPlacement="below"
                open={isEnvDropdownOpen}
                onOpenChange={(next) => {
                  if (next) {
                    setIsDropdownOpen(false);
                    setIsGitMenuOpen(false);
                    closeComposerOverlays();
                  }
                  setIsEnvDropdownOpen(next);
                  if (!next) setIsRemoteSubmenuOpen(false);
                }}
                layoutId={envMorphLayoutId}
                icon={envMode === "local" ? <Laptop size={16} strokeWidth={1.8} /> : <ComponentIcon className="size-4 stroke-[1.8]" />}
                label={envLabel}
                title={envMode === "remote" ? envLabel : undefined}
                panelClassName="w-[220px] px-2 py-1.5"
                horizontalBoundaryRef={conversationRef}
                staggerContent={false}
              >
                <Popover morph={false} open={isRemoteSubmenuOpen} onOpenChange={setIsRemoteSubmenuOpen}>
                  <div className={PICKER_LIST}>
                    <Button
                      data-menu-item="local"
                      variant="ghost"
                      aria-pressed={envMode === "local"}
                      className={ENV_ROW}
                      onClick={() => {
                        handleEnvModeChange("local");
                        setIsEnvDropdownOpen(false);
                        setIsRemoteSubmenuOpen(false);
                      }}
                    >
                      <span className="flex min-w-0 items-center">
                        <Monitor className="mr-2 size-4 stroke-[1.8] shrink-0 text-text-secondary" />
                        <span className="truncate">{t("chatView.localMode")}</span>
                      </span>
                      {envMode === "local" && (
                        <Check size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
                      )}
                    </Button>

                    <PopoverTrigger
                      ref={remoteTrigger}
                      data-menu-item="remote"
                      aria-pressed={envMode === "remote"}
                      render={<Button variant="ghost" className={ENV_ROW} />}
                      openOnHover
                      delay={100}
                      closeDelay={150}
                    >
                      <span className="flex min-w-0 items-center">
                        <ComponentIcon className="mr-2 size-4 stroke-[1.8] shrink-0 text-text-secondary" />
                        <span className="truncate">{t("chatView.remoteMode")}</span>
                      </span>
                      <span className="flex shrink-0 items-center gap-2">
                        {envMode === "remote" && (
                          <Check size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
                        )}
                        <ChevronRight size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
                      </span>
                    </PopoverTrigger>
                  </div>

                  <PopoverContent
                    data-start-connections=""
                    side="right" align="start" sideOffset={14}
                    aria-label={t("chatView.existingSshConnections")}
                    className="ui-menu-surface w-[240px] max-w-[var(--available-width)] max-h-[var(--available-height)] overflow-y-auto p-2"
                    // The portalled list is inside both footer menus for outside-click handling.
                    onPointerDown={(event) => event.stopPropagation()}
                    onMouseDown={(event) => event.stopPropagation()}
                  >
                      {sshConnections.length === 0 ? (
                        <div className="rounded-lg bg-hover-bg px-2.5 py-2 text-xs text-text-secondary">
                          {t("chatView.noSshConnections")}
                        </div>
                      ) : (
                        <div className={PICKER_LIST}>
                          {sshConnections.map((conn) => {
                            const status = SSH_STATUS[conn.status];
                            return (
                              <Button
                                key={conn.id}
                                data-menu-item={conn.id}
                                aria-pressed={envMode === "remote" && selectedConnectionId === conn.id}
                                variant="ghost"
                                className={cn(ENV_ROW, "items-start")}
                                onClick={() => handleRemoteConnectionSelect(conn.id)}
                              >
                                <span className="min-w-0">
                                  <HoverInfo content={conn.name}><span className="block truncate">{conn.name}</span></HoverInfo>
                                  <span className="block break-all text-[11px] text-text-secondary">
                                    {conn.username}@{conn.host}:{conn.port}
                                  </span>
                                </span>
                                <span className="flex shrink-0 items-center gap-1.5 self-center">
                                  <span className={cn("rounded-full px-2 py-0.5 text-[10px]", status.color)}>
                                    {t(status.label)}
                                  </span>
                                  {envMode === "remote" && selectedConnectionId === conn.id && (
                                    <Check size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden="true" />
                                  )}
                                </span>
                              </Button>
                            );
                          })}
                        </div>
                      )}
                  </PopoverContent>
                </Popover>
              </MorphingToolbarMenu>

              <GitBranchChip
                projectPath={activeProjectPath}
                onOpenWorkbench={() => { setIsGitMenuOpen(false); setGitWorkbenchOpen(true); }}
                compactMenu
                className="studio-start-branch"
                open={isGitMenuOpen}
                onOpenChange={(next) => {
                  if (next) {
                    setIsDropdownOpen(false);
                    setIsEnvDropdownOpen(false);
                    setIsRemoteSubmenuOpen(false);
                    closeComposerOverlays();
                  }
                  setIsGitMenuOpen(next);
                }}
              />
              <div className="studio-start-balance">
                <BalanceChip />
              </div>
            </div>
          }
        />
      </div>
            </div>

          </RightSidebarWorkbench>
      </div>
      </div>

      </BottomPanelWorkbench>

      {gitWorkbenchOpen && activeProjectPath && <FloatingGitWorkbench key={activeProjectPath} projectPath={activeProjectPath} status={git.status} changes={git.changes} loading={git.loading} onRefresh={git.refresh} onClose={() => setGitWorkbenchOpen(false)} />}

    </div>
  );
}
