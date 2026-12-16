import { useState, useRef, useEffect, useCallback, useId } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { ComponentIcon, Monitor } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Composer } from "./Composer";
import { BalanceChip } from "./BalanceChip";
import { WorkbenchWindowActions } from "./WorkbenchWindowActions";
import { PET_DRAFT_KEY, START_DRAFT_KEY } from "../pet/command";
import type { ComposerAttachment, ComposerMention, ComposerSkillSelection, Project } from "../types";
import { openExternalUrl, sshListConnections, type SshConnection } from "../api";
import { resolveMessageTarget } from "./messageTargets";
import { BottomPanelWorkbench } from "./BottomPanelWorkbench";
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
import { MENU_ITEM_ATTR, SlidingMenuList } from "./ui/SlidingMenuList";
import { cn } from "./shadcn/utils";
import { Button } from "./shadcn/button";
import { Popover, PopoverContent, PopoverTrigger } from "./shadcn/popover";
import { MorphingToolbarMenu } from "./ui/MorphingToolbarMenu";

const PROJECT_MAP_OPEN_EVENT = "deepagent:open-project-map";
const PROJECT_MAP_TAB_ID = "project-map";

/** 项目下拉 —— 与 Git 分支菜单同宽：px-2 外框 + 药丸贴齐内容区 */
const PROJECT_MENU = {
  padX: "px-2",
  divider: "mx-2 my-1.5 h-px shrink-0 bg-border-theme opacity-[0.55]",
  searchWrap: "px-2 pb-2.5 pt-3",
  searchBar: "flex items-center text-[13px] text-text-secondary",
  icon: "mr-2 w-3.5 shrink-0 text-[13px] text-text-secondary",
  row: "flex w-full cursor-pointer items-center justify-between rounded-lg px-2.5 py-2 text-left text-[13px] text-text-base",
  pill: "left-0 right-0 rounded-lg",
} as const;

const ENV_MENU = {
  row: "relative z-[1] h-auto w-full justify-between rounded-lg px-2.5 py-2 text-left font-normal hover:bg-transparent",
  pill: "left-0 right-0 rounded-lg",
} as const;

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

  const handleToggleBottomTerminalPanel = async () => {
    if (isBottomPanelOpen) {
      setIsBottomPanelOpen(false);
    } else {
      if (!bottomTabs.some((t) => t.type === "terminal")) {
        const terminalCard = (await refreshPluginAppCards()).find((c) => c.type === "terminal");
        if (!terminalCard) {
          message.error("请先在插件页启用 Terminal");
          return;
        }
        handleOpenBottomPlugin(terminalCard);
      } else {
        const termTab = bottomTabs.find((t) => t.type === "terminal");
        if (termTab) setActiveBottomTabId(termTab.id);
      }
      setIsBottomPanelOpen(true);
    }
  };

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
    onSubmit(value, attachments, envMode, selectedConnectionId, selectedSkills, mentions, displayText);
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
            <div ref={conversationRef} className="flex flex-1 flex-col items-center justify-center min-w-0 px-8">
              <div className="flex-1 flex flex-col items-center justify-center max-w-3xl mx-auto w-full">
        <h1 data-app-surface="caption" className="mb-8 line-clamp-2 max-w-full shrink-0 text-center text-[28px] font-medium text-text-base [overflow-wrap:anywhere]">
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
            <div className="flex w-full flex-wrap items-center gap-x-4 gap-y-1 overflow-visible" ref={dropdownRef}>
              <div className="flex min-w-0 max-w-full flex-[1_1_auto] flex-wrap items-center gap-x-6 gap-y-1 overflow-visible">
              <MorphingToolbarMenu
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
                icon={<FontAwesomeIcon icon={["far", "folder"]} className="text-[13px]" />}
                label={activeProjectPath ? projectName : t("startView.noProject")}
                panelClassName="flex w-[300px] flex-col"
                horizontalBoundaryRef={conversationRef}
                zIndex={50}
                staggerContent={false}
              >
                    <div className={cn(PROJECT_MENU.searchWrap, PROJECT_MENU.searchBar)}>
                      <FontAwesomeIcon icon={["fas", "magnifying-glass"]} className={PROJECT_MENU.icon} />
                      <input
                        type="text"
                        placeholder={t("startView.searchProject")}
                        className={MENU_LIST.searchInput}
                      />
                    </div>

                    <div className={PROJECT_MENU.divider} aria-hidden />

                    <div className={cn(PROJECT_MENU.padX, "max-h-[200px] overflow-y-auto pb-0.5")}>
                      <SlidingMenuList
                        activeId={activeProjectPath ?? ""}
                        pillClassName={PROJECT_MENU.pill}
                        className="w-full"
                      >
                        {projects.map(p => (
                          <div
                            key={p.path}
                            {...{ [MENU_ITEM_ATTR]: p.path }}
                            className={cn(PROJECT_MENU.row, "relative z-[1] hover:bg-transparent")}
                            onClick={() => {
                              onSelectProject(p.path);
                              setIsDropdownOpen(false);
                            }}
                          >
                            <div className="flex min-w-0 items-center">
                              <FontAwesomeIcon icon={["far", "folder"]} className={PROJECT_MENU.icon} />
                              <span className="truncate">{p.name ?? "Untitled project"}</span>
                            </div>
                            {p.path === activeProjectPath && (
                              <FontAwesomeIcon icon={["fas", "check"]} className="ml-2 shrink-0 text-[11px] text-text-secondary" />
                            )}
                          </div>
                        ))}
                      </SlidingMenuList>
                    </div>

                    <div className={PROJECT_MENU.divider} aria-hidden />

                    <div className={cn(PROJECT_MENU.padX, "pb-2 pt-0.5")}>
                      <SlidingMenuList
                        activeId={activeProjectPath ? "" : "__none__"}
                        pillClassName={PROJECT_MENU.pill}
                        className="w-full"
                      >
                        <div
                          {...{ [MENU_ITEM_ATTR]: "__add__" }}
                          className={cn(PROJECT_MENU.row, "relative z-[1] hover:bg-transparent")}
                          onClick={() => { onAddProject(); setIsDropdownOpen(false); }}
                        >
                          <div className="flex min-w-0 items-center">
                            <FontAwesomeIcon icon={["fas", "plus"]} className={PROJECT_MENU.icon} />
                            <span className="truncate">{t("startView.addNewProject")}</span>
                          </div>
                          <FontAwesomeIcon icon={["fas", "chevron-right"]} className="ml-2 shrink-0 text-[10px] text-text-secondary" />
                        </div>
                        <div
                          {...{ [MENU_ITEM_ATTR]: "__none__" }}
                          className={cn(PROJECT_MENU.row, "relative z-[1] hover:bg-transparent")}
                          onClick={() => {
                            onSelectProject(null);
                            setIsDropdownOpen(false);
                          }}
                        >
                          <div className="flex min-w-0 items-center">
                            <FontAwesomeIcon icon={["far", "folder"]} className={PROJECT_MENU.icon} />
                            <span className="truncate">{t("startView.noProject")}</span>
                          </div>
                        </div>
                      </SlidingMenuList>
                    </div>
              </MorphingToolbarMenu>

              <MorphingToolbarMenu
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
                icon={envMode === "local" ? <Monitor className="h-3.5 w-3.5" /> : <ComponentIcon className="h-3.5 w-3.5" />}
                label={envLabel}
                panelClassName="w-[220px] px-2 py-1.5"
                horizontalBoundaryRef={conversationRef}
                staggerContent={false}
              >
                <Popover morph={false} open={isRemoteSubmenuOpen} onOpenChange={setIsRemoteSubmenuOpen}>
                  <SlidingMenuList activeId={isRemoteSubmenuOpen ? "remote" : envMode} pillClassName={ENV_MENU.pill} className="flex flex-col">
                    <Button
                      {...{ [MENU_ITEM_ATTR]: "local" }}
                      variant="ghost"
                      className={ENV_MENU.row}
                      onClick={() => {
                        handleEnvModeChange("local");
                        setIsEnvDropdownOpen(false);
                        setIsRemoteSubmenuOpen(false);
                      }}
                    >
                      <span className="flex min-w-0 items-center">
                        <Monitor className="mr-2 size-3.5 shrink-0 text-text-secondary" />
                        <span className="truncate">{t("chatView.localMode")}</span>
                      </span>
                      {envMode === "local" && (
                        <FontAwesomeIcon icon={["fas", "check"]} className="text-[11px] text-text-secondary" />
                      )}
                    </Button>

                    <PopoverTrigger
                      {...{ [MENU_ITEM_ATTR]: "remote" }}
                      render={<Button variant="ghost" className={ENV_MENU.row} />}
                      openOnHover
                      delay={100}
                      closeDelay={150}
                    >
                      <span className="flex min-w-0 items-center">
                        <ComponentIcon className="mr-2 size-3.5 shrink-0 text-text-secondary" />
                        <span className="truncate">{t("chatView.remoteMode")}</span>
                      </span>
                      <span className="flex shrink-0 items-center gap-2">
                        {envMode === "remote" && (
                          <FontAwesomeIcon icon={["fas", "check"]} className="text-[11px] text-text-secondary" />
                        )}
                        <FontAwesomeIcon icon={["fas", "chevron-right"]} className="text-[10px] text-text-secondary" />
                      </span>
                    </PopoverTrigger>
                  </SlidingMenuList>

                  <PopoverContent
                    side="right" align="start" sideOffset={14}
                    aria-label={t("chatView.existingSshConnections")}
                    className="ui-menu-surface w-[240px] max-w-[var(--available-width)] max-h-[var(--available-height)] overflow-y-auto p-2"
                    // The portalled list is inside both footer menus for outside-click handling.
                    onMouseDown={(event) => event.stopPropagation()}
                  >
                      {sshConnections.length === 0 ? (
                        <div className="rounded-lg bg-hover-bg px-2.5 py-2 text-xs text-text-secondary">
                          {t("chatView.noSshConnections")}
                        </div>
                      ) : (
                        <SlidingMenuList
                          activeId={envMode === "remote" ? selectedConnectionId ?? "" : ""}
                          pillClassName={ENV_MENU.pill}
                        >
                          {sshConnections.map((conn) => {
                            const status = SSH_STATUS[conn.status];
                            return (
                              <Button
                                key={conn.id}
                                {...{ [MENU_ITEM_ATTR]: conn.id }}
                                variant="ghost"
                                className={cn(ENV_MENU.row, "items-start")}
                                onClick={() => handleRemoteConnectionSelect(conn.id)}
                              >
                                <span className="min-w-0">
                                  <span className="block truncate" title={conn.name}>{conn.name}</span>
                                  <span className="block break-all text-[11px] text-text-secondary">
                                    {conn.username}@{conn.host}:{conn.port}
                                  </span>
                                </span>
                                <span className="flex shrink-0 items-center gap-1.5 self-center">
                                  <span className={cn("rounded-full px-2 py-0.5 text-[10px]", status.color)}>
                                    {t(status.label)}
                                  </span>
                                  {envMode === "remote" && selectedConnectionId === conn.id && (
                                    <FontAwesomeIcon icon={["fas", "check"]} className="text-[11px] text-text-secondary" />
                                  )}
                                </span>
                              </Button>
                            );
                          })}
                        </SlidingMenuList>
                      )}
                  </PopoverContent>
                </Popover>
              </MorphingToolbarMenu>

              <GitBranchChip
                projectPath={activeProjectPath}
                onOpenWorkbench={() => { setIsGitMenuOpen(false); setGitWorkbenchOpen(true); }}
                compactMenu
                className="shrink-0"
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
              </div>

              {/* Right-aligned: live DeepSeek balance chip. */}
              <div className="ml-auto shrink-0">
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
