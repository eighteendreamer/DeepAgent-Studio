import { HoverInfo } from "../ui/HoverInfo";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronDown, ChevronsLeft, ChevronsRight, Code2, Copy,
  Ellipsis, FileSpreadsheet, FileText, Folder, FolderOpen, Image, LoaderCircle,
  Presentation, Search, Table2, type LucideIcon,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  listProjectFiles,
  openProjectInFileManager,
  previewOpenFile,
  previewReadDataUrl,
  previewRenderPages,
} from "../../api";
import type { PreviewResult, ProjectFileEntry } from "../../types";
import { message as toast } from "../message";
import type { PluginDefinition, PluginRenderContext } from "./pluginTypes";
import { Button } from "../shadcn/button";
import { cn } from "../shadcn/utils";
import { Input } from "../shadcn/input";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { TreeView, type TreeNode } from "../shadcn/arc/tree-view";
import { Breadcrumb, type BreadcrumbItem } from "../shadcn/arc/breadcrumb";
import { WorkspaceFilePreview } from "./WorkspaceFilePreview";
import styles from "./FilesPlugin.module.css";

interface FilesPluginProps {
  request?: PluginRenderContext["toolRequest"];
  projectPath?: string | null;
}

const ROOT_KEY = "__root__";
const fileActionClass = "hover:bg-hover-bg focus-visible:bg-hover-bg data-[state=open]:bg-hover-bg";
const FILE_TREE_COLLAPSED_KEY = "deepagent:files-plugin-tree-collapsed";
const FILE_ENHANCED_VIEW_KEY = "deepagent:files-plugin-enhanced-view";
const PREVIEWABLE_EXTS = new Set([
  "md",
  "markdown",
  "txt",
  "json",
  "ts",
  "tsx",
  "js",
  "jsx",
  "mjs",
  "cjs",
  "css",
  "scss",
  "sass",
  "less",
  "html",
  "htm",
  "vue",
  "svelte",
  "java",
  "kt",
  "kts",
  "gradle",
  "groovy",
  "rs",
  "go",
  "py",
  "rb",
  "php",
  "c",
  "cc",
  "cpp",
  "cxx",
  "h",
  "hpp",
  "hxx",
  "cs",
  "swift",
  "sql",
  "sh",
  "bash",
  "zsh",
  "fish",
  "ps1",
  "bat",
  "cmd",
  "yaml",
  "yml",
  "toml",
  "xml",
  "conf",
  "cfg",
  "ini",
  "properties",
  "env",
  "lock",
  "csv",
  "tsv",
  "log",
  "pdf",
  "docx",
  "xlsx",
  "pptx",
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "bmp",
  "svg",
]);
const PREFERRED_FILE_NAMES = [
  "readme.md",
  "readme",
  "package.json",
  "cargo.toml",
  "tsconfig.json",
  "pyproject.toml",
];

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

function pickInitialFile(entries: ProjectFileEntry[]): ProjectFileEntry | null {
  const files = entries.filter((entry) => !entry.is_dir);
  if (files.length === 0) return null;
  const sorted = [...files].sort((a, b) => {
    const aName = a.name.toLowerCase();
    const bName = b.name.toLowerCase();
    const aPreferred = PREFERRED_FILE_NAMES.indexOf(aName);
    const bPreferred = PREFERRED_FILE_NAMES.indexOf(bName);
    if (aPreferred !== bPreferred) {
      if (aPreferred === -1) return 1;
      if (bPreferred === -1) return -1;
      return aPreferred - bPreferred;
    }
    const aPreviewable = PREVIEWABLE_EXTS.has(a.ext);
    const bPreviewable = PREVIEWABLE_EXTS.has(b.ext);
    if (aPreviewable !== bPreviewable) return aPreviewable ? -1 : 1;
    return aName.localeCompare(bName);
  });
  return sorted[0] ?? null;
}

export function FilesPlugin({ projectPath = null, request }: FilesPluginProps) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const [rootPath, setRootPath] = useState<string | null>(null);
  const [directoryMap, setDirectoryMap] = useState<Record<string, ProjectFileEntry[]>>({});
  const [expandedDirs, setExpandedDirs] = useState<Set<string>>(() => new Set());
  const [loadingDirs, setLoadingDirs] = useState<Record<string, boolean>>({});
  const [treeLoading, setTreeLoading] = useState(false);
  const [treeError, setTreeError] = useState<string | null>(null);
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [preview, setPreview] = useState<PreviewResult | null>(null);
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  const [pdfPages, setPdfPages] = useState<string[] | null>(null);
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
  const [directoryErrors, setDirectoryErrors] = useState<Record<string, string>>({});
  const browseRunRef = useRef(0);
  const previewRunRef = useRef(0);
  const pendingDirsRef = useRef(new Set<string>());

  const rootEntries = directoryMap[ROOT_KEY] ?? [];
  const filterQuery = filter.trim().toLowerCase();

  useEffect(() => {
    window.localStorage.setItem(FILE_TREE_COLLAPSED_KEY, String(treeCollapsed));
  }, [treeCollapsed]);

  useEffect(() => {
    window.localStorage.setItem(FILE_ENHANCED_VIEW_KEY, String(enhancedViewEnabled));
  }, [enhancedViewEnabled]);

  const entryIndex = useMemo(() => {
    const map = new Map<string, ProjectFileEntry>();
    Object.values(directoryMap).forEach((entries) => {
      entries.forEach((entry) => {
        map.set(entry.path, entry);
      });
    });
    return map;
  }, [directoryMap]);

  const selectedEntry = selectedPath ? entryIndex.get(selectedPath) ?? null : null;
  const selectedIsDirectory = (!!rootPath && selectedPath === rootPath) || !!selectedEntry?.is_dir;
  const selectedDirectoryEntries = useMemo(() => {
    if (!rootPath || !selectedPath) return [];
    if (selectedPath === rootPath) return rootEntries;
    if (selectedEntry?.is_dir) return directoryMap[selectedEntry.path] ?? [];
    return [];
  }, [directoryMap, rootEntries, rootPath, selectedEntry, selectedPath]);

  const projectLabel = useMemo(() => {
    return getPathLabel(rootPath ?? projectPath ?? "") || t("chatView.tools.files", { defaultValue: "文件" });
  }, [projectPath, rootPath, t]);

  const selectedRelPath = selectedEntry?.rel_path ?? "";
  const selectedOpenPath = selectedPath ?? rootPath;
  const directoryStats = useMemo(() => {
    const dirs = selectedDirectoryEntries.filter((entry) => entry.is_dir).length;
    const files = selectedDirectoryEntries.filter((entry) => !entry.is_dir).length;
    return { dirs, files };
  }, [selectedDirectoryEntries]);

  const loadDirectory = useCallback(async (targetPath: string) => {
    if (directoryMap[targetPath] || pendingDirsRef.current.has(targetPath)) return;
    const runId = browseRunRef.current;
    pendingDirsRef.current.add(targetPath);
    setLoadingDirs(prev => ({ ...prev, [targetPath]: true }));
    setDirectoryErrors(prev => { const next = { ...prev }; delete next[targetPath]; return next; });
    try {
      const result = await listProjectFiles(projectPath, targetPath);
      if (browseRunRef.current !== runId) return;
      setDirectoryMap(prev => ({ ...prev, [targetPath]: result.entries }));
    } catch (error) {
      if (browseRunRef.current === runId) {
        setDirectoryErrors(prev => ({ ...prev, [targetPath]: String(error) }));
      }
    } finally {
      if (browseRunRef.current === runId) {
        pendingDirsRef.current.delete(targetPath);
        setLoadingDirs(prev => ({ ...prev, [targetPath]: false }));
      }
    }
  }, [directoryMap, projectPath]);

  useEffect(() => {
    let disposed = false;
    const runId = browseRunRef.current + 1;
    browseRunRef.current = runId;

    pendingDirsRef.current.clear();
    setLoadingDirs({});
    setDirectoryErrors({});
    setFilter("");
    setRootPath(null);
    setDirectoryMap({});
    setExpandedDirs(new Set());
    setSelectedPath(null);
    setTreeError(null);
    setPreviewError(null);
    setPreview(null);
    setImageUrl(null);
    setPdfPages(null);
    setTreeLoading(true);

    void (async () => {
      try {
        const result = await listProjectFiles(projectPath, null);
        if (disposed || browseRunRef.current !== runId) return;
        const initialFile = pickInitialFile(result.entries);
        setRootPath(result.root_path);
        setDirectoryMap({ [ROOT_KEY]: result.entries });
        setExpandedDirs(new Set());
        setSelectedPath(initialFile?.path ?? result.root_path);
      } catch (error) {
        if (disposed || browseRunRef.current !== runId) return;
        setTreeError(String(error));
      } finally {
        if (!disposed && browseRunRef.current === runId) {
          setTreeLoading(false);
        }
      }
    })();

    return () => {
      disposed = true;
      if (browseRunRef.current === runId) browseRunRef.current += 1;
    };
  }, [projectPath]);

  useEffect(() => {
    if (!rootPath || !selectedPath || selectedIsDirectory) {
      setPreviewLoading(false);
      setPreviewError(null);
      setPreview(null);
      setImageUrl(null);
      setPdfPages(null);
      return;
    }

    let disposed = false;
    const runId = previewRunRef.current + 1;
    previewRunRef.current = runId;

    setPreviewLoading(true);
    setPreviewError(null);
    setPreview(null);
    setImageUrl(null);
    setPdfPages(null);

    void (async () => {
      try {
        const result = await previewOpenFile(selectedPath);
        if (disposed || previewRunRef.current !== runId) return;
        setPreview(result);

        if (result.metadata.kind === "image") {
          const url = await previewReadDataUrl(selectedPath).catch(() => null);
          if (!disposed && previewRunRef.current === runId) {
            setImageUrl(url);
          }
        } else if (result.metadata.kind === "pdf") {
          const rendered = await previewRenderPages(selectedPath).catch(() => null);
          if (rendered && rendered.rendered && rendered.pages.length > 0) {
            const urls = await Promise.all(
              rendered.pages.map((pagePath) => previewReadDataUrl(pagePath).catch(() => null)),
            );
            if (!disposed && previewRunRef.current === runId) {
              setPdfPages(urls.filter((url): url is string => !!url));
            }
          }
        }
      } catch (error) {
        if (!disposed && previewRunRef.current === runId) {
          setPreviewError(String(error));
        }
      } finally {
        if (!disposed && previewRunRef.current === runId) {
          setPreviewLoading(false);
        }
      }
    })();

    return () => {
      disposed = true;
    };
  }, [rootPath, selectedIsDirectory, selectedPath]);

  const selectEntry = (path: string) => {
    setSelectedPath(path);
    if (entryIndex.get(path)?.is_dir) {
      setExpandedDirs(prev => new Set([...prev, path]));
      void loadDirectory(path);
    }
  };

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

  const treeNodes = useMemo(() => {
    function build(entries: ProjectFileEntry[]): TreeNode[] {
      return entries.flatMap(entry => {
        const children = entry.is_dir ? build(directoryMap[entry.path] ?? []) : undefined;
        if (filterQuery && !entry.name.toLowerCase().includes(filterQuery) && !children?.length) return [];
        return [{ id: entry.path, label: entry.name, children, loading: loadingDirs[entry.path] }];
      });
    }
    return build(directoryMap[ROOT_KEY] ?? []);
  }, [directoryMap, filterQuery, loadingDirs]);

  const visibleExpandedIds = useMemo(() => {
    if (!filterQuery) return [...expandedDirs];
    return [...entryIndex.values()].filter(entry => entry.is_dir).map(entry => entry.path);
  }, [entryIndex, expandedDirs, filterQuery]);

  const handleExpandedChange = (ids: string[]) => {
    setExpandedDirs(new Set(ids));
    for (const path of ids) {
      if (!expandedDirs.has(path)) void loadDirectory(path);
    }
  };

  const copyToClipboard = async (text: string, successMessage: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(successMessage);
    } catch {
      toast.error("复制失败");
    }
  };

  const handleCopyCurrentPath = async () => {
    if (!selectedOpenPath) return;
    await copyToClipboard(selectedOpenPath, "路径已复制");
  };

  const handleCopyFileContent = async () => {
    if (!preview?.text) {
      toast.info("当前文件没有可复制的文本内容");
      return;
    }
    await copyToClipboard(preview.text, "文件内容已复制");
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
    <div className={cn(styles.workspace, "flex h-full w-full min-w-0 flex-col !rounded-none bg-bg-base text-text-base")} data-files-workspace data-app-surface="copy">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border-theme px-3">
        <div className="min-w-0 flex-1"><Breadcrumb items={breadcrumbItems} ariaLabel="文件路径" /></div>
        <div className="flex shrink-0 items-center gap-1">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" className={cn(fileActionClass, "h-7 w-7")} aria-label="文件操作"><Ellipsis size={16} /></Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem disabled={!selectedOpenPath} onSelect={() => void handleCopyCurrentPath()}>
                <Copy className="mr-2 h-4 w-4" />复制路径
              </DropdownMenuItem>
              <DropdownMenuItem disabled={preview?.text == null} onSelect={() => void handleCopyFileContent()}>
                <FileText className="mr-2 h-4 w-4" />复制文件内容
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem onSelect={() => setEnhancedViewEnabled(prev => !prev)}>
                <Code2 className="mr-2 h-4 w-4" />{enhancedViewEnabled ? "禁用增强视图" : "启用增强视图"}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="sm" className={cn(fileActionClass, "h-7 gap-1.5 px-2")} aria-label="打开文件位置">
                <FolderOpen size={15} /><span>打开</span><ChevronDown size={13} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem disabled={!selectedOpenPath} onSelect={() => void handleOpenLocation(selectedOpenPath)}>
                <FolderOpen className="mr-2 h-4 w-4" />打开当前文件位置
              </DropdownMenuItem>
              <DropdownMenuItem disabled={!rootPath} onSelect={() => void handleOpenLocation(rootPath)}>
                <Folder className="mr-2 h-4 w-4" />打开项目根目录
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          <HoverInfo content={treeCollapsed ? "展开文件树" : "收起文件树"}>
            <Button variant="ghost" size="icon" className={cn(fileActionClass, "h-7 w-7")} aria-label={treeCollapsed ? "展开文件树" : "收起文件树"}
              aria-expanded={!treeCollapsed} onClick={() => setTreeCollapsed(prev => !prev)}>
              {treeCollapsed ? <ChevronsLeft size={16} /> : <ChevronsRight size={16} />}
            </Button>
          </HoverInfo>
        </div>
      </div>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden" data-file-preview>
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
                  <p className="mt-1 text-xs text-text-secondary">{directoryStats.dirs} 个目录 · {directoryStats.files} 个文件</p>
                </div>
              </div>
              {directoryError ? (
                <div role="alert" className="space-y-2 text-[13px]">
                  <p className="whitespace-pre-wrap text-red-500">{directoryError}</p>
                  <Button variant="outline" size="sm" className={cn(fileActionClass, "bg-transparent shadow-none")} onClick={() => selectedPath && void loadDirectory(selectedPath)}>重新加载目录</Button>
                </div>
              ) : selectedPath && loadingDirs[selectedPath] ? (
                <div role="status" className="flex items-center gap-2 text-[13px] text-text-secondary"><LoaderCircle size={15} className="animate-spin" />正在加载目录…</div>
              ) : selectedDirectoryEntries.length === 0 ? (
                <p className="text-[13px] text-text-secondary">{t("plugins.files.emptyDirectory", { defaultValue: "这个目录是空的。" })}</p>
              ) : (
                <div className="divide-y divide-border-theme border-y border-border-theme">
                  {selectedDirectoryEntries.map(entry => {
                    const EntryIcon = fileIcon(entry);
                    return <Button key={entry.path} variant="ghost" className={cn(fileActionClass, "h-10 w-full justify-start gap-2 rounded-none px-2 font-normal")}
                      onClick={() => selectEntry(entry.path)}>
                      <EntryIcon className="h-4 w-4 shrink-0 text-text-secondary" />
                      <span className="min-w-0 flex-1 truncate text-left">{entry.name}</span>
                      <span className="shrink-0 text-xs text-text-secondary">{entry.is_dir ? "目录" : formatSize(entry.size_bytes)}</span>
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
                {preview.text != null && <span>{preview.text.split(/\r?\n/).length} 行</span>}
                {preview.truncated && <span>{t("plugins.filePreview.truncated")}</span>}
                <span className="ml-auto">只读</span>
              </div>
            </>
          ) : (
            <div className="flex h-full items-center justify-center text-[13px] text-text-secondary">{t("plugins.filePreview.empty")}</div>
          )}
        </div>

        {!treeCollapsed && (
          <aside className="flex w-[32%] min-w-[180px] max-w-[280px] shrink-0 flex-col border-l border-border-theme" aria-label="项目文件">
            <div className="px-3 pb-2 pt-3">
              <div className="relative">
                <Search size={14} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-secondary" />
                <HoverInfo content="筛选已加载的文件和目录">
                  <Input ref={filterRef} type="search" value={filter} onChange={event => setFilter(event.target.value)} aria-label="筛选文件"
                    placeholder={t("plugins.files.filterPlaceholder")} className="h-8 rounded-lg bg-transparent pl-8 pr-2 text-[12px]" />
                </HoverInfo>
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-auto pb-2">
              <TreeView nodes={treeNodes} expandedIds={visibleExpandedIds} selectedId={selectedPath} onExpandedChange={handleExpandedChange}
                onSelect={node => { setSelectedPath(node.id); if (entryIndex.get(node.id)?.is_dir) void loadDirectory(node.id); }} aria-label="项目文件树" />
              {!treeLoading && treeNodes.length === 0 && (
                <p className="px-5 py-3 text-xs text-text-secondary">{filterQuery ? "未找到匹配的文件" : t("plugins.files.emptyDirectory", { defaultValue: "这个目录是空的。" })}</p>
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
  icon: ["far", "folder-open"],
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
