import { useTranslation } from "react-i18next";
import { TreeView } from "../shadcn/arc/tree-view";
import { useProjectFiles } from "./useProjectFiles";
import { WorkspaceFilePreview } from "./WorkspaceFilePreview";

export function MobileProjectFiles({ projectPath = null }: { projectPath?: string | null }) {
  const { t } = useTranslation();
  const {
    hasProject, treeProps, treeLoading, treeError, directoryErrors, selectedPath,
    preview, previewError, previewLoading, imageUrl, pdfPages,
  } = useProjectFiles(projectPath, { selectDirectories: false });
  if (!hasProject) {
    return (
      <div className="grid h-full place-items-center bg-bg-base text-xs text-text-secondary" data-mobile-project-files role="status">
        {t("plugins.files.noProject")}
      </div>
    );
  }
  const error = treeError || previewError;

  return (
    <div className="flex h-full min-h-0 min-w-0 bg-bg-base text-[11px]" data-mobile-project-files>
      <div className="w-44 shrink-0 overflow-auto border-r border-border-theme bg-sidebar-bg py-2">
        <div className="mb-1 px-4 text-text-secondary">{t("plugins.files.projectFiles")}</div>
        <TreeView {...treeProps} />
        {treeProps.expandedIds.map(id => directoryErrors[id] && (
          <div role="alert" key={id} className="break-all px-4 text-text-secondary">{directoryErrors[id]}</div>
        ))}
      </div>
      <div key={selectedPath} className="min-w-0 flex-1 overflow-auto" data-file-preview>
        {treeLoading || previewLoading ? (
          <div role="status" className="p-4 text-text-secondary">{t("plugins.filePreview.loading")}</div>
        ) : error ? (
          <div role="alert" className="whitespace-pre-wrap break-all p-4 text-text-secondary">{error}</div>
        ) : preview ? (
          <WorkspaceFilePreview
            preview={preview}
            imageUrl={imageUrl}
            pdfPages={pdfPages}
            enhancedViewEnabled={!/^html?$/i.test(preview.metadata.ext)}
          />
        ) : null}
      </div>
    </div>
  );
}
