import { HoverInfo } from "../ui/HoverInfo";
import { memo, useState, useEffect, useCallback, useRef } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import type { IconProp } from "@fortawesome/fontawesome-svg-core";
import { useTranslation } from "react-i18next";
import type { PreviewResult } from "../../types";
import { pickPreviewFile, previewOpenFile, previewReadDataUrl } from "../../api";
import type { PluginDefinition } from "./pluginTypes";
import { convertFileSrc } from "@tauri-apps/api/core";
import { HtmlFilePreview } from "./HtmlFilePreview";
import { Button } from "../shadcn/button";
import { MarkdownText } from "../MarkdownText";

/** Human-readable size. */
function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Icon hint per classified kind. */
function kindIcon(kind: string): IconProp {
  switch (kind) {
    case "image":
      return ["far", "image"];
    case "pdf":
      return ["far", "file-pdf"];
    case "docx":
      return ["far", "file-word"];
    case "xlsx":
      return ["far", "file-excel"];
    case "pptx":
      return ["far", "file-powerpoint"];
    case "csv":
      return ["fas", "table"];
    default:
      return ["far", "file-lines"];
  }
}

// 预览器配置保持引用稳定，避免工作区拖拽导致 file-viewer React wrapper
// 反复调用 controller.update()，从而重建 renderer 并产生闪烁。
const FILE_PREVIEW_VIEWER_OPTIONS = {
  theme: "light",
  rendererMode: "replace",
  // 使用宿主样式覆盖 renderer 的默认卡片版式。
  styleIsolation: "none",
  toolbar: false,
  search: false,
  watermark: false,
  fit: {
    mode: "width",
    resize: "always",
    padding: 0,
  },
  text: {
    toolbar: false,
    lineNumbers: false,
  },
  pdf: {
    toolbar: false,
    navigation: false,
    defaultNavigationVisible: false,
  },
  archive: {
    entryActions: {
      download: false,
    },
  },
} as const;

const FILE_PREVIEW_VIEWER_STYLE = {
  width: "100%",
  height: "100%",
  minHeight: 0,
  background: "transparent",
} as const;

// file-viewer 的 Markdown renderer 默认使用“文档卡片”布局；预览插件只
// 需要内容，不需要卡片、阴影和大块留白，因此在 renderer 之外统一收紧。
const FILE_PREVIEW_RENDERER_CSS = `
.file-preview-viewer .markdown-viewer {
  padding: 0 !important;
  background: transparent !important;
}
.file-preview-viewer .markdown-body {
  width: 100% !important;
  min-width: 0 !important;
  max-width: none !important;
  margin: 0 !important;
  padding: 18px 24px 28px !important;
  border: 0 !important;
  border-radius: 0 !important;
  box-shadow: none !important;
}
.file-preview-viewer .code-viewer {
  background: transparent !important;
}
.file-preview-viewer .code-toolbar {
  display: none !important;
}
.file-preview-viewer .code-area {
  padding: 16px 24px 24px !important;
}
`;

function SourceLocation({ blob, line, fallback }: { blob: Blob; line: number; fallback: React.ReactNode }) {
  const [text, setText] = useState<string | null>();
  const mark = useRef<HTMLElement>(null);
  useEffect(() => {
    let active = true;
    blob.text().then(value => {
      if (active) setText(value.includes("\0") ? null : value);
    }).catch(() => { if (active) setText(null); });
    return () => { active = false; };
  }, [blob]);
  useEffect(() => {
    mark.current?.scrollIntoView({ block: "center", inline: "nearest" });
  }, [text, line]);
  if (text === undefined) return <div role="status" className="h-full animate-pulse bg-hover-bg"/>;
  const lines = text?.split(/\r?\n/);
  if (!lines || line > lines.length) return fallback;
  return <pre className="custom-scrollbar h-full overflow-auto bg-surface p-3 font-mono text-sm leading-6 text-text-base">
    {lines.slice(0, line - 1).join("\n")}{line > 1 && "\n"}
    <mark ref={mark} data-source-line={line} className="bg-blue-200 text-black">{lines[line - 1] || " "}</mark>
    {"\n"}{lines.slice(line).join("\n")}
  </pre>;
}

export function FilePreviewPlugin({
  initialPath,
  initialLine,
  initialContent,
}: {
  initialPath?: string;
  initialLine?: number;
  initialContent?: string;
} = {}) {
  const { t } = useTranslation();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<PreviewResult | null>(null);
  const [fileBlob, setFileBlob] = useState<Blob | null>(null);
  const [fileName, setFileName] = useState<string>("");
  const requestRef = useRef(0);
  const openedPath = useRef<string>("");
  const [htmlControlsTarget, setHtmlControlsTarget] = useState<HTMLDivElement | null>(null);

  const open = useCallback(async (path: string) => {
    openedPath.current = path;
    const request = ++requestRef.current;
    setError(null);
    setLoading(true);
    setPreview(null);
    setFileBlob(null);
    setFileName("");
    try {
      // 1. 获取文件元数据和文本提取。
      const result = await previewOpenFile(path);
      if (request !== requestRef.current) return;
      setPreview(result);
      setFileName(result.metadata.name);

      // 2. 读取文件二进制数据
      let blob: Blob;

      // 对于图片文件，优先使用 previewReadDataUrl（支持更多格式）
      if (result.metadata.kind === "image") {
        try {
          const dataUrl = await previewReadDataUrl(path);
          const response = await fetch(dataUrl);
          blob = await response.blob();
        } catch (imgError) {
          // 如果失败，降级到使用 asset 协议
          const assetUrl = convertFileSrc(path);
          const response = await fetch(assetUrl);
          blob = await response.blob();
        }
      } else {
        // 对于非图片文件，使用 Tauri asset 协议读取
        const assetUrl = convertFileSrc(path);
        const response = await fetch(assetUrl);
        blob = await response.blob();
      }

      if (request === requestRef.current) setFileBlob(blob);
    } catch (e) {
      if (request === requestRef.current) setError(String(e));
    } finally {
      if (request === requestRef.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (initialContent !== undefined) {
      setError(null);
      setLoading(false);
      setPreview(null);
      setFileBlob(null);
      setFileName("plan.md");
      return () => { requestRef.current += 1; };
    }
    if (initialPath) void open(initialPath);
    return () => { requestRef.current += 1; };
  }, [initialContent, initialPath, open]);

  const choose = async () => {
    const request = requestRef.current;
    const path = await pickPreviewFile().catch((e) => {
      if (request === requestRef.current) setError(String(e));
      return null;
    });
    if (path && request === requestRef.current) void open(path);
  };

  return (
    <div className="w-full h-full flex flex-col bg-white">
      <div className="flex min-w-0 items-center gap-3 border-b border-border-theme px-4 py-2 flex-shrink-0" data-file-preview-toolbar>
        {initialContent !== undefined ? (
          <div className="flex min-w-0 items-center text-[13px] font-medium text-text-base">
            <FontAwesomeIcon icon={["far", "file-lines"]} className="mr-2 flex-shrink-0" />
            <span className="truncate">{t("composer.plan.preview", { defaultValue: "方案预览" })}</span>
          </div>
        ) : (
          <Button variant="outline"
            type="button"
            onClick={choose}
            className="flex flex-shrink-0 whitespace-nowrap items-center text-[13px] text-text-base px-3 py-1.5 rounded-lg border border-border-theme hover:border-primary/50 hover:text-primary transition-colors"
          >
            <FontAwesomeIcon icon={["far", "folder-open"]} className="mr-2" />
            {t("plugins.filePreview.choose")}
          </Button>
        )}
        <div ref={setHtmlControlsTarget} className="flex shrink-0 items-center" data-file-preview-controls-slot />
        {preview && (
          <div className="ml-auto flex items-center min-w-0">
            <div className="flex items-center min-w-0 text-[12px] text-text-secondary">
              <FontAwesomeIcon icon={kindIcon(preview.metadata.kind)} className="mr-2 flex-shrink-0" />
              <HoverInfo content={preview.metadata.path}><span className="truncate" >
                {preview.metadata.name}
              </span></HoverInfo>
              <span className="ml-2 flex-shrink-0">· {formatSize(preview.metadata.size_bytes)}</span>
              <span className="ml-2 flex-shrink-0 uppercase">{preview.metadata.ext || "?"}</span>
            </div>
          </div>
        )}
      </div>

      <div className="flex-1 min-h-0 overflow-hidden bg-white">
        {loading && (
          <div className="flex h-full items-center justify-center text-text-secondary text-[14px]">
            <FontAwesomeIcon icon={["fas", "circle-notch"]} className="animate-spin mr-2" />
            {t("plugins.filePreview.loading")}
          </div>
        )}

        {!loading && error && (
          <div className="h-full p-4 text-[13px] text-red-500 whitespace-pre-wrap">{error}</div>
        )}

        {!loading && !error && initialContent !== undefined && (
          <div data-plan-preview-content className="h-full overflow-y-auto bg-bg-base px-6 py-5">
            <MarkdownText text={initialContent} forceMarkdown />
          </div>
        )}

        {!loading && !error && initialContent === undefined && !preview && (
          <div className="h-full flex flex-col items-center justify-center text-text-secondary">
            <FontAwesomeIcon icon={["far", "file-lines"]} className="text-3xl mb-3 opacity-60" />
            <div className="text-[13px]">{t("plugins.filePreview.empty")}</div>
          </div>
        )}

        {!loading && !error && preview && fileBlob && (
          initialLine && openedPath.current === initialPath && fileBlob.size <= 5 * 1024 * 1024 &&
          ["text", "unknown", "csv"].includes(preview.metadata.kind)
            ? <SourceLocation blob={fileBlob} line={initialLine}
                fallback={<PreviewBody fileBlob={fileBlob} fileName={fileName} htmlControlsTarget={htmlControlsTarget} />} />
            : <PreviewBody fileBlob={fileBlob} fileName={fileName} htmlControlsTarget={htmlControlsTarget} />
        )}
      </div>
    </div>
  );
}

export const filePreviewPluginDefinition: PluginDefinition = {
  type: "file_preview",
  icon: ["far", "file-lines"],
  titleKey: "file_preview",
  descKey: "filePreviewDesc",
  fallbackTitle: "File Preview",
  fallbackDesc: "Preview office documents",
  getTabTitle: ({ t }) =>
    t?.("chatView.tools.file_preview", { defaultValue: "File Preview" }) ||
    "File Preview",
  render: () => <FilePreviewPlugin />,
};

// 远程文件预览等外部场景复用：接收 Blob + 文件名，走 file-viewer 全格式矩阵。
type PreviewBodyProps = { fileBlob: Blob; fileName: string; htmlControlsTarget?: HTMLElement | null };

export const PreviewBody = memo(function PreviewBody(props: PreviewBodyProps) {
  return /\.html?$/i.test(props.fileName) ? <HtmlBlobPreview {...props} /> : <FileViewerBody {...props} />;
});

function HtmlBlobPreview({ fileBlob, fileName, htmlControlsTarget }: PreviewBodyProps) {
  const [document, setDocument] = useState<{ blob: Blob; text?: string; error?: string }>();
  useEffect(() => {
    let disposed = false;
    void fileBlob.text().then(text => {
      if (!disposed) setDocument({ blob: fileBlob, text });
    }).catch(error => {
      if (!disposed) setDocument({ blob: fileBlob, error: String(error) });
    });
    return () => { disposed = true; };
  }, [fileBlob]);
  if (document?.blob !== fileBlob) return <div role="status" className="p-4 text-sm text-text-secondary">正在读取 HTML…</div>;
  if (document.error) return <div role="alert" className="p-4 text-sm text-red-600">{document.error}</div>;
  return <HtmlFilePreview key={fileName} html={document.text ?? ""} fileName={fileName} controlsTarget={htmlControlsTarget} />;
}

const FileViewerBody = memo(function FileViewerBody({
  fileBlob,
  fileName,
}: {
  fileBlob: Blob;
  fileName: string;
}) {
  const [FileViewer, setFileViewer] = useState<any>(null);
  const [viewerError, setViewerError] = useState<string | null>(null);

  useEffect(() => {
    // The Vite plugin registers the selected core, text, image, media and
    // common-office renderers. Import the base React wrapper so the full
    // preset cannot pull every optional renderer into the desktop bundle.
    import("@file-viewer/react")
      .then((mod) => {
        setFileViewer(() => mod.default);
      })
      .catch((err) => {
        console.error("Failed to load @file-viewer/react:", err);
        setViewerError("文件预览组件加载失败，请确保已安装 @file-viewer/react");
      });
  }, []);

  if (viewerError) {
    return (
      <div className="text-[13px] text-red-500 whitespace-pre-wrap">
        {viewerError}
      </div>
    );
  }

  if (!FileViewer) {
    return (
      <div className="flex items-center justify-center h-full">
        <FontAwesomeIcon icon={["fas", "circle-notch"]} className="animate-spin mr-2 text-text-secondary" />
        <span className="text-[13px] text-text-secondary">加载预览组件...</span>
      </div>
    );
  }

  return (
    <div className="w-full h-full min-h-0 overflow-hidden bg-white">
      <FileViewer
        className="file-preview-viewer block h-full w-full"
        file={fileBlob}
        name={fileName}
        style={FILE_PREVIEW_VIEWER_STYLE}
        options={FILE_PREVIEW_VIEWER_OPTIONS}
      />
      <style>{FILE_PREVIEW_RENDERER_CSS}</style>
    </div>
  );
});
