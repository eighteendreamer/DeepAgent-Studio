import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TreeNode } from "../shadcn/arc/tree-view";
import {
  listProjectFiles,
  previewOpenFile,
  previewReadDataUrl,
  previewRenderPages,
} from "../../api";
import type { PreviewResult, ProjectFileEntry } from "../../types";

const ROOT_KEY = "__root__";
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

export function useProjectFiles(projectPath: string | null, { selectDirectories = true } = {}) {
  const { t } = useTranslation();
  // An omitted path makes the desktop command fall back to Studio's working directory.
  const hasProject = !!projectPath?.trim();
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
  const [directoryErrors, setDirectoryErrors] = useState<Record<string, string>>({});
  const browseRunRef = useRef(0);
  const previewRunRef = useRef(0);
  const pendingDirsRef = useRef(new Set<string>());

  const rootEntries = directoryMap[ROOT_KEY] ?? [];
  const filterQuery = filter.trim().toLowerCase();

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

  const loadDirectory = useCallback(async (targetPath: string) => {
    if (!hasProject || directoryMap[targetPath] || pendingDirsRef.current.has(targetPath)) return;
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
  }, [directoryMap, hasProject, projectPath]);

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
    setTreeLoading(hasProject);
    if (!hasProject) return;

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
  }, [hasProject, projectPath]);

  useEffect(() => {
    if (!hasProject || !rootPath || !selectedPath || selectedIsDirectory) {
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
          if (disposed || previewRunRef.current !== runId) return;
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
  }, [hasProject, rootPath, selectedIsDirectory, selectedPath]);

  const selectEntry = (path: string) => {
    setSelectedPath(path);
    if (entryIndex.get(path)?.is_dir) {
      setExpandedDirs(prev => new Set([...prev, path]));
      void loadDirectory(path);
    }
  };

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

  return {
    hasProject,
    filter, setFilter, rootPath, treeLoading, treeError, selectedPath, setSelectedPath,
    selectedEntry, selectedIsDirectory, selectedDirectoryEntries, directoryErrors, loadingDirs,
    loadDirectory, selectEntry, previewLoading, previewError, preview, imageUrl, pdfPages,
    treeProps: {
      nodes: treeNodes, expandedIds: visibleExpandedIds, selectedId: selectedPath,
      onExpandedChange: handleExpandedChange,
      onSelect: (node: TreeNode) => {
        if (node.children !== undefined) {
          if (!selectDirectories) return;
          void loadDirectory(node.id);
        }
        setSelectedPath(node.id);
      },
      "aria-label": t("plugins.files.tree"),
    },
  };
}
