import { useTranslation } from "react-i18next";
import { CanvasPromptDialog, promptKeyHandler } from "./CanvasPromptDialog";
import { HoverInfo } from "../../../components/ui/HoverInfo";
import { useMemo, useRef, useState } from "react";
import { ArrowUp, Check, ChevronDown, Maximize2, Sparkles } from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "../../../components/shadcn/dropdown-menu";
import type { CreativeNodeData } from "../types";
import { useCreativeStore } from "../store/creativeStore";
import { runWorkflow } from "../utils/workflowExecutor";
import { useScenarioModelOptions } from "../store/canvasSettingsStore";
import { useCanvasMediaSrc } from "../utils/canvasMedia";
import { PromptRestoreButton } from "./PromptRestoreButton";

interface Props {
  nodeId: string;
  data: CreativeNodeData;
  onUpdate: (patch: Record<string, unknown>) => void;
}

function stopPanelGesture(event: React.SyntheticEvent) {
  event.stopPropagation();
}

export function TextGenEditorPanel({ nodeId, data, onUpdate }: Props) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const isImageToPrompt = data.creativeActionKey === "image-to-prompt";
  const models = useScenarioModelOptions("text", data.model);
  const selectedModel = data.model ?? models[0]?.value ?? "";
  const selectedModelLabel =
    models.find((model) => model.value === selectedModel)?.label ?? t("canvas.modelSettings.noModel");
  const upstreamImage = useCreativeStore((state) => {
    if (!isImageToPrompt) return "";
    const edge = state.edges.find((item) => item.target === nodeId);
    const source = edge ? state.nodes.find((node) => node.id === edge.source)?.data.imageUrl : undefined;
    return typeof source === "string" ? source : "";
  });
  const upstreamSrc = useCanvasMediaSrc(upstreamImage);
  const placeholder = useMemo(
    () => (isImageToPrompt ? t("canvas.textEditor.imagePrompt") : t("canvas.prompt.placeholder")),
    [isImageToPrompt, t],
  );

  const resizeTextarea = (target: HTMLTextAreaElement) => {
    target.style.height = "auto";
    target.style.height = `${Math.min(Math.max(target.scrollHeight, 76), 120)}px`;
  };

  const handleKeyDown = promptKeyHandler(() => void runWorkflow(nodeId));

  const handleChange = (value: string) => {
    onUpdate({ prompt: value });
  };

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
      onKeyDown={stopPanelGesture}
    >
      {isImageToPrompt && (
        <div className="flex items-center gap-2 px-4 pb-0 pt-3">
          {upstreamSrc ? (
            <img
              src={upstreamSrc}
              alt={t("canvas.textEditor.upstreamImage")}
              draggable={false}
              onDragStart={(event) => event.preventDefault()}
              className="pointer-events-none h-10 w-10 select-none rounded-lg object-cover ring-1 ring-white/10"
            />
          ) : (
            <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-white/[0.05] text-white/35">
              <Sparkles className="h-4 w-4" />
            </div>
          )}
          <span className="text-[10px] text-white/40">{upstreamImage ? t("canvas.textEditor.connected") : t("canvas.textEditor.waiting")}</span>
        </div>
      )}

      <div className="relative px-4 pb-2 pt-3">
        <HoverInfo content={t("canvas.configForms.enlargeEdit")}><button
          type="button"
          aria-label={t("canvas.configForms.enlargeEdit")}
          onClick={() => setExpanded(true)}
          className="ui-icon-button absolute right-3 top-3 z-10 flex size-8 text-white/70 transition-colors hover:text-white"
        >
          <Maximize2 className="h-4 w-4" />
        </button></HoverInfo>
        <textarea
          ref={textareaRef}
          value={data.prompt ?? ""}
          placeholder={placeholder}
          rows={2}
          onChange={(event) => handleChange(event.target.value)}
          onKeyDown={handleKeyDown}
          onInput={(event) => resizeTextarea(event.currentTarget)}
          className="block min-h-[76px] w-full resize-none border-0 bg-transparent p-0 pr-8 text-[13px] leading-relaxed text-white/[0.88] outline-none placeholder:text-white/40 focus:border-0 focus:outline-none focus:ring-0"
          style={{ maxHeight: 120, scrollbarWidth: "none" }}
        />
        <PromptRestoreButton kind={data.kind} value={data.prompt ?? ""} onUpdate={onUpdate} />
      </div>

      <div className="flex items-center justify-between gap-2 px-3.5 pb-3.5 pt-1">
        <DropdownMenu>
          <HoverInfo content={t("composer.selectModel")}>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="sm"
                aria-label={t("composer.selectModel")}
                className="h-8 min-w-0 max-w-[260px] shrink gap-2 rounded-[10px] bg-[var(--wf-control)] px-3 text-[13px] font-medium text-white hover:bg-white/[0.12] hover:text-white/75 focus-visible:ring-1 focus-visible:ring-white/20 data-[state=open]:bg-white/[0.12]"
              >
                <span className="truncate">{selectedModelLabel}</span>
                <ChevronDown className="h-4 w-4 shrink-0 text-white/40" />
              </Button>
            </DropdownMenuTrigger>
          </HoverInfo>
          <DropdownMenuContent
            align="start"
            sideOffset={6}
            motionTone="compact"
            className="wf-floating-layer !w-[min(252px,calc(100vw-24px))] !rounded-[14px] !border-white/10 !bg-[var(--wf-panel)] !p-1.5"
          >
            {models.map((model) => (
              <DropdownMenuItem
                key={model.value}
                disabled={!model.value}
                onSelect={() => onUpdate({ model: model.value })}
                aria-current={!!model.value && model.value === selectedModel}
                className="!h-9 !rounded-[10px] !px-2.5 !text-[13px] !text-white data-[highlighted]:!bg-white/10 aria-[current=true]:!bg-[var(--wf-accent-soft)] aria-[current=true]:!text-[var(--wf-accent-text)]"
              >
                <span className="truncate">{model.label}</span>
                {!!model.value && model.value === selectedModel && <Check aria-hidden className="ml-auto size-4 shrink-0" />}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
        <HoverInfo content={t("canvas.prompt.run")}><button
          type="button"
          disabled={!data.prompt?.trim()}
          onClick={() => void runWorkflow(nodeId)}
          aria-label={t("canvas.prompt.run")} className="flex size-8 shrink-0 items-center justify-center rounded-[10px] bg-[var(--wf-accent)] text-white transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <ArrowUp className="h-4 w-4" />
        </button></HoverInfo>
      </div>
    </div>
    <CanvasPromptDialog
      open={expanded}
      onOpenChange={setExpanded}
      value={data.prompt ?? ""}
      placeholder={placeholder}
      onChange={(prompt) => onUpdate({ prompt })}
      onRun={() => void runWorkflow(nodeId)}
    />
    </>
  );
}
