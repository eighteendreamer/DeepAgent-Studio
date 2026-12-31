import { useTranslation } from "react-i18next";
import type { CreativeNodeData } from "../../types";
import { useCanvasMediaSrc } from "../../utils/canvasMedia";

export function VideoStitchContent({ data }: { data: CreativeNodeData }) {
  const { t } = useTranslation();
  const src = useCanvasMediaSrc(data.videoUrl);
  return src ? (
    <video src={src} className="nodrag nopan nowheel block max-h-[260px] w-full rounded-lg" controls />
  ) : (
    <div className="flex h-14 items-center justify-center rounded-lg border border-dashed border-white/[0.08] bg-white/[0.03] text-xs text-white/30">
      {data.status === "running" ? t("canvas.creativeNodes.merging") : t("canvas.creativeNodes.mergeHint")}
    </div>
  );
}
