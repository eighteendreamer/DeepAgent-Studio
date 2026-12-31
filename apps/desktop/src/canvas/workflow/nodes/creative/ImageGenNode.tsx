import { useTranslation } from "react-i18next";
import type { CreativeNodeData } from "../../types";
import { useCanvasMediaSrc } from "../../utils/canvasMedia";
import { GeneratingOverlay } from "./GeneratingOverlay";

interface Props {
  id: string;
  data: CreativeNodeData;
}

export function ImageGenContent({ id, data }: Props) {
  const { t } = useTranslation();
  const src = useCanvasMediaSrc(data.imageUrl);

  return (
    <div className="relative overflow-hidden rounded-2xl">
      {src ? (
        <img
          src={src}
          alt=""
          className="block max-h-[260px] w-full object-contain"
          draggable={false}
        />
      ) : (
        <div
          className="flex items-center justify-center"
          style={{
            height: 100,
            background: "var(--wf-card)",
            border: "1px dashed rgba(255,255,255,0.08)",
          }}
        >
          <span className="text-xs" style={{ color: "var(--wf-muted)" }}>
            {t("canvas.creativeNodes.imagePrompt")}
          </span>
        </div>
      )}
      {data.status === "running" && <GeneratingOverlay nodeId={id} label={t("canvas.creativeNodes.imageBusy")} />}
    </div>
  );
}
