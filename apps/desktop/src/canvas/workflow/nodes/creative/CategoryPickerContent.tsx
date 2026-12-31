import { useRef } from "react";
import { useTranslation } from "react-i18next";
import type { CreativeNodeData, CreativePickerCategory, CreativePickerOption } from "../../types";
import { CREATIVE_NODE_PICKER_CATEGORIES } from "../../types";
import { useCreativeStore } from "../../store/creativeStore";
import { PickerIcon } from "../../components/PickerIcon";
import { importCanvasMediaFile, type CanvasMediaKind } from "../../utils/canvasMedia";

interface Props {
  id: string;
  data: CreativeNodeData;
}

function getCategory(data: CreativeNodeData): CreativePickerCategory | undefined {
  return CREATIVE_NODE_PICKER_CATEGORIES.find((item) => item.key === data.creativeCategoryKey);
}

function optionsFor(category: CreativePickerCategory): Array<{ group?: string; option: CreativePickerOption }> {
  const options = (category.options ?? []).map((option) => ({ option }));
  const grouped = (category.optionGroups ?? []).flatMap((group) =>
    group.options.map((option) => ({ group: group.key, option })),
  );
  return [...options, ...grouped];
}

function stopNodeGesture(event: React.SyntheticEvent) {
  event.stopPropagation();
}

export function CategoryPickerContent({ id, data }: Props) {
  const { t } = useTranslation();
  const category = getCategory(data);
  const optionLabel = (option: CreativePickerOption) => t(option.labelKey ?? `canvas.picker.options.${option.key}`);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  if (!category) {
    return <div className="text-xs" style={{ color: "rgba(248,248,248,0.45)" }}>{t("canvas.picker.options.invalid")}</div>;
  }

  const refine = (option: CreativePickerOption, extraData: Record<string, unknown> = {}) => {
    if (option.key === "image-to-prompt") {
      useCreativeStore.getState().createImageToPromptPair(id, extraData);
      return;
    }
    const label = optionLabel(option);
    useCreativeStore.getState().refineNode(id, option.kind, {
      label,
      creativeCategory: t(`canvas.picker.categories.${category.key}`),
      creativeCategoryKey: category.key,
      creativeAction: label,
      creativeActionKey: option.key,
      ...extraData,
    });
  };

  const handleFile = async (file: File | undefined, option: CreativePickerOption) => {
    if (!file) return;
    const mime = file.type || "";
    const mediaKind: CanvasMediaKind =
      option.key === "parse-document"
        ? "document"
        : mime.startsWith("video/")
          ? "video"
          : mime.startsWith("audio/")
            ? "audio"
            : "image";
    const kind =
      mediaKind === "document"
        ? "text-gen"
        : mediaKind === "video"
          ? "video-gen"
          : mediaKind === "audio"
            ? "audio"
            : "image-gen";
    let reference: string;
    try {
      // data URL 只是 webview 到内核的一次性载体，节点上只留 artifact 引用。
      reference = await importCanvasMediaFile(mediaKind, file);
    } catch (error) {
      console.error(`[canvas] ${file.name} 入库失败，已跳过:`, error);
      return;
    }
    const extraData: Record<string, unknown> = {
      label: file.name.replace(/\.[^.]+$/, "") || file.name,
      sourceFileName: file.name,
      mediaUrl: reference,
      mediaType: mediaKind,
    };
    if (mediaKind === "video") extraData.videoUrl = reference;
    if (mediaKind === "audio") extraData.audioReference = reference;
    if (mediaKind === "image") extraData.imageUrl = reference;
    if (kind === "text-gen") {
      extraData.prompt = t("canvas.picker.documentToParse", { name: file.name });
      if (file.type.startsWith("text/") || /\.(txt|md|markdown)$/i.test(file.name)) {
        extraData.prompt = await file.text();
      }
    }
    refine(option, extraData);
  };

  const handleOption = (option: CreativePickerOption) => {
    if (option.key === "upload-image") {
      if (fileInputRef.current) {
        fileInputRef.current.accept = "image/*";
        fileInputRef.current.value = "";
        fileInputRef.current.dataset.optionKey = option.key;
        fileInputRef.current.click();
      }
      return;
    }
    if (option.key === "parse-document") {
      if (fileInputRef.current) {
        fileInputRef.current.accept = ".txt,.md,.markdown,.doc,.docx,.pdf";
        fileInputRef.current.value = "";
        fileInputRef.current.dataset.optionKey = option.key;
        fileInputRef.current.click();
      }
      return;
    }
    refine(option, {
      ...(option.key === "text-to-video" ? { videoPrompt: "" } : {}),
      ...(option.key === "image-to-image" ? { imageInputUrls: [] } : {}),
      ...(option.key === "replace-background" ? { editMode: "remove-bg" } : {}),
    });
  };

  return (
    <>
      <input
        ref={fileInputRef}
        type="file"
        className="hidden"
        onChange={(event) => {
          const optionKey = event.currentTarget.dataset.optionKey;
          const option = optionsFor(category).find((item) => item.option.key === optionKey)?.option;
          handleFile(event.currentTarget.files?.[0], option ?? { key: "upload", labelKey: "canvas.picker.categories.upload", kind: "image-gen" });
        }}
      />
      <div className="flex flex-col gap-1">
        <div className="mb-1 text-xs" style={{ color: "rgba(248,248,248,0.38)" }}>
          {t("canvas.picker.options.refine")}
        </div>
        {optionsFor(category).map(({ group, option }) => (
          <div key={option.key}>
            {group && (
              <div className="px-1 pb-1 pt-2 text-xs font-semibold tracking-wide" style={{ color: "rgba(248,248,248,0.42)" }}>
                {t(`canvas.picker.options.${group}`)}
              </div>
            )}
            <button
              type="button"
              className="group flex w-full items-center gap-2 rounded-xl px-2 py-2 text-left transition hover:bg-white/[0.09]"
              onPointerDown={stopNodeGesture}
              onMouseDown={stopNodeGesture}
              onClick={() => handleOption(option)}
            >
              <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md" style={{ background: "rgba(255,255,255,0.055)", color: "rgba(248,248,248,0.72)" }}>
                <PickerIcon name={option.icon ?? category.icon} size={16} />
              </span>
              <span className="min-w-0 flex-1 truncate text-[13px]" style={{ color: "rgba(248,248,248,0.87)" }}>
                {optionLabel(option)}
              </span>
              <PickerIcon name="arrow-right" size={16} className="opacity-0 transition group-hover:opacity-60" style={{ color: "rgba(248,248,248,0.72)" }} />
            </button>
          </div>
        ))}
      </div>
    </>
  );
}
