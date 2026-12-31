import { useTranslation } from "react-i18next";
import type { CreativeNodeData } from "../../types";
import { useCanvasMediaSrc } from "../../utils/canvasMedia";

export function VideoEditContent({ data }: { data: CreativeNodeData }) {
  const { t } = useTranslation();
  const hasFreshExport = data.videoEditStatus === "exported" && Boolean(data.videoEditOutputRef);
  const src = useCanvasMediaSrc(hasFreshExport ? data.videoEditOutputRef : data.videoEditInputRefs?.[0]);
  return (
    <div className="overflow-hidden rounded-lg bg-[var(--wf-card)]">
      {src ? (
        <video src={src} controls className="nodrag nowheel max-h-48 w-full object-contain" />
      ) : (
        <div className="px-3 py-6 text-center text-xs text-[var(--wf-muted)]">{t("canvas.creativeNodes.noVideo")}</div>
      )}
      <div className="px-2.5 py-2 text-xs text-[var(--wf-muted)]">
        {hasFreshExport ? t("canvas.creativeNodes.edited") : data.videoEditInputRefs?.length ? t("canvas.creativeNodes.original") : t("canvas.creativeNodes.noVideo")}
      </div>
    </div>
  );
}
