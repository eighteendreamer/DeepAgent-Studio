import { deferredPage } from "../DeferredPage";
import type { FileAction } from "./FileOperationDialog";
import type { FileEndpoint } from "./filePanelModel";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useState } from "react";
import { FileText, Loader2, Server, Terminal, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { TerminalWorkspace, type TerminalOpenIntent } from "../terminal/TerminalWorkspace";
import { RemoteChatPanel } from "./RemoteChatPanel";
import type { TerminalViewHandle } from "../terminal/terminalViewTypes";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "../arc/resizable-panels/layout-presets";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "../shadcn/context-menu";
import { sshReadFile, sshReadFileBase64, type SshConnection } from "../../api";

const FileWorkspace = deferredPage<React.ComponentProps<typeof import("./FileWorkspace").FileWorkspace>>(
  () => import("./FileWorkspace").then(m => ({ default: m.FileWorkspace })), "remote.files.title",
);
const FileOperationDialog = deferredPage<React.ComponentProps<typeof import("./FileOperationDialog").FileOperationDialog>>(
  () => import("./FileOperationDialog").then(m => ({ default: m.FileOperationDialog })), "remote.files.title",
);
const ExternalEditorPanel = deferredPage<object>(
  () => import("./ExternalEditorPanel").then(m => ({ default: m.ExternalEditorPanel })), "remote.files.title",
);
const LocalFilePreview = deferredPage<{ initialPath: string }>(
  () => import("../plugins/FilePreviewPlugin").then(m => ({ default: m.FilePreviewPlugin })), "remote.previewLoading",
);
const PreviewBody = deferredPage<React.ComponentProps<typeof import("../plugins/FilePreviewPlugin").PreviewBody>>(
  () => import("../plugins/FilePreviewPlugin").then(m => ({ default: m.PreviewBody })), "remote.previewLoading",
);
const SyntaxHighlightedCode = deferredPage<React.ComponentProps<typeof import("../SyntaxHighlightedCode").SyntaxHighlightedCode>>(
  () => import("../SyntaxHighlightedCode").then(m => ({ default: m.SyntaxHighlightedCode })), "remote.previewLoading",
);

interface RemoteViewProps {
  connection: SshConnection;
  chatOpen?: boolean;
  onChatOpenChange?: (open: boolean) => void;
  onCloseConnection?: () => void;
}

interface FileTab {
  id: string;
  endpoint: FileEndpoint;
  path: string;
  name: string;
}

const REMOTE_BINARY_PREVIEW_MAX_BYTES = 10 * 1024 * 1024;

type FileTabState =
  | { status: "loading" }
  | { status: "loaded"; kind: "text"; content: string; truncated: boolean }
  | { status: "loaded"; kind: "binary"; blob: Blob }
  | { status: "tooLarge" }
  | { status: "error"; message: string };

const decodeBase64ToBlob = (base64: string): Blob => {
  const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
  return new Blob([bytes]);
};

const MAX_FILE_TABS = 8;

const EXT_LANGUAGE: Record<string, string> = {
  sh: "bash",
  bash: "bash",
  zsh: "bash",
  c: "c",
  h: "c",
  cpp: "cpp",
  cc: "cpp",
  hpp: "cpp",
  css: "css",
  go: "go",
  java: "java",
  js: "javascript",
  mjs: "javascript",
  json: "json",
  jsx: "jsx",
  html: "markup",
  htm: "markup",
  xml: "markup",
  md: "markup",
  py: "python",
  rs: "rust",
  sql: "sql",
  tsx: "tsx",
  ts: "typescript",
};

const languageForFile = (name: string) => {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  return EXT_LANGUAGE[ext] ?? "";
};

export function RemoteView({ connection, chatOpen, onChatOpenChange, onCloseConnection }: RemoteViewProps) {
  const { t } = useTranslation();
  const [fileAction, setFileAction] = useState<FileAction | null>(null);
  const [terminalDirectory, setTerminalDirectory] = useState<{ endpoint: FileEndpoint; path: string; token: number }>();
  const [terminalIntent, setTerminalIntent] = useState<TerminalOpenIntent>();
  const [fileTabs, setFileTabs] = useState<FileTab[]>([]);
  const [activeKey, setActiveKey] = useState<string>("terminal-1");
  const [fileStates, setFileStates] = useState<Record<string, FileTabState>>({});
  const [localChatOpen, setLocalChatOpen] = useState(true);
  const [activeTerminal, setActiveTerminal] = useState<TerminalViewHandle | null>(null);
  const effectiveChatOpen = chatOpen ?? localChatOpen;
  const setChatOpen = (open: boolean) => {
    setLocalChatOpen(open);
    onChatOpenChange?.(open);
  };

  const [filesOpened, setFilesOpened] = useState(false);
  const connectionId = connection.id;

  const addTerminalTab = (endpoint?: FileEndpoint, cwd?: string) => {
    setTerminalIntent({ token: crypto.randomUUID(), endpoint: endpoint ?? { kind: "ssh", connectionId }, cwd });
    setActiveKey("terminal-1");
  };

  const isTerminalTab = (key: string) => key.startsWith("terminal-");

  const openEndpointFile = (endpoint: FileEndpoint, path: string, name: string) => {
    const id = JSON.stringify([endpoint, path]);
    setFileTabs(prev => { if (prev.some(tab => tab.id === id)) return prev; const next = [...prev, { id, endpoint, path, name }]; return next.length > MAX_FILE_TABS ? next.slice(-MAX_FILE_TABS) : next; });
    setActiveKey(id);
    if (endpoint.kind === "local") return;
    setFileStates(prev => {
      const entries = Object.entries(prev); const next = Object.fromEntries(entries.slice(-(MAX_FILE_TABS - 1)));
      return { ...next, [id]: prev[id] ?? { status: "loading" } };
    });
  };

  useEffect(() => {
    const loadingTab = fileTabs.find(tab => fileStates[tab.id]?.status === "loading");
    if (!loadingTab || loadingTab.endpoint.kind !== "ssh") return;
    const loadingPath = loadingTab.id;
    const remoteId = loadingTab.endpoint.connectionId;
    let cancelled = false;
    const settle = (state: FileTabState) => {
      if (!cancelled) {
        setFileStates((prev) => ({ ...prev, [loadingPath]: state }));
      }
    };
    sshReadFile(remoteId, loadingTab.path)
      .then(async (result) => {
        if (!result.is_binary) {
          settle({
            status: "loaded",
            kind: "text",
            content: result.content,
            truncated: result.truncated,
          });
          return;
        }
        // 二进制（图片/PDF/office 等）：先按远端体积挡掉超限文件，再取全量字节
        if (
          result.size != null &&
          result.size > REMOTE_BINARY_PREVIEW_MAX_BYTES
        ) {
          settle({ status: "tooLarge" });
          return;
        }
        const binary = await sshReadFileBase64(remoteId, loadingTab.path);
        if (binary.truncated || !binary.data_base64) {
          settle({ status: "tooLarge" });
          return;
        }
        settle({
          status: "loaded",
          kind: "binary",
          blob: decodeBase64ToBlob(binary.data_base64),
        });
      })
      .catch((error) => {
        settle({
          status: "error",
          message: error instanceof Error ? error.message : String(error),
        });
      });
    return () => {
      cancelled = true;
    };
  }, [connectionId, fileStates, fileTabs]);

  const activeTab = fileTabs.find((tab) => tab.id === activeKey) ?? null;
  const activeState = activeTab ? fileStates[activeTab.id] : null;

  const closeTab = (path: string) => {
    setFileTabs((prev) => prev.filter((tab) => tab.id !== path));
    setFileStates((prev) => {
      const next = { ...prev };
      delete next[path];
      return next;
    });
    setActiveKey((prev) => {
      if (prev !== path) return prev;
      return "files";
    });
  };

  const tabButtonClassName = (active: boolean) =>
    `flex h-[27px] shrink-0 items-center gap-1.5 rounded-[8px] px-2 text-[12px] transition-colors ${
      active
        ? "bg-bg-base text-text-base shadow-sm"
        : "text-text-secondary hover:bg-hover-bg hover:text-text-base"
    }`;

  return (
    <ResizablePanels label={t("remoteView.workbench")} className="remote-workbench-split" overlayBelow={760}>
      <ResizablePanel id="remote-workspace" label={t("remoteView.workspace")} defaultSize={RESIZABLE_LAYOUT_PRESETS.remote.workspaceShare} minSize={360}>
        <div className="flex h-full min-h-0 w-full min-w-0 flex-col overflow-hidden">
          <div
            className="flex h-[38px] shrink-0 items-center gap-2 overflow-x-auto border-b border-border-theme px-3 [&_svg]:size-3.5 [&_svg]:stroke-[1.8]"
            data-custom-contextmenu="1"
          >
            <div className="flex min-w-0 shrink-0 items-center gap-1 rounded-[9px] bg-ui-tint-strong px-1 py-0.5">
              <Server className="ml-1 size-3.5 shrink-0 text-text-secondary" />
              <span className="max-w-[160px] truncate px-1 text-[12px] text-text-base">{connection.name}</span>
              <button
                type="button"
                aria-label={`关闭 ${connection.name}`}
                className="flex size-5 shrink-0 items-center justify-center rounded-md text-text-secondary hover:bg-hover-bg hover:text-text-base"
                onClick={() => onCloseConnection?.()}
              >
                <X className="size-3" />
              </button>
            </div>
            {fileTabs.map((tab) => (
              <ContextMenu key={tab.id}>
                <ContextMenuTrigger asChild>
                  <HoverInfo content={tab.path}><Button
                    variant={activeKey === tab.id ? "secondary" : "ghost"}
                    size="sm"
                    className={tabButtonClassName(activeKey === tab.id)}
                    onClick={() => setActiveKey(tab.id)}
                  >
                    <FileText className="h-3.5 w-3.5 shrink-0" />
                    <span className="max-w-[160px] truncate">{tab.name}</span>
                    <span
                      role="button"
                      tabIndex={-1}
                      aria-label="close"
                      className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full hover:bg-black/10"
                      onClick={(event) => {
                        event.stopPropagation();
                        closeTab(tab.id);
                      }}
                    >
                      <X className="h-3 w-3" />
                    </span>
                  </Button></HoverInfo>
                </ContextMenuTrigger>
                <ContextMenuContent>
                  <ContextMenuItem onSelect={() => closeTab(tab.id)}>
                    {t("remote.tabClose")}
                  </ContextMenuItem>
                </ContextMenuContent>
              </ContextMenu>
            ))}
            <div className="ml-auto flex shrink-0 gap-1 rounded-[9px] bg-ui-tint-strong p-0.5">
              <Button variant="ghost" size="sm" aria-pressed={activeKey === "files"} className={tabButtonClassName(activeKey === "files")} onClick={() => { setFilesOpened(true); setActiveKey("files"); }}>{t("remote.files.title")}</Button>
              <Button variant="ghost" size="sm" aria-pressed={isTerminalTab(activeKey)} className={tabButtonClassName(isTerminalTab(activeKey))} onClick={() => setActiveKey("terminal-1")}><Terminal />{t("remote.tabTerminal")}</Button>
            </div>
          </div>
          <div className="min-h-0 flex-1">
            {filesOpened && <div className="h-full" style={{ display: activeKey === "files" ? undefined : "none" }}><FileWorkspace active={activeKey === "files"} key={connection.id} connection={connection} terminalDirectory={terminalDirectory} onOpenTerminal={(endpoint, cwd) => addTerminalTab(endpoint, cwd)} onOpenFile={openEndpointFile} onAdvancedCopy={(source, destination) => setFileAction({ kind: "copy", source, destination })} onExternalEdit={(connectionId, path) => setFileAction({ kind: "editor", connectionId, path })} onExtract={(connectionId, path, directory) => setFileAction({ kind: "extract", connectionId, path, directory })} /></div>}
            <div className="h-full" style={{ display: isTerminalTab(activeKey) ? undefined : "none" }}>
              <TerminalWorkspace key={connection.id} mode="remote" highContrastText connectionId={connection.id} connectionName={connection.name} active={isTerminalTab(activeKey)} openIntent={terminalIntent} onActiveTerminal={setActiveTerminal} onDirectoryChange={(endpoint, path) => setTerminalDirectory({ endpoint, path, token: Date.now() })} />
            </div>
            {activeTab && !isTerminalTab(activeKey) && (
              <div className="flex h-full flex-col overflow-hidden">
                {activeTab.endpoint.kind === "local" && <LocalFilePreview key={activeTab.id} initialPath={activeTab.path} />}
                {activeState?.status === "loading" && (
                  <div className="flex flex-1 items-center justify-center text-text-secondary">
                    <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                    <span className="text-[13px]">{t("remote.previewLoading")}</span>
                  </div>
                )}
                {activeState?.status === "error" && (
                  <div className="flex flex-1 items-center justify-center px-8 text-center">
                    <div>
                      <div className="mb-1 text-[13px] text-red-500">
                        {t("remote.previewLoadFailed")}
                      </div>
                      <div className="text-[12px] text-text-secondary break-all">
                        {activeState.message}
                      </div>
                    </div>
                  </div>
                )}
                {activeState?.status === "tooLarge" && (
                  <div className="flex flex-1 items-center justify-center px-8 text-center">
                    <div className="text-[13px] text-text-secondary">
                      {t("remote.previewTooLarge")}
                    </div>
                  </div>
                )}
                {activeState?.status === "loaded" && activeState.kind === "text" && (
                  <>
                    {activeState.truncated && (
                      <div className="shrink-0 bg-amber-50 px-3 py-1 text-[11px] text-amber-600">
                        {t("remote.previewTruncated")}
                      </div>
                    )}
                    <div className="min-h-0 flex-1 overflow-auto p-3">
                      <SyntaxHighlightedCode
                        language={languageForFile(activeTab.name)}
                        content={activeState.content}
                        theme="light"
                      />
                    </div>
                  </>
                )}
                {activeState?.status === "loaded" && activeState.kind === "binary" && (
                  <div className="min-h-0 flex-1 overflow-hidden bg-white">
                    <PreviewBody fileBlob={activeState.blob} fileName={activeTab.name} />
                  </div>
                )}
              </div>
            )}
          </div>
          {filesOpened && <ExternalEditorPanel />}
          {fileAction && <FileOperationDialog key={JSON.stringify(fileAction)} action={fileAction} onClose={() => setFileAction(null)} />}
        </div>
      </ResizablePanel>
      <ResizablePanel id="remote-assistant" label={t("remoteView.chat")} defaultSize={RESIZABLE_LAYOUT_PRESETS.remote.assistantShare} minSize={320} overlaySize={420}
        collapsible collapsed={!effectiveChatOpen} onCollapsedChange={(collapsed) => setChatOpen(!collapsed)}>
        <RemoteChatPanel key={connection.id} connectionId={connection.id} connected terminal={activeTerminal} onClose={() => setChatOpen(false)} />
      </ResizablePanel>
    </ResizablePanels>
  );
}
