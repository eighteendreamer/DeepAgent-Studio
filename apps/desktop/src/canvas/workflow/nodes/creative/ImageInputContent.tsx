import { useTranslation } from "react-i18next";
import { HoverInfo } from "../../../../components/ui/HoverInfo";
import { useRef } from "react";
import { ImagePlus, RefreshCw, Upload } from "lucide-react";
import type { CreativeNodeData } from "../../types";
import { useCreativeStore } from "../../store/creativeStore";
import { importCanvasMedia, useCanvasMediaSrc } from "../../utils/canvasMedia";

interface Props {
  id: string;
  data: CreativeNodeData;
}

function stopNodeGesture(event: React.SyntheticEvent) {
  event.stopPropagation();
}

function readFileAsDataUrl(file: File, readError: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(reader.error ?? new Error(readError));
    reader.readAsDataURL(file);
  });
}

export function ImageInputContent({ id, data }: Props) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement | null>(null);
  const imageUrl = data.imageUrl ?? "";
  const src = useCanvasMediaSrc(imageUrl);
  const sourceFileName = typeof data.sourceFileName === "string" ? data.sourceFileName : "";

  return (
    <div className="flex flex-col gap-2">
      <input
        ref={inputRef}
        type="file"
        accept="image/*"
        className="hidden"
        onChange={async (event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = "";
          if (!file) return;
          const url = await importCanvasMedia("image", {
            dataUrl: await readFileAsDataUrl(file, t("canvas.creativeNodes.readFailed")),
            fileName: file.name,
          });
          useCreativeStore.getState().updateNodeData(id, {
            imageUrl: url,
            mediaUrl: url,
            mediaType: "image",
            sourceFileName: file.name,
          });
        }}
      />

      {src ? (
        <div className="relative overflow-hidden rounded-lg" style={{ height: 124, background: "rgba(255,255,255,0.035)" }}>
          <img
            src={src}
            alt={sourceFileName || t("canvas.creativeNodes.image-input")}
            draggable={false}
            onDragStart={(event) => event.preventDefault()}
            className="pointer-events-none h-full w-full select-none object-cover"
          />
          <HoverInfo content={t("canvas.creativeNodes.replace")}><button
            type="button"

            onPointerDown={stopNodeGesture}
            onMouseDown={stopNodeGesture}
            onClick={(event) => {
              stopNodeGesture(event);
              inputRef.current?.click();
            }}
            className="absolute right-2 top-2 flex h-7 w-7 items-center justify-center rounded-[10px] border border-white/10 bg-black/60 text-white/75 backdrop-blur transition hover:bg-black/80 hover:text-white"
          >
            <RefreshCw className="h-4 w-4" />
          </button></HoverInfo>
        </div>
      ) : (
        <button
          type="button"
          onPointerDown={stopNodeGesture}
          onMouseDown={stopNodeGesture}
          onClick={(event) => {
            stopNodeGesture(event);
            inputRef.current?.click();
          }}
          className="flex h-[124px] flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-white/10 bg-white/[0.025] text-white/45 transition hover:border-white/20 hover:bg-white/[0.05] hover:text-white/75"
        >
          <ImagePlus className="h-5 w-5" />
          <span className="text-[11px]">{t("canvas.picker.options.upload-image")}</span>
        </button>
      )}

      {sourceFileName && (
        <div className="flex min-w-0 items-center gap-1.5 text-xs text-[var(--wf-muted)]">
          <Upload className="h-4 w-4 shrink-0" />
          <span className="truncate">{sourceFileName}</span>
        </div>
      )}
    </div>
  );
}
