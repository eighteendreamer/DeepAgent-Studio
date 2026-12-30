import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronDown, ChevronsLeft, ChevronsRight, Code2, Copy,
  Ellipsis, FileSpreadsheet, FileText, Folder, FolderOpen, Image, LoaderCircle,
  Presentation, Search, Table2, type LucideIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { openProjectInFileManager } from "../../api";
import type { ProjectFileEntry } from "../../types";
import { message as toast } from "../message";
import { useProjectFiles } from "./useProjectFiles";
import type { PluginDefinition, PluginRenderContext } from "./pluginTypes";
import { Button } from "../shadcn/button";
import { cn } from "../shadcn/utils";
import { Input } from "../shadcn/input";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { TreeView } from "../shadcn/arc/tree-view";
import { Breadcrumb, type BreadcrumbItem } from "../shadcn/arc/breadcrumb";
import { WorkspaceFilePreview } from "./WorkspaceFilePreview";
import styles from "./FilesPlugin.module.css";

interface FilesPluginProps {
  request?: PluginRenderContext["toolRequest"];
  projectPath?: string | null;
}

const fileActionClass = "hover:bg-hover-bg focus-visible:bg-hover-bg data-[state=open]:bg-hover-bg";
const FILE_TREE_COLLAPSED_KEY = "deepagent:files-plugin-tree-collapsed";
const FILE_ENHANCED_VIEW_KEY = "deepagent:files-plugin-enhanced-view";

function getPathLabel(path: string | null | undefined): string {
  if (!path) return "";
  const normalized = path.replace(/[\\/]+$/, "");
  const parts = normalized.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? normalized;
}

function formatSize(bytes: number | null | undefined): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes < 0) return "--";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}

function getStoredBool(key: string, fallback: boolean): boolean {
  if (typeof window === "undefined") return fallback;
  const value = window.localStorage.getItem(key);
  if (value == null) return fallback;
  return value === "true";
}

function fileIcon(entry: ProjectFileEntry): LucideIcon {
  if (entry.is_dir) return Folder;
  switch (entry.ext) {
    case "png":
    case "jpg":
    case "jpeg":
    case "gif":
    case "webp":
    case "bmp":
    case "svg":
      return Image;
    case "pdf":
      return FileText;
    case "docx":
      return FileText;
    case "xlsx":
      return FileSpreadsheet;
    case "pptx":
      return Presentation;
    case "csv":
    case "tsv":
      return Table2;
    case "md":
    case "markdown":
      return FileText;
    default:
      return FileText;
  }
}

export function FilesPlugin({ projectPath = null, request }: FilesPluginProps) {
  const { t } = useTranslation();
  const {
    hasProject, filter, setFilter, rootPath, treeLoading, treeError, selectedPath, setSelectedPath,
    selectedEntry, selectedIsDirectory, selectedDirectoryEntries, directoryErrors, loadingDirs,
    loadDirectory, selectEntry, previewLoading, previewError, preview, imageUrl, pdfPages, treeProps,
  } = useProjectFiles(projectPath);
  const [treeCollapsed, setTreeCollapsed] = useState<boolean>(() =>
    getStoredBool(FILE_TREE_COLLAPSED_KEY, false),
  );
  const filterRef = useRef<HTMLInputElement>(null);
  const handled = useRef<number | null>(null);
  useEffect(() => {
    if (!request || request.id === handled.current || request.action === "address") return;
    if (request.action === "search" && treeCollapsed) {
      setTreeCollapsed(false);
      return;
    }
    if (request.action === "search") {
      // The parent split removes inert in its layout effect when opening.
      const frame = requestAnimationFrame(() => {
        handled.current = request.id;
        filterRef.current?.focus();
        filterRef.current?.select();
      });
      return () => cancelAnimationFrame(frame);
    }
    handled.current = request.id;
    setTreeCollapsed(request.action === "toggleTree" && !treeCollapsed);
  }, [request, treeCollapsed]);
  const [enhancedViewEnabled, setEnhancedViewEnabled] = useState<boolean>(() =>
    getStoredBool(FILE_ENHANCED_VIEW_KEY, true),
  );

  useEffect(() => {
    window.localStorage.setItem(FILE_TREE_COLLAPSED_KEY, String(treeCollapsed));
  }, [treeCollapsed]);

  useEffect(() => {
    window.localStorage.setItem(FILE_ENHANCED_VIEW_KEY, String(enhancedViewEnabled));
  }, [enhancedViewEnabled]);

  const projectLabel = useMemo(() => {
    return getPathLabel(rootPath ?? projectPath ?? "") || t("chatView.tools.files");
  }, [projectPath, rootPath, t]);

  const selectedRelPath = selectedEntry?.rel_path ?? "";
  const selectedOpenPath = selectedPath ?? rootPath;
  const directoryStats = useMemo(() => {
    const dirs = selectedDirectoryEntries.filter((entry) => entry.is_dir).length;
    const files = selectedDirectoryEntries.filter((entry) => !entry.is_dir).length;
    return { dirs, files };
  }, [selectedDirectoryEntries]);

  if (!hasProject) {
    return (
      <div className={cn(styles.workspace, "grid h-full place-items-center bg-bg-base text-xs text-text-secondary")} data-files-workspace data-app-surface="copy" role="status">
        {t("plugins.files.noProject")}
      </div>
    );
  }

  const breadcrumbItems: BreadcrumbItem[] = [{
    id: rootPath ?? "root", label: projectLabel,
    onClick: rootPath ? () => setSelectedPath(rootPath) : undefined,
  }];
  const pathParts = selectedRelPath.split(/[\\/]/).filter(Boolean);
  const separator = rootPath?.includes("\\") ? "\\" : "/";
  let crumbPath = (rootPath ?? "").replace(/[\\/]+$/, "");
  for (const label of pathParts) {
    crumbPath += separator + label;
    const path = crumbPath;
    breadcrumbItems.push({ id: path, label, onClick: () => selectEntry(path) });
  }

  const copyToClipboard = async (text: string, successMessage: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(successMessage);
    } catch {
      toast.error(t("plugins.files.copyError"));
    }
  };

  const handleCopyCurrentPath = async () => {
    if (!selectedOpenPath) return;
    await copyToClipboard(selectedOpenPath, t("plugins.files.pathCopied"));
  };

  const handleCopyFileContent = async () => {
    if (!preview?.text) {
      toast.info(t("plugins.files.noText"));
      return;
    }
    await copyToClipboard(preview.text, t("plugins.files.copied"));
  };

  const handleOpenLocation = async (path: string | null) => {
    if (!path) return;
    try {
      await openProjectInFileManager(path);
    } catch (error) {
      toast.error(String(error));
    }
  };

  const directoryError = selectedPath ? directoryErrors[selectedPath] : null;

  return (
    <div className={cn(styles.workspace, "flex h-full w-full min-w-0 flex-col gap-3 !rounded-none bg-bg-base px-4 pb-3 text-text-base")} data-files-workspace data-app-surface="copy">
      <div className="flex h-[57px] shrink-0 items-center gap-1.5 border-b border-border-theme py-3">
        <div className="min-w-0 flex-1"><Breadcrumb items={breadcrumbItems} ariaLabel={t("plugins.files.path")} /></div>
        <div className="flex shrink-0 items-center gap-1">
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" aria-label={t("plugins.files.actions")}><Ellipsis size={16} /></Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent reveal="liquid" align="end">
              <DropdownMenuItem disabled={!selectedOpenPath} onSelect={() => void handleCopyCurrentPath()}>
                <Copy className="mr-2 h-4 w-4" />{t("changes.copyPath")}
              </DropdownMenuItem>
              <DropdownMenuItem disabled={preview?.text == null} onSelect={() => void handleCopyFileContent()}>
                <FileText className="mr-2 h-4 w-4" />{t("plugins.files.copyContents")}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={() => setEnhancedViewEnabled(prev => !prev)}>
                <Code2 className="mr-2 h-4 w-4" />{enhancedViewEnabled ? t("plugins.files.disableEnhanced") : t("plugins.files.enableEnhanced")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="sm" className={cn(fileActionClass, "h-8 gap-1.5 rounded-xl px-2")} aria-label={t("plugins.files.location")}>
                <FolderOpen size={16} /><span>{t("plugins.files.open")}</span><ChevronDown size={13} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent reveal="liquid" align="end">
              <DropdownMenuItem disabled={!selectedOpenPath} onSelect={() => void handleOpenLocation(selectedOpenPath)}>
                <FolderOpen className="mr-2 h-4 w-4" />{t("plugins.files.openCurrent")}
              </DropdownMenuItem>
              <DropdownMenuItem disabled={!rootPath} onSelect={() => void handleOpenLocation(rootPath)}>
                <Folder className="mr-2 h-4 w-4" />{t("plugins.files.openRoot")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <HoverInfo content={treeCollapsed ? t("plugins.files.expand") : t("plugins.files.collapse")}>
            <Button variant="ghost" size="icon" aria-label={treeCollapsed ? t("plugins.files.expand") : t("plugins.files.collapse")}
              aria-expanded={!treeCollapsed} onClick={() => setTreeCollapsed(prev => !prev)}>
              {treeCollapsed ? <ChevronsLeft size={16} /> : <ChevronsRight size={16} />}
            </Button>
          </HoverInfo>
        </div>
      </div>

      <div className="flex min-h-0 flex-1 gap-3 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[20px]" data-file-preview>
          {treeLoading || previewLoading ? (
            <div role="status" className="flex h-full items-center justify-center gap-2 text-[13px] text-text-secondary">
              <LoaderCircle className="h-4 w-4 animate-spin" />{t("plugins.filePreview.loading")}
            </div>
          ) : treeError || previewError ? (
            <div role="alert" className="whitespace-pre-wrap px-6 py-5 text-[13px] text-red-500">{treeError ?? previewError}</div>
          ) : selectedIsDirectory ? (
            <div className="h-full overflow-auto px-6 py-5">
              <div className="mb-5 flex items-start gap-3">
                <FolderOpen className="mt-1 h-6 w-6 text-text-secondary" />
                <div className="min-w-0">
                  <h1 className="break-words text-xl font-semibold">{selectedEntry?.name ?? projectLabel}</h1>
                  <p className="mt-1 text-xs text-text-secondary">{t("plugins.files.totals", directoryStats)}</p>
                </div>
              </div>
              {directoryError ? (
                <div role="alert" className="space-y-2 text-[13px]">
                  <p className="whitespace-pre-wrap text-red-500">{directoryError}</p>
                  <Button variant="outline" size="sm" className={cn(fileActionClass, "bg-transparent shadow-none")} onClick={() => selectedPath && void loadDirectory(selectedPath)}>{t("plugins.files.reload")}</Button>
                </div>
              ) : selectedPath && loadingDirs[selectedPath] ? (
                <div role="status" className="flex items-center gap-2 text-[13px] text-text-secondary"><LoaderCircle size={15} className="animate-spin" />{t("plugins.files.loading")}</div>
              ) : selectedDirectoryEntries.length === 0 ? (
                <p className="text-[13px] text-text-secondary">{t("plugins.files.emptyDirectory")}</p>
              ) : (
                <div className="divide-y divide-border-theme border-y border-border-theme">
                  {selectedDirectoryEntries.map(entry => {
                    const EntryIcon = fileIcon(entry);
                    return <Button key={entry.path} variant="ghost" className={cn(fileActionClass, "h-10 w-full justify-start gap-2 rounded-none px-2 font-normal")}
                      onClick={() => selectEntry(entry.path)}>
                      <EntryIcon className="h-4 w-4 shrink-0 text-text-secondary" />
                      <span className="min-w-0 flex-1 truncate text-left">{entry.name}</span>
                      <span className="shrink-0 text-xs text-text-secondary">{entry.is_dir ? t("remote.transfers.directory") : formatSize(entry.size_bytes)}</span>
                    </Button>;
                  })}
                </div>
              )}
            </div>
          ) : preview ? (
            <>
              <div key={selectedPath} className="min-h-0 flex-1 overflow-auto" data-preview-scroll>
                <WorkspaceFilePreview preview={preview} imageUrl={imageUrl} pdfPages={pdfPages} enhancedViewEnabled={enhancedViewEnabled} />
              </div>
              <div className="flex h-7 shrink-0 items-center gap-3 border-t border-border-theme px-3 text-[11px] text-text-secondary">
                <span>{preview.metadata.ext.toUpperCase() || preview.metadata.kind}</span>
                <span>{formatSize(preview.metadata.size_bytes)}</span>
                {preview.text != null && <span>{t("plugins.files.lines", { lines: preview.text.split(/\r?\n/).length })}</span>}
                {preview.truncated && <span>{t("plugins.filePreview.truncated")}</span>}
                <span className="ml-auto">{t("settings.config.readOnly")}</span>
              </div>
            </>
          ) : (
            <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">{t("plugins.filePreview.empty")}</div>
          )}
        </div>

        {!treeCollapsed && (
          <aside className="flex w-[32%] min-w-[min(172px,50%)] max-w-[280px] shrink-0 flex-col pl-1.5" aria-label={t("plugins.files.project")}>
            <div className="pb-1">
              <div className="relative">
                <Search size={16} strokeWidth={1.8} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-secondary" />
                <HoverInfo content={t("plugins.files.filterHint")}>
                  <Input ref={filterRef} type="search" value={filter} onChange={event => setFilter(event.target.value)} aria-label={t("plugins.files.filter")}
                    placeholder={t("plugins.files.filterPlaceholder")} className="h-10 rounded-xl bg-transparent pl-8 pr-2 text-[13px]" />
                </HoverInfo>
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-auto pb-2">
              <TreeView {...treeProps} />
              {!treeLoading && treeProps.nodes.length === 0 && (
                <p className="px-5 py-3 text-xs text-text-secondary">{filter.trim() ? t("plugins.files.noMatch") : t("plugins.files.emptyDirectory")}</p>
              )}
            </div>
          </aside>
        )}
      </div>
    </div>
  );
}

export const filesPluginDefinition: PluginDefinition = {
  type: "files",
  titleKey: "files",
  descKey: "filesDesc",
  fallbackTitle: "Files",
  fallbackDesc: "Browse project files",
  getTabTitle: ({ activeProjectPath, t }) =>
    getPathLabel(activeProjectPath) ||
    t?.("chatView.tools.files", { defaultValue: "Files" }) ||
    "Files",
  render: ({ activeProjectPath }) => <FilesPlugin projectPath={activeProjectPath} />,
};
