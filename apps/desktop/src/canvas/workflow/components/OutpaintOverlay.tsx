import { HoverInfo } from "../../../components/ui/HoverInfo";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { createPortal } from "react-dom";
import {
  ChevronDown,
  Image as ImageIcon,
  Maximize2,
  MessageCircle,
  Send,
  Sparkles,
  X,
} from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../../../components/shadcn/dropdown-menu";
import { Textarea } from "../../../components/shadcn/textarea";
import { useCanvasSettingsStore } from "../store/canvasSettingsStore";
import { useCanvasMediaSrc } from "../utils/canvasMedia";

interface Props {
  imageUrl: string;
  itemName: string;
  onCancel: () => void;
}

type Message = {
  id: number;
  content: string;
};

function SettingMenu({ label, value, options, onChange }: {
  label: string;
  value: string;
  options: string[];
  onChange: (value: string) => void;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          className="flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-left transition-colors hover:bg-white/[0.08]"
        >
          <span className="text-[11px] text-white/40">{label}</span>
          <span className="max-w-[92px] truncate text-[12px] font-medium text-white/82">{value}</span>
          <ChevronDown className="h-4 w-4 shrink-0 text-white/35" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="!z-[11000] min-w-[150px] !bg-[rgba(28,28,34,0.96)] !text-white">
        {options.map((option) => (
          <DropdownMenuItem
            key={option}
            onClick={() => onChange(option)}
            className="!text-[12px] !text-white/85 data-[highlighted]:!bg-white/10"
          >
            {option}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function OutpaintOverlay({ imageUrl, itemName, onCancel }: Props) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState("");
  const configuredImageModel = useCanvasSettingsStore((state) => state.scenarioModels.image.model.trim());
  const previewSrc = useCanvasMediaSrc(imageUrl);
  const [model, setModel] = useState("");
  const [resolution, setResolution] = useState("4K");
  const [thinkingLevel, setThinkingLevel] = useState(t("canvas.outpaint.medium"));
  const [preset, setPreset] = useState(t("canvas.outpaint.preset"));
  const [messages, setMessages] = useState<Message[]>([]);
  const selectedModel = model.trim() || configuredImageModel;
  const modelOptions = selectedModel ? [selectedModel] : [t("canvas.outpaint.chooseModel")];

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onCancel]);

  const sendMessage = () => {
    const content = draft.trim() || t("canvas.outpaint.defaultPrompt");
    setMessages((current) => [...current, { id: Date.now(), content }]);
    setDraft("");
  };

  return createPortal(
    <div
      className="wf-floating-layer fixed inset-0 z-[10000] overflow-hidden bg-[var(--wf-base)]"
      onMouseDown={(event) => event.stopPropagation()}
      onDoubleClick={(event) => event.stopPropagation()}
      onContextMenu={(event) => event.stopPropagation()}
    >
      <div className="absolute inset-0" onClick={onCancel} />

      <header className="absolute left-6 right-6 top-5 z-10 flex items-center justify-between">
        <div className="flex min-w-0 items-center gap-3 rounded-2xl border border-white/10 bg-[var(--wf-panel)] px-3 py-2 backdrop-blur-xl">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-white/[0.08] text-white/75">
            <Maximize2 className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h1 className="text-[14px] font-semibold text-white/90">{t("canvas.outpaint.title")}</h1>
              <span className="text-[11px] text-white/35">·</span>
              <span className="max-w-[260px] truncate text-[11px] text-white/45">{itemName}</span>
            </div>
            <p className="text-[10px] text-white/30">{t("canvas.outpaint.subtitle")}</p>
          </div>
        </div>
        <HoverInfo content={t("canvas.common.close")}><button
          type="button"
          onClick={onCancel}
          aria-label={t("canvas.outpaint.close")} className="flex size-8 shrink-0 items-center justify-center rounded-[10px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white/60 hover:bg-white/10 hover:text-white"

        >
          <X className="h-4 w-4" />
        </button></HoverInfo>
      </header>

      <main className="absolute inset-0 flex items-center justify-center px-8 pb-[238px] pt-24">
        <div className="relative inline-flex max-h-full max-w-full overflow-hidden rounded-lg bg-black/25 shadow-[0_20px_80px_rgba(0,0,0,0.32)]">
          {previewSrc && (
            <img
              src={previewSrc}
              alt={itemName}
              className="block max-h-[calc(100vh-300px)] max-w-[calc(100vw-64px)] rounded-lg object-contain"
              draggable={false}
            />
          )}
          <div className="absolute bottom-3 left-4 flex items-center gap-1.5 text-[10px] text-white/35">
            <ImageIcon className="h-4 w-4" />
            {t("canvas.outpaint.originalPreview")}
          </div>
        </div>
      </main>

      <section className="absolute bottom-5 left-1/2 z-10 w-[min(610px,calc(100vw-48px))] -translate-x-1/2 rounded-2xl border border-white/10 bg-[var(--wf-panel)] p-3 shadow-[0_16px_50px_rgba(0,0,0,0.45)] backdrop-blur-2xl">
        {messages.length > 0 && (
          <div className="mb-2 flex max-h-9 items-center gap-2 overflow-x-auto px-1 text-[11px] text-white/50">
            <MessageCircle className="h-4 w-4 shrink-0 text-blue-400" />
            {messages[messages.length - 1].content}
          </div>
        )}
        <div className="flex items-start gap-2">
          <Sparkles className="mt-2 h-4 w-4 shrink-0 text-white/45" />
          <Textarea
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
                event.preventDefault();
                sendMessage();
              }
            }}
            placeholder={t("canvas.outpaint.placeholder")}
            className="min-h-[58px] flex-1 resize-none border-0 bg-transparent px-0 py-1.5 !text-[12px] !text-white/85 shadow-none placeholder:!text-white/30 focus-visible:!ring-0"
          />
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-1 border-t border-white/[0.08] pt-2">
          <SettingMenu
            label={t("canvas.outpaint.model")}
            value={selectedModel || t("canvas.outpaint.chooseModel")}
            options={modelOptions}
            onChange={(next) => setModel(next === t("canvas.outpaint.chooseModel") ? "" : next)}
          />
          <SettingMenu label={t("canvas.outpaint.resolution")} value={resolution} options={["1K", "2K", "4K"]} onChange={setResolution} />
          <SettingMenu label={t("canvas.outpaint.thinkingLevel")} value={thinkingLevel} options={[t("canvas.outpaint.simple"), t("canvas.outpaint.medium"), t("canvas.outpaint.deep")]} onChange={setThinkingLevel} />
          <SettingMenu
            label={t("canvas.outpaint.preset")}
            value={preset}
            options={["1.5x", "2x", "8:1", "4:1", "21:9", "16:9", "3:2", "5:4", "4:3", "1:1", "3:4", "4:5", "2:3", "9:16", "1:4", "1:8"]}
            onChange={setPreset}
          />
          <div className="mx-1 h-5 w-px bg-white/10" />
          <HoverInfo content={t("canvas.outpaint.send")}><Button
            onClick={sendMessage}
            size="icon"
            aria-label={t("canvas.outpaint.send")}

            className="ml-auto h-9 w-9 rounded-full bg-white text-black hover:bg-white/90"
          >
            <Send className="h-4 w-4" />
          </Button></HoverInfo>
        </div>
        <div className="mt-1 flex items-center justify-center text-[10px] text-white/25">{t("canvas.outpaint.shortcut")}</div>
      </section>
    </div>,
    document.body,
  );
}
