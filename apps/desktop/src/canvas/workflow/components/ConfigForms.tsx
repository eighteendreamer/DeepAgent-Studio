import { HoverInfo } from "../../../components/ui/HoverInfo";
import React, { useRef, useState } from "react";
import { continuousCornerStyle } from "../../../theme/continuousCorners";
import { ArrowUp, ChevronDown, Maximize2, Plus, X, Square } from "lucide-react";
import { CanvasPromptDialog, promptKeyHandler } from "./CanvasPromptDialog";
import { CanvasInput } from "./CanvasFields";
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
} from "../../../components/shadcn/dropdown-menu";
import type { CreativeNodeData, WorkflowNodeData } from "../types";
import { useCanvasSettingsStore, useScenarioModelOptions } from "../store/canvasSettingsStore";
import { runWorkflow } from "../utils/workflowExecutor";
import { importCanvasMedia } from "../utils/canvasMedia";
import { imageSizeFor, parseCustomSize } from "../utils/imageSize";
import { PromptRestoreButton } from "./PromptRestoreButton";
import { useTranslation } from "react-i18next";

const TEXT_COLOR = "rgba(255,255,255,0.88)";

function autoGrow(e: React.FormEvent<HTMLTextAreaElement>, max = 100) {
  const t = e.currentTarget;
  t.style.height = "auto";
  t.style.height = `${Math.min(t.scrollHeight, max)}px`;
}

function PromptArea({
  value,
  placeholder,
  onChange,
  rows = 2,
}: {
  value: string;
  placeholder: string;
  onChange: (v: string) => void;
  rows?: number;
}) {
  return (
    <textarea
      value={value}
      placeholder={placeholder}
      rows={rows}
      onChange={(e) => onChange(e.target.value)}
      onInput={(e) => autoGrow(e)}
      className="w-full resize-none bg-transparent outline-none"
      style={{
        color: TEXT_COLOR,
        fontSize: 13,
        lineHeight: 1.6,
        maxHeight: 100,
        scrollbarWidth: "none",
      }}
    />
  );
}

function ChipSelect({
  value,
  options,
  onChange,
  icon,
  itemIcons,
  footer,
  keepOpenOnSelectValues,
}: {
  value: string;
  options: Array<{ value: string; label: string }>;
  onChange: (v: string) => void;
  icon?: React.ReactNode;
  itemIcons?: Record<string, React.ReactNode>;
  footer?: React.ReactNode;
  keepOpenOnSelectValues?: string[];
}) {
  // 取选中项的 label 作为 trigger 文案；找不到时回退原 value
  const currentLabel = options.find((o) => o.value === value)?.label ?? value;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          className="relative flex h-8 items-center gap-1 rounded-lg text-[12px] font-medium transition-colors hover:bg-white/12 focus:outline-none data-[state=open]:bg-white/12"
          style={{
            paddingLeft: icon ? 24 : 10,
            paddingRight: 8,
            background: "rgba(255,255,255,0.08)",
            color: "rgba(255,255,255,0.75)",
          }}
        >
          {icon && (
            <span
              className="pointer-events-none absolute left-2 top-1/2 flex -translate-y-1/2 items-center"
              style={{ color: "rgba(255,255,255,0.7)" }}
            >
              {icon}
            </span>
          )}
          <span className="whitespace-nowrap">{currentLabel}</span>
          <ChevronDown className="h-4 w-4 opacity-60" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        sideOffset={6}
        className="!min-w-0 !rounded-xl !p-1 !text-[12px] !shadow-[0_6px_24px_rgba(0,0,0,0.4)] !border !border-white/8 !bg-[rgba(24,24,27,0.92)] backdrop-blur-[40px]"
      >
        {options.map((o) => {
          const active = o.value === value;
          const itemIcon = itemIcons?.[o.value];
          return (
            <DropdownMenuItem
              key={o.value}
              onSelect={(event) => {
                onChange(o.value);
                if (keepOpenOnSelectValues?.includes(o.value)) {
                  event.preventDefault();
                }
              }}
              className="!rounded-lg !px-2.5 !py-1.5 !text-[12px] data-[highlighted]:!bg-white/10 flex items-center gap-2"
              style={{ color: active ? "var(--wf-accent-text)" : "rgba(255,255,255,0.88)" }}
            >
              {itemIcon && (
                <span className="flex h-4 w-4 flex-shrink-0 items-center justify-center" style={{ color: active ? "var(--wf-accent-text)" : "rgba(255,255,255,0.7)" }}>
                  {itemIcon}
                </span>
              )}
              <span>{o.label}</span>
            </DropdownMenuItem>
          );
        })}
        {footer}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function stopPanelGesture(event: React.SyntheticEvent) {
  event.stopPropagation();
}

function RunButton({
  disabled,
  onClick,
  title,
}: {
  disabled?: boolean;
  onClick: () => void;
  title?: string;
}) {
  const { t } = useTranslation();
  const resolvedTitle = title ?? t("canvas.configForms.runNode");
  return (
    <HoverInfo content={resolvedTitle}><button
      type="button"
      aria-label={resolvedTitle}
      disabled={disabled}
      onClick={onClick}
      className="flex h-8 w-8 items-center justify-center rounded-[10px] bg-[var(--wf-accent)] text-white transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
    >
      <ArrowUp className="h-4 w-4" />
    </button></HoverInfo>
  );
}

function SegmentedChips<T extends string>({
  value,
  options,
  onChange,
  activeColor = "rgba(4,133,247,1)",
}: {
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (v: T) => void;
  activeColor?: string;
}) {
  return (
    <div className="flex h-8 items-center gap-0.5 rounded-lg px-1" style={{ background: "rgba(255,255,255,0.08)" }}>
      {options.map((o) => {
        const active = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            onClick={() => onChange(o.value)}
            className="h-6 rounded-md px-2.5 text-[12px] font-medium transition-all duration-200"
            style={{
              background: active ? "rgba(255,255,255,0.16)" : "transparent",
              color: active ? activeColor : "rgba(255,255,255,0.55)",
            }}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

interface FormProps {
  nodeId: string;
  onUpdate: (patch: Record<string, unknown>) => void;
}

const ASPECT_RATIOS = [
  { value: "Auto", label: "Auto" },
  { value: "21:9", label: "21:9" },
  { value: "16:9", label: "16:9" },
  { value: "3:2", label: "3:2" },
  { value: "4:3", label: "4:3" },
  { value: "5:4", label: "5:4" },
  { value: "1:1", label: "1:1" },
  { value: "4:5", label: "4:5" },
  { value: "3:4", label: "3:4" },
  { value: "2:3", label: "2:3" },
  { value: "9:16", label: "9:16" },
  { value: "custom", labelKey: "canvas.configForms.custom" },
] as const;

const RESOLUTIONS = [
  { value: "1K", label: "1K" },
  { value: "2K", label: "2K" },
  { value: "4K", label: "4K" },
] as const;

const COUNTS = [1, 2, 3, 4] as const;

function RatioIcon({ ratio, size = 14 }: { ratio?: string; size?: number }) {
  if (!ratio || ratio === "Auto") {
    return <Square className="opacity-50" style={{ width: size, height: size }} strokeWidth={1.5} strokeDasharray="2 1.5" />;
  }
  if (ratio === "custom") {
    return (
      <div
        className="relative"
        style={{
          width: size,
          height: size,
          ...continuousCornerStyle(2),
          border: "1.5px dashed rgba(255,255,255,0.7)",
          background: "rgba(255,255,255,0.10)",
        }}
      >
        <span
          className="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 text-[7px] font-semibold leading-none"
          style={{ color: "rgba(255,255,255,0.85)" }}
        >
          W×H
        </span>
      </div>
    );
  }
  const parts = ratio.split(":").map(Number);
  if (parts.length !== 2 || parts[0] <= 0 || parts[1] <= 0) {
    return <Square className="opacity-50" style={{ width: size, height: size }} strokeWidth={1.5} />;
  }
  const aspect = parts[0] / parts[1];
  let w = size, h = size;
  if (aspect >= 1) { w = size; h = Math.max(5, Math.round(size / aspect)); }
  else { h = size; w = Math.max(5, Math.round(size * aspect)); }
  return (
    <div
      style={{
        width: w,
        height: h,
        ...continuousCornerStyle(2),
        border: "1.5px solid rgba(255,255,255,0.85)",
        background: "rgba(255,255,255,0.18)",
      }}
    />
  );
}

const SUB_COLOR = "rgba(255,255,255,0.5)";
export function ImageGenForm({ nodeId, data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const configuredModel = useCanvasSettingsStore((state) => state.scenarioModels.image.model.trim());
  const nodeModel = data.imageModel?.trim() || configuredModel;
  const modelOptions = useScenarioModelOptions("image_generation", nodeModel);
  const model = nodeModel || modelOptions[0]?.value || "";
  const prompt = data.imagePrompt ?? "";
  const ratio = data.aspectRatio ?? "1:1";
  const resolution = data.resolution ?? "1K";
  const count = data.batchCount ?? 1;
  const inputUrls = data.imageInputUrls ?? [];
  const hasStoryboardTag = !!data._storyboardLabel;
  const hasCreativeTag = !hasStoryboardTag && !!data._creativeLabel;
  const MAX_INPUT_IMAGES = 2;
  const atMaxInput = inputUrls.length >= MAX_INPUT_IMAGES;

  const handleFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    if (atMaxInput) {
      e.target.value = "";
      return;
    }
    void (async () => {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result ?? ""));
        reader.onerror = () => reject(reader.error ?? new Error(t("canvas.configForms.readFileFailed")));
        reader.readAsDataURL(file);
      });
      try {
        const reference = await importCanvasMedia("image", { dataUrl, fileName: file.name });
        onUpdate({ imageInputUrls: [...inputUrls, reference] });
      } catch (error) {
        console.error("[canvas] 参考图入库失败:", error);
      }
    })();
    e.target.value = "";
  };

  const removeInput = (idx: number) => {
    onUpdate({ imageInputUrls: inputUrls.filter((_, i) => i !== idx) });
  };

  const setModel = (next: string) => {
    onUpdate({ imageModel: next });
  };

  /** 比例 / 分辨率 / 自定义宽高 都是 size 的编辑器，一次改动同时写回意图与结果值。 */
  const applyGeometry = (next: { aspectRatio?: string; resolution?: string; customSize?: string }) => {
    const aspectRatio = next.aspectRatio ?? ratio;
    const resolution = next.resolution ?? data.resolution ?? "1K";
    const customSize = next.customSize ?? data.customSize;
    onUpdate({ aspectRatio, resolution, customSize, size: imageSizeFor(aspectRatio, resolution, customSize) });
  };

  const setRatio = (next: string) => {
    applyGeometry({
      aspectRatio: next,
      customSize: next === "custom" && !data.customSize ? "1024x1024" : data.customSize,
    });
  };

  // 每个比例的形状图标映射（下拉项里也要展示）
  const ratioItemIcons: Record<string, React.ReactNode> = React.useMemo(() => {
    const m: Record<string, React.ReactNode> = {};
    for (const r of ASPECT_RATIOS) {
      m[r.value] = <RatioIcon ratio={r.value} size={16} />;
    }
    return m;
  }, []);

  // 自定义宽高：本地表单态 + 持久化字符串 "WxH"
  const initCustom = parseCustomSize(data.customSize) ?? { w: 1024, h: 1024 };
  const [customW, setCustomW] = useState<number>(initCustom.w);
  const [customH, setCustomH] = useState<number>(initCustom.h);

  // customSize 由外部变化时（粘贴分镜、导入资产等）同步本地态
  React.useEffect(() => {
    const parsed = parseCustomSize(data.customSize);
    if (parsed && (parsed.w !== customW || parsed.h !== customH)) {
      setCustomW(parsed.w);
      setCustomH(parsed.h);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data.customSize]);

  const commitCustomSize = (w: number, h: number) => {
    if (!w || !h) return;
    applyGeometry({ customSize: `${w}x${h}` });
  };

  const isCustomRatio = ratio === "custom";
  const renderCustomSizeControls = () => (
    <>
      <DropdownMenuSeparator className="!my-1 !bg-white/[0.08]" />
      <div
        className="px-2.5 pb-1.5 pt-1"
        onClick={(event) => event.stopPropagation()}
        onPointerDown={(event) => event.stopPropagation()}
        onKeyDown={(event) => event.stopPropagation()}
      >
        <DropdownMenuLabel className="!px-0 !pb-1.5 !pt-0 !text-[10px] !font-medium !text-white/40">
          {t("canvas.configForms.customSize")}
        </DropdownMenuLabel>
        <div className="flex items-center gap-1.5">
          <input
            aria-label={t("canvas.configForms.customWidth")}
            type="number"
            min={64}
            max={4096}
            step={64}
            value={customW}
            onChange={(e) => {
              const v = Math.max(64, Math.min(4096, Number(e.target.value) || 64));
              setCustomW(v);
              commitCustomSize(v, customH);
            }}
            className="h-8 w-[76px] rounded-lg border border-white/[0.08] bg-white/[0.08] px-2 text-[12px] font-medium text-white/80 outline-none transition focus:border-white/20 focus:bg-white/[0.11] focus:ring-0"
          />
          <span className="text-[11px] text-white/35">×</span>
          <input
            aria-label={t("canvas.configForms.customHeight")}
            type="number"
            min={64}
            max={4096}
            step={64}
            value={customH}
            onChange={(e) => {
              const v = Math.max(64, Math.min(4096, Number(e.target.value) || 64));
              setCustomH(v);
              commitCustomSize(customW, v);
            }}
            className="h-8 w-[76px] rounded-lg border border-white/[0.08] bg-white/[0.08] px-2 text-[12px] font-medium text-white/80 outline-none transition focus:border-white/20 focus:bg-white/[0.11] focus:ring-0"
          />
        </div>
      </div>
    </>
  );

  const resizeTextarea = (target: HTMLTextAreaElement) => {
    target.style.height = "auto";
    target.style.height = `${Math.min(Math.max(target.scrollHeight, 76), 120)}px`;
  };

  const handleKeyDown = promptKeyHandler(() => void runWorkflow(nodeId));

  return (
    <>
      <div
        className="relative w-full overflow-hidden rounded-2xl border border-white/[0.08] shadow-[0_28px_80px_rgba(0,0,0,0.06),0_11.7px_33.4px_rgba(0,0,0,0.04),0_6.3px_17.9px_rgba(0,0,0,0.04),0_3.5px_10px_rgba(0,0,0,0.03)] backdrop-blur-[20px]"
        style={{
          background: "var(--wf-panel)",
          WebkitBackdropFilter: "blur(20px)",
        }}
        onPointerDown={stopPanelGesture}
        onMouseDown={stopPanelGesture}
      >
        <HoverInfo content={t("canvas.configForms.enlargeEdit")}><button
          type="button"
          onClick={() => setExpanded(true)}
          className="ui-icon-button absolute right-3 top-3 z-10 flex size-8 text-white/70 transition-colors hover:text-white"

        >
          <Maximize2 className="h-4 w-4" />
        </button></HoverInfo>

        <div className="flex flex-wrap items-center gap-1.5 px-4 pb-0 pr-12 pt-3">
          <span className="shrink-0 text-[11px]" style={{ color: SUB_COLOR }}>
            {t("canvas.configForms.inputImageCount", { count: inputUrls.length, max: MAX_INPUT_IMAGES })}
          </span>
          {inputUrls.map((url, idx) => (
            <div
              key={`${idx}-${url.slice(0, 24)}`}
              className="group relative h-10 w-10 shrink-0 overflow-hidden rounded-lg"
              style={{ border: "1px solid rgba(255,255,255,0.15)" }}
            >
              <img src={url} alt={t("canvas.configForms.inputImageAlt", { index: idx + 1 })} className="h-full w-full object-cover" draggable={false} />
              <HoverInfo content={t("canvas.configForms.removeInputImage")}><button
                type="button"
                aria-label={t("canvas.configForms.removeInputImage")}
                onClick={() => removeInput(idx)}
                className="absolute inset-1.5 flex size-7 items-center justify-center rounded-lg opacity-0 transition-opacity duration-100 group-hover:opacity-100 focus-visible:opacity-100"
                style={{ background: "rgba(0,0,0,0.6)" }}

              >
                <X className="h-4 w-4 text-white" />
              </button></HoverInfo>
            </div>
          ))}
          <HoverInfo content={atMaxInput ? t("canvas.configForms.inputImageLimit", { max: MAX_INPUT_IMAGES }) : t("canvas.configForms.addImage")}><button
            type="button"
            onClick={() => {
              if (atMaxInput) return;
              fileInputRef.current?.click();
            }}
            disabled={atMaxInput}
            className="flex size-8 shrink-0 items-center justify-center rounded-[10px] hover:opacity-80 disabled:cursor-not-allowed"
            style={{
              border: atMaxInput ? "1.5px dashed rgba(255,255,255,0.10)" : "1.5px dashed rgba(255,255,255,0.22)",
              background: atMaxInput ? "rgba(255,255,255,0.02)" : "rgba(255,255,255,0.04)",
              opacity: atMaxInput ? 0.4 : 1,
            }}

          >
            <Plus className="h-4 w-4" style={{ color: "rgba(255,255,255,0.6)" }} />
          </button></HoverInfo>
          <input ref={fileInputRef} type="file" accept="image/*" className="hidden" onChange={handleFile} />
        </div>

        {hasStoryboardTag && (
          <div className="flex items-center gap-1.5 px-4 pt-2">
            <span
              className="inline-flex items-center gap-1.5 rounded-xl pl-2.5 pr-1 py-1 text-xs font-medium"
              style={{ background: "rgba(59,130,246,0.15)", color: "#3b82f6" }}
            >
              <span style={{ fontSize: 12 }}>🎬</span>
              {t("canvas.configForms.storyboardPrefix")}·{data._storyboardKey ? t("canvas.nodeToolbar.items." + data._storyboardKey, { defaultValue: data._storyboardLabel }) : data._storyboardLabel}
              <HoverInfo content={t("canvas.configForms.removeStoryboard")}><button aria-label={t("canvas.configForms.removeStoryboard")}
                type="button"
                className="flex size-7 shrink-0 items-center justify-center rounded-lg opacity-70 transition-opacity hover:opacity-100"
                style={{ background: "rgba(59,130,246,0.25)" }}

                onClick={() =>
                  onUpdate({
                    _storyboardLabel: undefined,
                    _storyboardKey: undefined,
                    imagePrompt: "",
                    status: "idle",
                  })
                }
              >
                <X className="size-4" />
              </button></HoverInfo>
            </span>
          </div>
        )}

        {hasCreativeTag && (
          <div className="flex items-center gap-1.5 px-4 pt-2">
            <span
              className="inline-flex items-center gap-1.5 rounded-xl pl-2.5 pr-1 py-1 text-xs font-medium"
              style={{ background: "rgba(4,133,247,0.18)", color: "var(--wf-accent-text)" }}
            >
              <span style={{ fontSize: 12 }}>📚</span>
              {t("canvas.configForms.templatePrefix")}·{data._creativeLabel}
              <HoverInfo content={t("canvas.configForms.removeTemplate")}><button aria-label={t("canvas.configForms.removeTemplate")}
                type="button"
                className="flex size-7 shrink-0 items-center justify-center rounded-lg opacity-70 transition-opacity hover:opacity-100"
                style={{ background: "rgba(4,133,247,0.28)" }}

                onClick={() =>
                  onUpdate({
                    _creativeLabel: undefined,
                    imagePrompt: "",
                    status: "idle",
                  })
                }
              >
                <X className="size-4" />
              </button></HoverInfo>
            </span>
          </div>
        )}

        <div className="relative px-4 pb-2 pt-3">
          <textarea
            value={prompt}
            placeholder={hasStoryboardTag ? t("canvas.configForms.storyboardPromptPlaceholder") : t("canvas.configForms.imagePromptPlaceholder")}
            rows={2}
            onChange={(event) => onUpdate({ imagePrompt: event.target.value })}
            onKeyDown={handleKeyDown}
            onInput={(event) => resizeTextarea(event.currentTarget)}
            className="block min-h-[76px] w-full resize-none border-0 bg-transparent p-0 pr-8 text-[13px] leading-relaxed text-white/[0.88] outline-none placeholder:text-white/40 focus:border-0 focus:outline-none focus:ring-0"
            style={{ maxHeight: 120, scrollbarWidth: "none" }}
          />
          <PromptRestoreButton kind={data.kind} value={prompt} onUpdate={onUpdate} />
        </div>

        <div className="flex items-center justify-between px-3 pb-3 pt-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            <ChipSelect
              value={model}
              options={modelOptions}
              onChange={setModel}
            />
            <ChipSelect
              value={ratio}
              options={ASPECT_RATIOS.map((r) => ({ value: r.value, label: "labelKey" in r ? t(r.labelKey) : r.label }))}
              onChange={setRatio}
              icon={<RatioIcon ratio={ratio} size={16} />}
              itemIcons={ratioItemIcons}
              keepOpenOnSelectValues={["custom"]}
              footer={isCustomRatio ? renderCustomSizeControls() : null}
            />
            <ChipSelect
              value={resolution}
              options={RESOLUTIONS.map((r) => ({ value: r.value, label: r.label }))}
              onChange={(resolution) => applyGeometry({ resolution })}
            />
            <ChipSelect
              value={String(count)}
              options={COUNTS.map((n) => ({ value: String(n), label: `${n}x` }))}
              onChange={(v) => onUpdate({ batchCount: Number(v) })}
            />
          </div>
          <RunButton disabled={!prompt.trim()} onClick={() => void runWorkflow(nodeId)} />
        </div>
      </div>

      <CanvasPromptDialog
        open={expanded}
        onOpenChange={setExpanded}
        value={prompt}
        onChange={(imagePrompt) => onUpdate({ imagePrompt })}
        onRun={() => void runWorkflow(nodeId)}
      >
        <ChipSelect
          value={model}
          options={modelOptions}
          onChange={setModel}
        />
        <ChipSelect
          value={ratio}
          options={ASPECT_RATIOS.map((r) => ({ value: r.value, label: "labelKey" in r ? t(r.labelKey) : r.label }))}
          onChange={setRatio}
          icon={<RatioIcon ratio={ratio} size={16} />}
          itemIcons={ratioItemIcons}
          keepOpenOnSelectValues={["custom"]}
          footer={isCustomRatio ? renderCustomSizeControls() : null}
        />
        <ChipSelect
          value={resolution}
          options={RESOLUTIONS.map((r) => ({ value: r.value, label: r.label }))}
          onChange={(resolution) => applyGeometry({ resolution })}
        />
        <ChipSelect
          value={String(count)}
          options={COUNTS.map((n) => ({ value: String(n), label: `${n}x` }))}
          onChange={(v) => onUpdate({ batchCount: Number(v) })}
        />
      </CanvasPromptDialog>
    </>
  );
}

export function VideoGenForm({ nodeId, data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const configuredModel = useCanvasSettingsStore((state) => state.scenarioModels.video.model.trim());
  const nodeModel = data.videoModel?.trim() || configuredModel;
  const modelOptions = useScenarioModelOptions("video_generation", nodeModel);
  const selectedModel = nodeModel || modelOptions[0]?.value || "";
  const prompt = data.videoPrompt ?? "";

  const resizeTextarea = (target: HTMLTextAreaElement) => {
    target.style.height = "auto";
    target.style.height = `${Math.min(Math.max(target.scrollHeight, 76), 120)}px`;
  };

  const handleKeyDown = promptKeyHandler(() => void runWorkflow(nodeId));

  return (
    <>
      <div
        className="w-full overflow-hidden rounded-2xl border border-white/[0.08] shadow-[0_28px_80px_rgba(0,0,0,0.06),0_11.7px_33.4px_rgba(0,0,0,0.04),0_6.3px_17.9px_rgba(0,0,0,0.04),0_3.5px_10px_rgba(0,0,0,0.03)] backdrop-blur-[20px]"
        style={{
          background: "var(--wf-panel)",
          WebkitBackdropFilter: "blur(20px)",
        }}
        onPointerDown={stopPanelGesture}
        onMouseDown={stopPanelGesture}
      >
        <div className="relative px-4 pb-2 pt-3">
          <HoverInfo content={t("canvas.configForms.enlargeEdit")}><button
            type="button"

            onClick={() => setExpanded(true)}
            className="ui-icon-button absolute right-3 top-3 z-10 flex size-8 text-white/70 transition-colors hover:text-white"
          >
            <Maximize2 className="h-4 w-4" />
          </button></HoverInfo>
          <textarea
            value={prompt}
            placeholder={t("canvas.configForms.videoPromptPlaceholder")}
            rows={2}
            onChange={(event) => onUpdate({ videoPrompt: event.target.value })}
            onKeyDown={handleKeyDown}
            onInput={(event) => resizeTextarea(event.currentTarget)}
            className="block min-h-[76px] w-full resize-none border-0 bg-transparent p-0 pr-8 text-[13px] leading-relaxed text-white/[0.88] outline-none placeholder:text-white/40 focus:border-0 focus:outline-none focus:ring-0"
            style={{ maxHeight: 120, scrollbarWidth: "none" }}
          />
          <PromptRestoreButton kind={data.kind} value={prompt} onUpdate={onUpdate} />
        </div>

        <div className="flex items-center justify-between px-3 pb-3 pt-1">
          <div className="flex min-w-0 items-center gap-1.5">
            <ChipSelect
              value={selectedModel}
              options={modelOptions}
              onChange={(videoModel) => onUpdate({ videoModel })}
            />
          </div>
          <RunButton disabled={!prompt.trim()} onClick={() => void runWorkflow(nodeId)} />
        </div>
      </div>

      <CanvasPromptDialog
        open={expanded}
        onOpenChange={setExpanded}
        value={prompt}
        onChange={(videoPrompt) => onUpdate({ videoPrompt })}
        onRun={() => void runWorkflow(nodeId)}
      >
        <ChipSelect
          value={selectedModel}
          options={modelOptions}
          onChange={(videoModel) => onUpdate({ videoModel })}
        />
      </CanvasPromptDialog>
    </>
  );
}

export function ScriptGenForm({ data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  const options = useScenarioModelOptions("text", data.model);
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center gap-1.5">
        <ChipSelect
          value={data.model ?? options[0]?.value ?? ""}
          options={options}
          onChange={(model) => onUpdate({ model })}
        />
      </div>
      <PromptArea
        value={data.prompt ?? ""}
        placeholder={t("canvas.configForms.scriptPromptPlaceholder")}
        onChange={(prompt) => onUpdate({ prompt })}
      />
      <PromptRestoreButton kind={data.kind} value={data.prompt ?? ""} onUpdate={onUpdate} />
    </div>
  );
}

export function ImageEditForm({ data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-2.5">
      <SegmentedChips
        value={data.editMode ?? "crop"}
        options={[
          { value: "crop", label: t("canvas.configForms.crop") },
          { value: "remove-bg", label: t("canvas.configForms.removeBackground") },
          { value: "upscale", label: t("canvas.configForms.upscale") },
          { value: "repaint", label: t("canvas.configForms.repaint") },
        ]}
        onChange={(editMode) => onUpdate({ editMode })}
      />
    </div>
  );
}

export function ImageCompareForm({ data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-2">
      <CanvasInput
        placeholder={t("canvas.configForms.imageAPlaceholder")}
        value={data.leftImageUrl ?? ""}
        onChange={(e) => onUpdate({ leftImageUrl: e.target.value })}
      />
      <CanvasInput
        placeholder={t("canvas.configForms.imageBPlaceholder")}
        value={data.rightImageUrl ?? ""}
        onChange={(e) => onUpdate({ rightImageUrl: e.target.value })}
      />
    </div>
  );
}

export function VideoStitchForm({ data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  const urls = data.inputVideoUrls ?? [];
  return (
    <div className="flex flex-col gap-1.5">
      {urls.map((url, i) => (
        <div key={i} className="flex items-center gap-1.5">
          <span className="shrink-0 text-[10px]" style={{ color: "rgba(248,248,248,0.35)" }}>
            #{i + 1}
          </span>
          <CanvasInput
            style={{ flex: 1 }}
            value={url}
            onChange={(e) => {
              const next = [...urls];
              next[i] = e.target.value;
              onUpdate({ inputVideoUrls: next });
            }}
          />
          <button
            className="shrink-0 rounded px-1.5 py-0.5 text-[10px] transition-colors hover:bg-white/10"
            style={{ color: "rgba(239,68,68,0.7)" }}
            onClick={() => {
              const next = urls.filter((_, j) => j !== i);
              onUpdate({ inputVideoUrls: next });
            }}
          >
            ✕
          </button>
        </div>
      ))}
      <button
        className="self-start rounded-lg px-2.5 py-1 text-[11px] transition-all duration-200 hover:bg-white/10"
        style={{ color: "rgba(59,130,246,0.8)", border: "1px dashed rgba(59,130,246,0.3)" }}
        onClick={() => onUpdate({ inputVideoUrls: [...urls, ""] })}
      >
        {t("canvas.configForms.addSegment")}
      </button>
    </div>
  );
}

const AUDIO_FORMATS = [
  { value: "mp3", label: "MP3" },
  { value: "wav", label: "WAV" },
  { value: "pcm", label: "PCM" },
  { value: "opus", label: "OPUS" },
];

type AudioDirection = "transcribe" | "synthesize";

export function AudioForm({ nodeId, data, onUpdate }: { data: CreativeNodeData } & FormProps) {
  const { t } = useTranslation();
  const direction: AudioDirection =
    data.audioOperation === "speech_synthesize" ? "synthesize" : "transcribe";
  const options = useScenarioModelOptions(
    direction === "synthesize" ? "text_to_speech" : "speech_to_text",
    data.audioModel,
  );
  const fileRef = useRef<HTMLInputElement>(null);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const pickAudio = async (file?: File) => {
    if (!file) return;
    setImporting(true);
    setError(null);
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = () => reject(reader.error ?? new Error(t("canvas.configForms.readFileFailed")));
        reader.readAsDataURL(file);
      });
      // 与图片同一套规则：字节进制品库，节点只留 artifact 引用。
      const uri = await importCanvasMedia("audio", {
        dataUrl,
        fileName: file.name,
        mediaType: file.type || undefined,
      });
      onUpdate({ audioReference: uri, audioReferenceName: file.name });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : t("canvas.configForms.audioImportFailed"));
    } finally {
      setImporting(false);
    }
  };

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center gap-1.5">
        <SegmentedChips<AudioDirection>
          value={direction}
          options={[
            { value: "transcribe", label: t("canvas.configForms.transcribe") },
            { value: "synthesize", label: t("canvas.configForms.synthesize") },
          ]}
          onChange={(next) =>
            onUpdate({
              audioOperation:
                next === "synthesize" ? "speech_synthesize" : "speech_transcribe",
            })
          }
        />
        <ChipSelect
          value={data.audioModel ?? options[0]?.value ?? ""}
          options={options}
          onChange={(audioModel) => onUpdate({ audioModel })}
        />
        <div className="ml-auto">
          <RunButton
            disabled={!options.length}
            title={t("canvas.configForms.runAudioNode")}
            onClick={() => void runWorkflow(nodeId)}
          />
        </div>
      </div>

      {direction === "synthesize" ? (
        <>
          <PromptArea
            value={data.prompt ?? ""}
            placeholder={t("canvas.configForms.ttsTextPlaceholder")}
            onChange={(prompt) => onUpdate({ prompt })}
          />
          <div className="flex items-center gap-1.5">
            <CanvasInput
              className="flex-1"
              value={data.audioVoice ?? ""}
              placeholder={t("canvas.configForms.voiceIdPlaceholder")}
              onChange={(event) => {
                event.stopPropagation();
                onUpdate({ audioVoice: event.target.value });
              }}
              onKeyDown={(event) => event.stopPropagation()}
            />
            <ChipSelect
              value={data.audioFormat ?? "mp3"}
              options={AUDIO_FORMATS}
              onChange={(audioFormat) => onUpdate({ audioFormat })}
            />
          </div>
        </>
      ) : (
        <>
          <button
            type="button"
            disabled={importing}
            onClick={() => fileRef.current?.click()}
            className="flex h-8 items-center justify-center gap-1.5 rounded-lg text-[12px] font-medium transition-colors hover:bg-white/12 disabled:opacity-50"
            style={{
              background: "rgba(255,255,255,0.08)",
              color: "rgba(255,255,255,0.75)",
            }}
          >
            <Plus className="h-4 w-4" />
            {importing
              ? t("canvas.configForms.importingAudio")
              : data.audioReference
                ? t("canvas.configForms.reselectAudio")
                : t("canvas.configForms.selectAudio")}
          </button>
          {/* 音频文件必须走原生选择：画布只能拿到路径，字节由内核读取。 */}
          <input
            ref={fileRef}
            type="file"
            accept="audio/*"
            className="hidden"
            onChange={(event) => void pickAudio(event.target.files?.[0])}
          />
          {(data.audioReferenceName ?? data.audioReference) && (
            <HoverInfo content={String(data.audioReferenceName ?? data.audioReference)}><p
              className="truncate text-[10px]"
              style={{ color: "rgba(248,248,248,0.4)" }}

            >
              {String(data.audioReferenceName ?? data.audioReference)}
            </p></HoverInfo>
          )}
        </>
      )}

      {error && (
        <p className="text-[10px]" style={{ color: "rgba(248,113,113,0.9)" }}>
          {error}
        </p>
      )}
    </div>
  );
}

export function GenericConfigForm({ data }: { data: WorkflowNodeData }) {
  const { t } = useTranslation();
  return (
    <div
      className="flex flex-col items-center justify-center rounded-xl py-8"
      style={{
        background: "rgba(255,255,255,0.02)",
        border: "1px dashed rgba(255,255,255,0.08)",
      }}
    >
      <span className="text-xs" style={{ color: "rgba(248,248,248,0.3)" }}>
        {t("canvas.configForms.nodeConfigTitle", { label: data.label })}
      </span>
      <span className="mt-1 text-[10px]" style={{ color: "rgba(248,248,248,0.2)" }}>
        {t("canvas.configForms.noExtraConfig")}
      </span>
    </div>
  );
}
