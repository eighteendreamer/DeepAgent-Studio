import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { HoverInfo } from "../../../../components/ui/HoverInfo";
import { memo, useCallback, useState, useMemo, useEffect, useRef } from "react";
import { VirtualList, type VirtualListPosition } from "../../../../components/ui/VirtualList";
import {
  Activity,
  Bot,
  CheckCircle2,
  CircleAlert,
  Cpu,
  Eye,
  EyeOff,
  Globe,
  ImagePlus,
  ListChecks,
  Pencil,
  Plus,
  RefreshCw,
  Rocket,
  RotateCcw,
  Search,
  Server,
  Shield,
  Settings2,
  Sparkles,
  Trash2,
  X,
  XCircle,
  Zap,
  Check,
  ChevronDown,
} from "lucide-react";
import { CanvasDialogHeader } from "../CanvasFields";
import { Button } from "../../../../components/shadcn/button";
import { Checkbox } from "../../../../components/shadcn/checkbox";
import {
  Dialog,
  DialogContent,
  DialogTitle,
} from "../../../../components/shadcn/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "../../../../components/shadcn/dropdown-menu";
import { Input } from "../../../../components/shadcn/input";
import { Label } from "../../../../components/shadcn/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../../../../components/shadcn/select";
import { cn } from "../../../../components/shadcn/utils";
import { ToggleSwitch } from "../../../../components/ui/ToggleSwitch";
import {
  useCanvasSettingsStore,
  type ModelProtocol,
  type ModelProvider,
  type ProviderModelConfig,
  type ModelScenario,
} from "../../store/canvasSettingsStore";

// ============================================================================
// 图片压缩与处理工具函数
// ============================================================================

function processImageFile(file: File, callback: (dataUrl: string) => void) {
  if (!file.type.startsWith("image/")) return;
  const reader = new FileReader();
  reader.onload = () => {
    const result = reader.result as string;
    const img = new Image();
    img.onload = () => {
      const canvas = document.createElement("canvas");
      const maxDim = 128;
      let w = img.width;
      let h = img.height;
      if (w > h) {
        if (w > maxDim) {
          h = Math.round((h * maxDim) / w);
          w = maxDim;
        }
      } else {
        if (h > maxDim) {
          w = Math.round((w * maxDim) / h);
          h = maxDim;
        }
      }
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (ctx) {
        ctx.drawImage(img, 0, 0, w, h);
        callback(canvas.toDataURL("image/png"));
      } else {
        callback(result);
      }
    };
    img.onerror = () => callback(result);
    img.src = result;
  };
  reader.readAsDataURL(file);
}

export function getEffectiveLogo(provider: { name?: string; logo?: string; baseUrl?: string }): string {
  if (provider.logo && provider.logo.trim()) {
    return provider.logo.trim();
  }
  const name = (provider.name || "").toLowerCase();
  const url = (provider.baseUrl || "").toLowerCase();
  if (name.includes("deepseek") || url.includes("deepseek")) return "deepseek";
  if (name.includes("openai") || name.includes("gpt") || url.includes("openai")) return "openai";
  if (name.includes("claude") || name.includes("anthropic") || url.includes("anthropic")) return "anthropic";
  if (name.includes("gemini") || name.includes("google") || url.includes("generativelanguage")) return "gemini";
  if (name.includes("silicon") || name.includes("硅基") || url.includes("siliconflow")) return "siliconflow";
  if (name.includes("ollama") || url.includes("11434")) return "ollama";
  if (name.includes("kimi") || name.includes("moonshot") || url.includes("moonshot")) return "moonshot";
  if (name.includes("智谱") || name.includes("glm") || url.includes("bigmodel")) return "zhipu";
  if (name.includes("千问") || name.includes("qwen") || url.includes("dashscope")) return "qwen";
  if (name.includes("azure")) return "azure";
  return "server";
}

export function ProviderLogo({
  logo,
  name,
  size = "md",
  className = "",
}: {
  logo?: string;
  name?: string;
  size?: "xs" | "sm" | "md" | "lg" | "xl";
  className?: string;
}) {
  const { t } = useTranslation();
  const effective = getEffectiveLogo({ logo, name });

  const sizeClasses = {
    xs: "h-5 w-5 rounded text-[10px]",
    sm: "h-7 w-7 rounded-lg text-xs",
    md: "h-9 w-9 rounded-xl text-sm",
    lg: "h-11 w-11 rounded-xl text-base",
    xl: "h-14 w-14 rounded-2xl text-xl",
  }[size];

  const iconSizes = {
    xs: 11,
    sm: 13,
    md: 16,
    lg: 20,
    xl: 26,
  }[size];

  // 自定义图片链接
  if (
    effective.startsWith("http://") ||
    effective.startsWith("https://") ||
    effective.startsWith("data:image/")
  ) {
    return (
      <div
        className={`relative flex shrink-0 items-center justify-center overflow-hidden border border-white/10 bg-white/[0.04] p-1 ${sizeClasses} ${className}`}
      >
        <img
          src={effective}
          alt={name || "logo"}
          className="h-full w-full object-contain"
          onError={(e) => {
            (e.target as HTMLElement).style.display = "none";
          }}
        />
      </div>
    );
  }

  // 自定义 Emoji
  if (/\p{Emoji}/u.test(effective) && effective.length <= 4) {
    return (
      <div
        className={`flex shrink-0 items-center justify-center border border-white/10 bg-white/[0.04] select-none ${sizeClasses} ${className}`}
      >
        <span>{effective}</span>
      </div>
    );
  }

  switch (effective) {
    case "deepseek":
      return (
        <HoverInfo content="DeepSeek"><div
          className={`flex shrink-0 items-center justify-center border border-[#339CFF]/30 bg-[#339CFF]/15 text-[#339CFF] shadow-[0_0_12px_rgba(51,156,255,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" className="w-[62%] h-[62%]">
            <path
              d="M3.5 13.5C3.5 13.5 5 10 9 10C13 10 14.5 13 18 13C20.5 13 21.5 11 21.5 11M16.5 7.5C18 8.5 19.5 8 20.5 7M7.5 6.5C6 6.5 4.5 7.5 3.5 9M3.5 13.5C3.5 16.5 6.5 19 10.5 19C15 19 18 17 19.5 17C21 17 21.5 17.8 22 18.5"
              stroke="currentColor"
              strokeWidth="2.2"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <circle cx="16" cy="6.5" r="1.3" fill="currentColor" />
          </svg>
        </div></HoverInfo>
      );
    case "openai":
      return (
        <HoverInfo content="OpenAI"><div
          className={`flex shrink-0 items-center justify-center border border-[#10A37F]/30 bg-[#10A37F]/15 text-[#10A37F] shadow-[0_0_12px_rgba(16,163,127,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" className="w-[62%] h-[62%]">
            <path
              d="M20.5 10.5C20.2 8.7 18.9 7.4 17.2 7.1C16.9 5.3 15.3 4 13.5 4C12.4 4 11.4 4.5 10.8 5.3C10.2 5 9.4 4.9 8.7 5.1C7 5.6 5.8 7.1 5.8 8.9C4.3 9.4 3.3 10.8 3.3 12.5C3.3 14.3 4.4 15.8 6 16.3C6.3 18.1 7.6 19.4 9.3 19.7C9.6 21.5 11.2 22.8 13 22.8C14.1 22.8 15.1 22.3 15.7 21.5C16.3 21.8 17.1 21.9 17.8 21.7C19.5 21.2 20.7 19.7 20.7 17.9C22.2 17.4 23.2 16 23.2 14.3C23.2 12.5 22.1 11 20.5 10.5Z"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </div></HoverInfo>
      );
    case "anthropic":
    case "claude":
      return (
        <HoverInfo content="Anthropic Claude"><div
          className={`flex shrink-0 items-center justify-center border border-[#D97757]/30 bg-[#D97757]/15 text-[#D97757] shadow-[0_0_12px_rgba(217,119,87,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="currentColor" className="w-[60%] h-[60%]">
            <path d="M13.8 4L21 19.5H16.8L15.3 16.2H8.7L7.2 19.5H3L10.2 4H13.8ZM12 8.8L9.9 13.4H14.1L12 8.8Z" />
          </svg>
        </div></HoverInfo>
      );
    case "gemini":
      return (
        <HoverInfo content="Google Gemini"><div
          className={`flex shrink-0 items-center justify-center border border-[#4285F4]/30 bg-[#4285F4]/15 text-[#4285F4] shadow-[0_0_12px_rgba(66,133,244,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" className="w-[64%] h-[64%]">
            <path
              d="M12 2C12 7.52 7.52 12 2 12C7.52 12 12 16.48 12 22C12 16.48 16.48 12 22 12C16.48 12 12 7.52 12 2Z"
              fill="url(#gemini-logo-grad)"
            />
            <defs>
              <linearGradient id="gemini-logo-grad" x1="2" y1="2" x2="22" y2="22" gradientUnits="userSpaceOnUse">
                <stop stopColor="#4285F4" />
                <stop offset="0.5" stopColor="#9B72CB" />
                <stop offset="1" stopColor="#D96570" />
              </linearGradient>
            </defs>
          </svg>
        </div></HoverInfo>
      );
    case "siliconflow":
      return (
        <HoverInfo content="SiliconFlow"><div
          className={`flex shrink-0 items-center justify-center border border-[#8B5CF6]/30 bg-[#8B5CF6]/15 text-[#8B5CF6] shadow-[0_0_12px_rgba(139,92,246,0.15)] ${sizeClasses} ${className}`}

        >
          <Cpu size={iconSizes} strokeWidth={2} />
        </div></HoverInfo>
      );
    case "ollama":
      return (
        <HoverInfo content={t("canvas.modelSettings.localOllama")}><div
          className={`flex shrink-0 items-center justify-center border border-white/25 bg-white/10 text-white shadow-[0_0_12px_rgba(255,255,255,0.1)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" className="w-[62%] h-[62%]">
            <path d="M7 21v-4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v4M15 15V8a3 3 0 0 0-3-3H9M7 5l2 3M15 5l-2 3" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
            <circle cx="10" cy="9" r="1" fill="currentColor" />
            <circle cx="14" cy="9" r="1" fill="currentColor" />
          </svg>
        </div></HoverInfo>
      );
    case "moonshot":
      return (
        <HoverInfo content="Moonshot Kimi"><div
          className={`flex shrink-0 items-center justify-center border border-[#38BDF8]/30 bg-[#38BDF8]/15 text-[#38BDF8] shadow-[0_0_12px_rgba(56,189,248,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" className="w-[60%] h-[60%]">
            <path
              d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"
              stroke="#38BDF8"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              fill="#38BDF8"
              fillOpacity="0.25"
            />
            <circle cx="18" cy="6" r="1.5" fill="#FACC15" />
          </svg>
        </div></HoverInfo>
      );
    case "zhipu":
      return (
        <HoverInfo content="Zhipu GLM"><div
          className={`flex shrink-0 items-center justify-center border border-[#2563EB]/30 bg-[#2563EB]/15 text-[#2563EB] shadow-[0_0_12px_rgba(37,99,235,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" stroke="#3B82F6" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className="w-[62%] h-[62%]">
            <path d="M12 2L2 7l10 5 10-5-10-5zM2 17l10 5 10-5M2 12l10 5 10-5" />
          </svg>
        </div></HoverInfo>
      );
    case "qwen":
      return (
        <HoverInfo content="Qwen"><div
          className={`flex shrink-0 items-center justify-center border border-[#F97316]/30 bg-[#F97316]/15 text-[#F97316] shadow-[0_0_12px_rgba(249,115,22,0.15)] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="none" className="w-[62%] h-[62%]">
            <circle cx="12" cy="12" r="8" stroke="#F97316" strokeWidth="2" strokeDasharray="3 3" />
            <circle cx="12" cy="12" r="4" fill="#F97316" />
          </svg>
        </div></HoverInfo>
      );
    case "azure":
      return (
        <HoverInfo content="Azure OpenAI"><div
          className={`flex shrink-0 items-center justify-center border border-[#0078D4]/30 bg-[#0078D4]/15 text-[#0078D4] ${sizeClasses} ${className}`}

        >
          <svg viewBox="0 0 24 24" fill="currentColor" className="w-[62%] h-[62%]">
            <path d="M19.35 10.04C18.67 6.59 15.64 4 12 4 9.11 4 6.6 5.64 5.35 8.04 2.34 8.36 0 10.91 0 14c0 3.31 2.69 6 6 6h13c2.76 0 5-2.24 5-5 0-2.64-2.05-4.78-4.65-4.96z" />
          </svg>
        </div></HoverInfo>
      );
    case "bot":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-emerald-500/30 bg-emerald-500/15 text-emerald-400 ${sizeClasses} ${className}`}
        >
          <Bot size={iconSizes} />
        </div>
      );
    case "zap":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-amber-500/30 bg-amber-500/15 text-amber-400 ${sizeClasses} ${className}`}
        >
          <Zap size={iconSizes} />
        </div>
      );
    case "globe":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-cyan-500/30 bg-cyan-500/15 text-cyan-400 ${sizeClasses} ${className}`}
        >
          <Globe size={iconSizes} />
        </div>
      );
    case "sparkles":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-pink-500/30 bg-pink-500/15 text-pink-400 ${sizeClasses} ${className}`}
        >
          <Sparkles size={iconSizes} />
        </div>
      );
    case "rocket":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-purple-500/30 bg-purple-500/15 text-purple-400 ${sizeClasses} ${className}`}
        >
          <Rocket size={iconSizes} />
        </div>
      );
    case "shield":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-indigo-500/30 bg-indigo-500/15 text-indigo-400 ${sizeClasses} ${className}`}
        >
          <Shield size={iconSizes} />
        </div>
      );
    case "cpu":
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-[#8B5CF6]/30 bg-[#8B5CF6]/15 text-[#8B5CF6] ${sizeClasses} ${className}`}
        >
          <Cpu size={iconSizes} />
        </div>
      );
    default:
      return (
        <div
          className={`flex shrink-0 items-center justify-center border border-white/10 bg-white/[0.05] text-white/70 ${sizeClasses} ${className}`}
        >
          <Server size={iconSizes} />
        </div>
      );
  }
}

const PROTOCOLS: { value: ModelProtocol; label: string }[] = [
  { value: "openai", label: "OpenAI" },
  { value: "anthropic", label: "Anthropic" },
  { value: "gemini", label: "Gemini" },
];

const MODEL_SCENARIO_OPTIONS: { value: ModelScenario; labelKey: string }[] = [
  { value: "text", labelKey: "canvas.picker.categories.text" },
  { value: "image_generation", labelKey: "canvas.modelSettings.generateImage" },
  { value: "video_generation", labelKey: "canvas.modelSettings.generateVideo" },
  { value: "speech_to_text", labelKey: "canvas.configForms.transcribe" },
  { value: "text_to_speech", labelKey: "canvas.configForms.synthesize" },
  { value: "embedding", labelKey: "canvas.modelSettings.embedding" },
];

function scenarioLabels(t: TFunction, scenarios?: ModelScenario[]): string[] {
  const values = scenarios ?? [];
  return MODEL_SCENARIO_OPTIONS.filter((option) => values.includes(option.value)).map(
    (option) => t(option.labelKey),
  );
}

type ModelSettingsMode = "providers" | "models";

interface PingStatus {
  testing: boolean;
  ok?: boolean;
  noModel?: boolean;
  message?: string;
  latency?: number;
}

interface GlobalModel {
  model: ProviderModelConfig;
  provider: ModelProvider;
}

const modelKey = (model: ProviderModelConfig) => model.id;
const globalModelKey = ({ model, provider }: GlobalModel) => JSON.stringify([provider.id, model.id]);

const ModelListRow = memo(function ModelListRow({ model, providerId, providerName, providerLogo, global = false,
  onConfigure, onToggle, onRemove }: {
  model: ProviderModelConfig;
  providerId: string;
  providerName?: string;
  providerLogo?: string;
  global?: boolean;
  onConfigure: (providerId: string, modelId: string, modelName: string, scenarios?: ModelScenario[]) => void;
  onToggle: (providerId: string, modelId: string) => void;
  onRemove?: (providerId: string, modelId: string) => void;
}) {
  const { t } = useTranslation();
  const labels = scenarioLabels(t, model.scenarios);
  const scenarios = (
    <div className={global ? "flex min-w-0 flex-wrap gap-1 pr-2" : "mt-1 flex min-w-0 items-center gap-1 overflow-hidden"}>
      {labels.length ? labels.map(label => (
        <span key={label} className="shrink-0 rounded-full bg-[var(--wf-accent-soft)] px-2.5 py-1 text-xs text-[var(--wf-accent-text)]">{label}</span>
      )) : <span className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.noScenario")}</span>}
    </div>
  );
  return (
    <div className={global
      ? "wf-model-columns items-center border-b border-white/[0.04] px-3 py-2.5 hover:bg-white/[0.025] transition-colors"
      : "wf-model-row group flex items-center justify-between gap-3 border-b border-white/[0.04] px-3.5 py-2.5 hover:bg-white/[0.03] transition-colors"}>
      <div className={`flex min-w-0 items-center gap-2.5 ${global ? "pr-2" : "flex-1"}`}>
        <div className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]"><Cpu size={16} /></div>
        <div className="min-w-0 flex-1">
          <div className={global ? "truncate text-[12px] font-medium text-white/90" : "flex items-center gap-2"}>
            <span className="truncate text-[13px] font-medium text-white">{model.name}</span>
            {!global && <span data-duplicate={model.name === model.id || undefined} className="wf-model-id truncate text-xs text-[var(--wf-muted)]">{model.id}</span>}
          </div>
          {global ? <div className="truncate text-[10px] text-white/40 font-mono">{model.id}</div> : <>
            <div className="mt-1 truncate text-xs text-[var(--wf-muted)]">{model.description || t("canvas.modelSettings.generic")}</div>
            {scenarios}
          </>}
        </div>
      </div>
      {global && <>
        <div className="min-w-0 pr-2"><span className="inline-flex items-center gap-1.5 rounded-md bg-white/[0.05] px-2 py-0.5 text-[10px] text-white/70">
          <ProviderLogo logo={providerLogo} name={providerName} size="xs" /><span className="truncate">{providerName}</span>
        </span></div>
        <div className="truncate text-[11px] text-white/40 pr-2">{model.description || t("canvas.modelSettings.generic")}</div>
        {scenarios}
      </>}
      <div className={global ? "flex items-center justify-end gap-2" : "flex shrink-0 items-center gap-2.5"}>
        <HoverInfo content={t("canvas.modelSettings.configureScenarios")}>
          <Button variant="ghost" size="sm" aria-label={t("canvas.modelSettings.configureScenarios")} onClick={() => onConfigure(providerId, model.id, model.name, model.scenarios)}
            className={global
              ? "size-8 rounded-[10px] p-0 text-[var(--wf-muted)] hover:bg-white/10 hover:text-white"
              : "h-8 gap-1 rounded-full border border-white/[0.08] bg-transparent px-3 text-[13px] font-normal text-white hover:bg-white/[0.07]"}>
            <Settings2 size={16} strokeWidth={1.8} />{!global && t("sidebar.settings")}
          </Button>
        </HoverInfo>
        {!global && onRemove && <HoverInfo content={t("canvas.modelSettings.deleteModel")}>
          <Button variant="ghost" size="sm" aria-label={t("canvas.modelSettings.deleteModel")} onClick={() => onRemove(providerId, model.id)}
            className="order-first size-8 rounded-[10px] p-0 text-[var(--wf-muted)] opacity-0 hover:bg-red-500/10 hover:text-red-400 group-hover:opacity-100 focus-visible:opacity-100"><Trash2 size={16} /></Button>
        </HoverInfo>}
        <ToggleSwitch checked={model.enabled} onChange={() => onToggle(providerId, model.id)} size="sm" aria-label={t("canvas.modelSettings.enableModel", { name: model.name })} />
      </div>
    </div>
  );
});

export function ModelSettingsTab() {
  const { t } = useTranslation();
  const providers = useCanvasSettingsStore((s) => s.providers);
  const addProvider = useCanvasSettingsStore((s) => s.addProvider);
  const updateProvider = useCanvasSettingsStore((s) => s.updateProvider);
  const removeProvider = useCanvasSettingsStore((s) => s.removeProvider);
  const toggleProviderEnabled = useCanvasSettingsStore((s) => s.toggleProviderEnabled);
  const updateProviderModels = useCanvasSettingsStore((s) => s.updateProviderModels);
  const addModelToProvider = useCanvasSettingsStore((s) => s.addModelToProvider);
  const setModelScenarios = useCanvasSettingsStore((s) => s.setModelScenarios);
  const toggleModelEnabled = useCanvasSettingsStore((s) => s.toggleModelEnabled);
  const removeModelFromProvider = useCanvasSettingsStore((s) => s.removeModelFromProvider);
  const flushProvider = useCanvasSettingsStore((s) => s.flushProvider);
  const testConnection = useCanvasSettingsStore((s) => s.testConnection);
  const discoverModels = useCanvasSettingsStore((s) => s.discoverModels);

  // 模式切换：AI 服务商 vs 模型管理
  const [mode, setMode] = useState<ModelSettingsMode>("providers");

  // 选中的供应商
  const [selectedProviderId, setSelectedProviderId] = useState<string | null>(
    providers[0]?.id ?? null,
  );

  // 搜索关键词
  const [providerSearch, setProviderSearch] = useState("");
  const [modelSearch, setModelSearch] = useState("");
  const [globalProviderFilter, setGlobalProviderFilter] = useState<string>("all");
  const [globalScenarioFilter, setGlobalScenarioFilter] = useState<ModelScenario | "all">("all");
  // Geometry is scoped to the list/provider and survives switching tabs; no model data is copied.
  const listPositions = useRef(new Map<string, VirtualListPosition>());
  const listScope = mode === "providers" ? `provider:${selectedProviderId}` : "models";
  const listFilter = JSON.stringify([modelSearch, mode === "models" ? globalProviderFilter : null, mode === "models" ? globalScenarioFilter : null]);
  let listPosition = listPositions.current.get(listScope);
  if (!listPosition || listPosition.filter !== listFilter) {
    listPosition = { filter: listFilter, top: 0, width: 0, heights: new Map() };
    listPositions.current.set(listScope, listPosition);
  }
  useEffect(() => {
    const live = new Set(["models", ...providers.map(provider => `provider:${provider.id}`)]);
    for (const key of listPositions.current.keys()) if (!live.has(key)) listPositions.current.delete(key);
  }, [providers]);

  // API Key 显隐状态
  const [showApiKey, setShowApiKey] = useState<Record<string, boolean>>({});
  // 密钥草稿：只是输入框的本地回显，改动即通过 updateProvider 自动落库。
  const [keyDraft, setKeyDraft] = useState<Record<string, string>>({});
  const [discoveringProviderId, setDiscoveringProviderId] = useState<string | null>(null);

  // 连接测试状态
  const [pingStatus, setPingStatus] = useState<Record<string, PingStatus>>({});

  // 弹窗状态
  const [addProviderDialogOpen, setAddProviderDialogOpen] = useState(false);
  const [providerForm, setProviderForm] = useState({
    name: "",
    protocol: "openai" as ModelProtocol,
    baseUrl: "",
    apiKey: "",
    logo: "",
  });
  const fileInputRef = useRef<HTMLInputElement>(null);
  const changeLogoFileInputRef = useRef<HTMLInputElement>(null);

  const [changeLogoDialogOpen, setChangeLogoDialogOpen] = useState(false);

  const [addModelDialogOpen, setAddModelDialogOpen] = useState(false);
  const [addModelTargetProviderId, setAddModelTargetProviderId] = useState<string | null>(null);
  const [newModelForm, setNewModelForm] = useState({ id: "", name: "", description: "" });

  const [scenarioDialogTarget, setScenarioDialogTarget] = useState<{
    providerId: string;
    modelId: string;
    modelName: string;
  } | null>(null);
  const [draftScenarios, setDraftScenarios] = useState<ModelScenario[]>([]);

  const [deleteConfirmProvider, setDeleteConfirmProvider] = useState<ModelProvider | null>(null);

  // 保持当前选中的供应商有效
  useEffect(() => {
    if (providers.length === 0) {
      setSelectedProviderId(null);
      return;
    }
    if (!selectedProviderId || !providers.some((p) => p.id === selectedProviderId)) {
      setSelectedProviderId(providers[0].id);
    }
  }, [providers, selectedProviderId]);

  const selectedProvider = useMemo(
    () => providers.find((p) => p.id === selectedProviderId),
    [providers, selectedProviderId],
  );

  const ping = selectedProvider && pingStatus[selectedProvider.id];

  // 过滤供应商
  const filteredProviders = useMemo(() => {
    const q = providerSearch.trim().toLowerCase();
    if (!q) return providers;
    return providers.filter(
      (p) =>
        p.name.toLowerCase().includes(q) ||
        p.baseUrl.toLowerCase().includes(q) ||
        p.protocol.toLowerCase().includes(q),
    );
  }, [providerSearch, providers]);

  // 当前选中供应商的模型列表
  const currentModels = useMemo(() => {
    if (!selectedProvider) return [];
    const models = selectedProvider?.models ?? [];
    const q = modelSearch.trim().toLowerCase();
    if (!q) return models;
    return models.filter(
      (m) =>
        m.id.toLowerCase().includes(q) ||
        m.name.toLowerCase().includes(q) ||
        (m.description ?? "").toLowerCase().includes(q),
    );
  }, [selectedProvider?.models, modelSearch]);

  // 全局所有模型
  const allModelsWithProvider = useMemo(() => {
    return providers.flatMap((p) =>
      (p.models ?? []).map((model) => ({ model, provider: p })),
    );
  }, [providers]);

  // 全局模型筛选
  const filteredGlobalModels = useMemo(() => {
    let list = allModelsWithProvider;
    if (globalProviderFilter !== "all") {
      list = list.filter((item) => item.provider.id === globalProviderFilter);
    }
    if (globalScenarioFilter !== "all") {
      list = list.filter((item) => (item.model.scenarios ?? []).includes(globalScenarioFilter));
    }
    const q = modelSearch.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (item) =>
        item.model.name.toLowerCase().includes(q) ||
        item.model.id.toLowerCase().includes(q) ||
        item.provider.name.toLowerCase().includes(q) ||
        (item.model.description ?? "").toLowerCase().includes(q),
    );
  }, [allModelsWithProvider, globalProviderFilter, globalScenarioFilter, modelSearch]);

  const openScenarioDialog = useCallback((providerId: string, modelId: string, modelName: string, scenarios?: ModelScenario[]) => {
    setScenarioDialogTarget({ providerId, modelId, modelName });
    setDraftScenarios([...(scenarios ?? [])]);
  }, []);

  const renderProviderModel = useCallback((model: ProviderModelConfig) => (
    <ModelListRow model={model} providerId={selectedProviderId!} onConfigure={openScenarioDialog}
      onToggle={toggleModelEnabled} onRemove={removeModelFromProvider} />
  ), [selectedProviderId, openScenarioDialog, toggleModelEnabled, removeModelFromProvider]);
  const renderGlobalModel = useCallback(({ model, provider }: GlobalModel) => (
    <ModelListRow global model={model} providerId={provider.id} providerName={provider.name} providerLogo={provider.logo}
      onConfigure={openScenarioDialog} onToggle={toggleModelEnabled} />
  ), [openScenarioDialog, toggleModelEnabled]);

  const toggleDraftScenario = (scenario: ModelScenario) => {
    setDraftScenarios((current) =>
      current.includes(scenario)
        ? current.filter((value) => value !== scenario)
        : [...current, scenario],
    );
  };

  const handleSaveScenarios = () => {
    if (!scenarioDialogTarget) return;
    setModelScenarios(
      scenarioDialogTarget.providerId,
      scenarioDialogTarget.modelId,
      draftScenarios,
    );
    setScenarioDialogTarget(null);
  };

  const totalEnabledModels = useMemo(
    () => allModelsWithProvider.filter((item) => item.model.enabled).length,
    [allModelsWithProvider],
  );

  // 打开添加供应商弹窗
  const handleOpenAddProviderDialog = () => {
    setProviderForm({
      name: "",
      protocol: "openai",
      baseUrl: "",
      apiKey: "",
      logo: "",
    });
    setAddProviderDialogOpen(true);
  };

    // 确认添加供应商（配置写进后端数据库，密钥写进加密密钥库）
  const handleConfirmAddProvider = async () => {
    const trimmedName = providerForm.name.trim();
    const trimmedUrl = providerForm.baseUrl.trim();
    if (!trimmedName || !trimmedUrl) return;

    const apiKey = providerForm.apiKey.trim();
    const newId = await addProvider({
      name: trimmedName,
      protocol: providerForm.protocol,
      baseUrl: trimmedUrl,
      logo: providerForm.logo.trim() || undefined,
      apiKey: apiKey || undefined,
      enabled: true,
      models: [],
    });
    if (!newId) return;

    setSelectedProviderId(newId);
    setAddProviderDialogOpen(false);
  };

    // 测试连通性：请求由内核发出，密钥不回到渲染进程
  const handleTestConnection = async (provider: ModelProvider) => {
    // 刚输入的密钥可能还在防抖里，先结算再让内核发请求。
    await flushProvider(provider.id);
    const models = provider.models ?? [];
    const target = models.find((model) => model.enabled) ?? models[0];
    if (!target) {
      setPingStatus((state) => ({
        ...state,
        [provider.id]: {
          testing: false,
          ok: false,
          noModel: true,
        },
      }));
      return;
    }
    setPingStatus((state) => ({
      ...state,
      [provider.id]: { testing: true },
    }));
    const scenario = (target.scenarios ?? [])[0] ?? "text";
    const result = await testConnection(provider.id, target.id, scenario);
    setPingStatus((state) => ({
      ...state,
      [provider.id]: {
        testing: false,
        ok: result.ok,
        message: result.ok
          ? undefined
          : `${result.code}: ${result.message}`,
        latency: result.latencyMs,
      },
    }));
  };

    // 获取模型：读取服务商真实的 /models 清单，只追加本地还没有的模型
  const handleDiscoverModels = async (provider: ModelProvider) => {
    setDiscoveringProviderId(provider.id);
    try {
      // 后端要读密钥库，先把还在防抖里的输入结算掉。
      await flushProvider(provider.id);
      const discovered = await discoverModels(provider.id);
      if (!discovered.length) return;
      const existing = new Set((provider.models ?? []).map((model) => model.id));
      const additions = discovered
        .filter((id) => !existing.has(id))
        .map((id) => ({ id, name: id, description: "", enabled: true }));
      if (!additions.length) return;
      await updateProviderModels(provider.id, [...(provider.models ?? []), ...additions]);
    } finally {
      setDiscoveringProviderId(null);
    }
  };

    // 密钥自动保存：与 Base URL 等字段共用同一条防抖落库链路，失焦时立即结算
  const handleApiKeyChange = (providerId: string, value: string) => {
    setKeyDraft((state) => ({ ...state, [providerId]: value }));
    void updateProvider(providerId, { apiKey: value });
  };

  const handleApiKeyBlur = async (providerId: string) => {
    await flushProvider(providerId);
    setKeyDraft((state) => ({ ...state, [providerId]: "" }));
  };

  // 批量启用/禁用模型
  const handleBatchToggleModels = (providerId: string, enableAll: boolean) => {
    const provider = providers.find((p) => p.id === providerId);
    if (!provider) return;
    const updated = (provider.models ?? []).map((m) => ({ ...m, enabled: enableAll }));
    updateProviderModels(providerId, updated);
  };

  // 提交新建模型
  const handleConfirmAddModel = () => {
    if (!addModelTargetProviderId || !newModelForm.id.trim()) return;
    addModelToProvider(addModelTargetProviderId, {
      id: newModelForm.id.trim(),
      name: newModelForm.name.trim() || newModelForm.id.trim(),
      description: newModelForm.description.trim(),
      enabled: true,
    });
    setNewModelForm({ id: "", name: "", description: "" });
    setAddModelDialogOpen(false);
  };

  return (
    <div className="wf-model-settings flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-[var(--wf-panel)] text-white select-none">
      {/* 顶部全局模式切换区 (固定在右上角) */}
      <div className="flex min-h-[66px] shrink-0 items-center justify-between gap-2 border-b border-white/[0.08] px-6 py-3 max-[640px]:flex-col max-[640px]:items-start max-[640px]:px-3">
        <div className="flex items-center gap-2.5">
          <div className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]">
            <Server size={16} />
          </div>
          <div>
            <div className="text-[15px] font-semibold">
              {mode === "providers" ? t("canvas.modelSettings.providerSettings") : t("canvas.modelSettings.allModels")}
            </div>
            <div className="text-xs text-[var(--wf-muted)]">
              {mode === "providers"
                ? t("canvas.modelSettings.providerHint")
                : t("canvas.modelSettings.modelsHint")}
            </div>
          </div>
        </div>

        {/* 顶部右侧：模式切换控制器 */}
        <div className="flex shrink-0 items-center rounded-[14px] p-1 gap-0.5 bg-[var(--wf-control)]">
          <button
            type="button"
            onClick={() => setMode("providers")}
            className={`flex items-center gap-1.5 px-3 h-[30px] rounded-[10px] text-[13px] font-medium transition-colors ${
              mode === "providers"
                ? "bg-[var(--wf-panel)] text-white shadow-sm font-semibold"
                : "text-white/50 hover:text-white/80"
            }`}
          >
            <Server size={16} />
            {t("canvas.modelSettings.providers")}
          </button>
          <button
            type="button"
            onClick={() => setMode("models")}
            className={`flex items-center gap-1.5 px-3 h-[30px] rounded-[10px] text-[13px] font-medium transition-colors ${
              mode === "models"
                ? "bg-[var(--wf-panel)] text-white shadow-sm font-semibold"
                : "text-white/50 hover:text-white/80"
            }`}
          >
            <Cpu size={16} />
            {t("canvas.modelSettings.manage")}
          </button>
        </div>
      </div>

      {/* 主体双栏内容 */}
      <div className="flex min-h-0 min-w-0 flex-1 overflow-hidden max-[640px]:flex-col">
        {mode === "providers" ? (
          <>
            {/* ============================================================= */}
            {/* 左侧：供应商列表 */}
            {/* ============================================================= */}
            <aside className="flex h-full w-[240px] shrink-0 flex-col max-[640px]:h-[30%] max-[640px]:min-h-[116px] max-[640px]:w-full border-r border-white/[0.08] bg-[var(--wf-nav)]">
              {/* 搜索与添加 */}
              <div className="mx-2.5 pt-3 pb-3.5 border-b border-white/[0.08] shrink-0">
                <div className="flex items-center gap-1.5">
                  <div className="relative flex-1">
                    <Search
                      size={16}
                      className="pointer-events-none absolute left-2.5 top-[9px] text-white/50"
                    />
                    <Input
                      value={providerSearch}
                      onChange={(e) => setProviderSearch(e.target.value)}
                      placeholder={t("canvas.modelSettings.searchProviders")}
                      className="h-[34px] rounded-xl pl-8 text-xs bg-[var(--wf-panel)] border-white/[0.08] text-white placeholder:text-[var(--wf-muted)] focus:border-white/30"
                    />
                  </div>
                  <HoverInfo content={t("canvas.modelSettings.addAi")}><button
                    type="button"
                    onClick={() => handleOpenAddProviderDialog()}

                    aria-label={t("canvas.modelSettings.addAi")}
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-[#0485f7] text-white hover:bg-[#2563EB] transition-colors shadow-sm"
                  >
                    <Plus size={16} strokeWidth={1.8} />
                  </button></HoverInfo>
                </div>

              </div>

              {/* 供应商列表 */}
              <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-2.5 py-3.5 space-y-1">
                {filteredProviders.length === 0 ? (
                  <div className="flex flex-col items-center justify-center py-12 text-center text-[var(--wf-muted)] max-[640px]:py-2">
                    <Server size={20} className="mb-2 opacity-30" />
                    <div className="text-xs">{t("canvas.modelSettings.noProviders")}</div>
                    <button
                      type="button"
                      onClick={() => handleOpenAddProviderDialog()}
                      className="text-xs text-[var(--wf-muted)] hover:text-[#61a8fb] mt-1 cursor-pointer transition-colors"
                    >
                      {t("canvas.modelSettings.start")}
                    </button>
                  </div>
                ) : (
                  filteredProviders.map((p) => {
                    const active = selectedProviderId === p.id;
                    const isConfigured = Boolean(p.baseUrl && p.apiKeySet);
                    const enabledCount = (p.models ?? []).filter((m) => m.enabled).length;
                    const isMasterEnabled = p.enabled !== false;

                    return (
                      <button
                        key={p.id}
                        type="button"
                        aria-pressed={active}
                        onClick={() => setSelectedProviderId(p.id)}
                        className={`group relative flex w-full cursor-pointer items-center gap-2.5 rounded-[14px] min-h-[62px] px-3 py-2.5 text-left transition-colors ${
                          active
                            ? "bg-[var(--wf-control)] text-white"
                            : "hover:bg-white/[0.05] text-white/70"
                        } ${!isMasterEnabled ? "opacity-50" : ""}`}
                      >
                        <ProviderLogo logo={p.logo} name={p.name} size="sm" />

                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <span className="truncate text-sm font-medium text-white/90">
                              {p.name}
                            </span>
                            <span
                              className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                                !isMasterEnabled
                                  ? "bg-gray-500"
                                  : isConfigured
                                  ? "bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.6)]"
                                  : "bg-amber-400"
                              }`}
                            />
                          </div>

                          <div className="flex items-center gap-1 text-xs text-[var(--wf-muted)] mt-0.5">
                            <span className="truncate uppercase">{p.protocol}</span>
                            <span>·</span>
                            <span>{enabledCount} {t("settings.models.enabled")}</span>
                          </div>
                        </div>
                      </button>
                    );
                  })
                )}
              </div>
            </aside>

            {/* ============================================================= */}
            {/* 右侧：服务商详情与模型列表 (整体不上下滚动，仅模型列表内滚动) */}
            {/* ============================================================= */}
            <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto">
              {selectedProvider ? (
                <div className="wf-provider-detail flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-6 py-[22px]">
                  {/* 1. 顶部 Header (轻量化无卡片包裹，透明底+底部分割线) */}
                  <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] pb-3.5">
                    <div className="flex items-center gap-3 min-w-0 flex-auto">
                      <HoverInfo content={t("canvas.modelSettings.changeLogo")}><button
                        type="button"
                        aria-label={t("canvas.modelSettings.changeLogo")}
                        onClick={() => setChangeLogoDialogOpen(true)}

                        className="group relative shrink-0 rounded-xl"
                      >
                        <ProviderLogo
                          logo={selectedProvider.logo}
                          name={selectedProvider.name}
                          size="md"
                          className="transition-opacity duration-100 group-hover:opacity-80"
                        />
                        <div className="absolute inset-0 flex items-center justify-center rounded-xl bg-black/60 opacity-0 transition-opacity group-hover:opacity-100">
                          <Pencil size={16} className="text-white" />
                        </div>
                      </button></HoverInfo>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <Input
                            value={selectedProvider.name}
                            onChange={(e) =>
                              updateProvider(selectedProvider.id, { name: e.target.value })
                            }
                            aria-label={t("canvas.modelSettings.providerName")}
                            placeholder={t("canvas.modelSettings.providerName")}
                            className="h-[26px] min-w-0 w-auto max-w-[260px] rounded-md border-transparent hover:border-white/[0.12] focus:border-[var(--wf-accent)] bg-transparent text-base font-semibold text-white px-1.5 -ml-1.5 [field-sizing:content] shadow-none"
                          />
                          <span className="shrink-0 rounded-full bg-white/[0.04] px-2.5 py-1 text-xs uppercase">
                            {selectedProvider.protocol}
                          </span>
                        </div>
                        <div className="text-xs text-[var(--wf-muted)] flex flex-wrap items-center gap-2 mt-0.5">
                          <span>{t("canvas.modelSettings.modelCount", { count: selectedProvider.models?.length ?? 0 })}</span>
                          <span>·</span>
                          <span>{selectedProvider.enabled !== false ? t("canvas.modelSettings.enabled") : t("settings.models.disabled")}</span>
                        </div>
                      </div>
                    </div>

                    {/* 右侧动作 */}
                    <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
                      {/* 连通性测试状态展示 */}
                      {ping && (
                        <div
                          className={`flex items-center gap-1.5 px-2 py-0.5 rounded-md text-[10px] border ${
                            ping.testing
                              ? "bg-blue-500/10 border-blue-500/30 text-blue-300"
                              : ping.ok
                              ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
                              : "bg-red-500/10 border-red-500/30 text-red-300"
                          }`}
                        >
                          {ping.testing ? (
                            <RefreshCw size={11} className="animate-spin text-blue-400" />
                          ) : ping.ok ? (
                            <CheckCircle2 size={11} className="text-emerald-400" />
                          ) : (
                            <XCircle size={11} className="text-red-400" />
                          )}
                          <span>{ping.testing ? t("canvas.modelSettings.testing")
                            : ping.noModel ? t("canvas.modelSettings.needsModel")
                            : ping.ok ? t("canvas.modelSettings.connected", { ms: ping.latency })
                            : ping.message}</span>
                        </div>
                      )}

                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={
                          !selectedProvider.baseUrl ||
                          ping?.testing
                        }
                        onClick={() => handleTestConnection(selectedProvider)}
                        className="h-8 gap-1.5 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white shadow-none hover:bg-white/[0.07] px-3"
                      >
                        <Activity size={16} className="text-[var(--wf-muted)]" />
                        {t("canvas.modelSettings.test")}
                      </Button>

                      <HoverInfo content={t("canvas.modelSettings.removeProvider")}><button
                        type="button" aria-label={t("canvas.modelSettings.removeProvider")}
                        onClick={() => setDeleteConfirmProvider(selectedProvider)}

                        className="grid size-8 place-items-center rounded-[10px] bg-red-500/10 text-red-400 hover:bg-red-500/20"
                      >
                        <Trash2 size={16} />
                      </button></HoverInfo>

                      <div className="flex items-center">
                        <ToggleSwitch
                          checked={selectedProvider.enabled !== false}
                          onChange={() => toggleProviderEnabled(selectedProvider.id)}
                          size="sm" aria-label={t("canvas.modelSettings.enableProvider")}
                        />
                      </div>
                    </div>
                  </div>

                  {/* 2. 凭证配置区 (轻量化无卡片包裹，透明底+底部分割线) */}
                  <div className="shrink-0 border-b border-white/[0.06] py-3.5">
                    <div className="wf-credentials grid items-end gap-2.5">
                      {/* API Key：明文只进不出，界面回显掩码 */}
                      <div className="min-w-0 space-y-1">
                        <div className="flex items-center justify-between">
                          <Label className="block text-[13px] leading-5 text-white">APIKey</Label>
                          <span className="text-xs text-[var(--wf-muted)]">
                            {selectedProvider.apiKeySet
                              ? t("canvas.modelSettings.saved", { key: selectedProvider.apiKeyMasked ?? "" })
                              : t("git.pushPanel.notConfigured")}
                          </span>
                        </div>
                        <div className="relative flex items-center">
                          <Input
                            type={showApiKey[selectedProvider.id] ? "text" : "password"}
                            value={keyDraft[selectedProvider.id] ?? ""}
                            onChange={(event) =>
                              handleApiKeyChange(selectedProvider.id, event.target.value)
                            }
                            onBlur={() => void handleApiKeyBlur(selectedProvider.id)}
                            placeholder={
                              selectedProvider.apiKeySet
                                ? t("canvas.modelSettings.replaceKey")
                                : t("canvas.modelSettings.enterKey")
                            }
                            className="h-10 rounded-xl pr-8 text-sm bg-transparent border-white/[0.08] text-white focus:border-white/30"
                          />
                          <div className="absolute right-1 flex items-center gap-0.5">
                            <HoverInfo content={showApiKey[selectedProvider.id] ? t("canvas.modelSettings.hideInput") : t("canvas.modelSettings.showInput")}><button
                              type="button"
                              onClick={() =>
                                setShowApiKey((state) => ({
                                  ...state,
                                  [selectedProvider.id]: !state[selectedProvider.id],
                                }))
                              }
                              className="ui-icon-button grid size-8 place-items-center text-[var(--wf-muted)] hover:text-white/80"

                            >
                              {showApiKey[selectedProvider.id] ? (
                                <EyeOff size={16} />
                              ) : (
                                <Eye size={16} />
                              )}
                            </button></HoverInfo>
                          </div>
                        </div>
                      </div>

                      {/* API 代理地址 */}
                      <div className="min-w-0 space-y-1">
                        <Label className="block text-[13px] leading-5 text-white">{t("canvas.modelSettings.baseUrl")}</Label>
                        <Input
                          value={selectedProvider.baseUrl}
                          onChange={(e) =>
                            updateProvider(selectedProvider.id, { baseUrl: e.target.value })
                          }
                          placeholder="https://api.deepseek.com/v1"
                          className="h-10 rounded-xl text-sm bg-transparent border-white/[0.08] text-white focus:border-white/30"
                        />
                      </div>

                      {/* 协议类型 */}
                      <div className="min-w-0 space-y-1">
                        <Label className="block text-[13px] leading-5 text-white">{t("canvas.modelSettings.protocol")}</Label>
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <button
                              type="button"
                              className="flex h-10 w-full items-center justify-between gap-2 rounded-xl border border-white/[0.08] bg-transparent px-3 text-sm text-white/90 hover:bg-white/[0.06] transition-colors focus:outline-none focus-visible:border-white/30"
                            >
                              <span>
                                {PROTOCOLS.find((p) => p.value === selectedProvider.protocol)?.label ||
                                  selectedProvider.protocol}
                              </span>
                              <ChevronDown size={16} className="text-[var(--wf-muted)] shrink-0" />
                            </button>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent
                            align="start"
                            sideOffset={4}
                            className="!z-[20000] min-w-[130px] rounded-xl border border-white/10 !bg-[var(--wf-control)] p-1 text-white shadow-2xl"
                          >
                            {PROTOCOLS.map((p) => {
                              const active = selectedProvider.protocol === p.value;
                              return (
                                <DropdownMenuItem
                                  key={p.value}
                                  onClick={() =>
                                    updateProvider(selectedProvider.id, {
                                      protocol: p.value as ModelProtocol,
                                    })
                                  }
                                  className={cn(
                                    "flex items-center justify-between rounded-lg px-2.5 py-1.5 text-[11.5px] cursor-pointer outline-none transition-colors",
                                    active
                                      ? "bg-[#0485f7]/15 text-[#61a8fb] font-medium"
                                      : "text-white/80 hover:bg-white/[0.08] hover:text-white focus:bg-white/[0.08] focus:text-white data-[highlighted]:bg-white/[0.08] data-[highlighted]:text-white",
                                  )}
                                >
                                  <span>{p.label}</span>
                                  {active && <Check size={16} className="text-[#61a8fb] shrink-0" />}
                                </DropdownMenuItem>
                              );
                            })}
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </div>
                    </div>
                  </div>

                  {/* 3. 模型列表区 (填满剩余高度，仅内部模型列表滚动) */}
                  <div className="wf-model-list flex min-h-0 min-w-0 flex-1 flex-col pt-3.5">
                    {/* 工具栏 (固定在顶部) */}
                    <div className="shrink-0 space-y-3.5 pb-3.5">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="text-sm font-semibold text-white/90 flex items-center gap-2">
                          <ListChecks size={16} className="text-[#61a8fb]" />
                          {t("settings.models.modelList")}
                          <span className="rounded-full bg-white/[0.08] px-2 py-1 text-xs text-white/60">
                            {currentModels.length}
                          </span>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={!currentModels.length}
                            onClick={() => handleBatchToggleModels(selectedProvider.id, true)}
                            className="h-8 gap-1.5 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white shadow-none hover:bg-white/[0.07] px-3"
                          >
                            {t("canvas.modelSettings.enableAll")}
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={!currentModels.length}
                            onClick={() => handleBatchToggleModels(selectedProvider.id, false)}
                            className="h-8 gap-1.5 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white shadow-none hover:bg-white/[0.07] px-3"
                          >
                            {t("canvas.modelSettings.disableAll")}
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={discoveringProviderId === selectedProvider.id}
                            onClick={() => handleDiscoverModels(selectedProvider)}
                            className="h-8 gap-1.5 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white shadow-none hover:bg-white/[0.07] px-3"
                          >
                            <RefreshCw
                              size={16}
                              className={cn(
                                "text-[var(--wf-muted)]",
                                discoveringProviderId === selectedProvider.id && "animate-spin",
                              )}
                            />
                            {t("settings.models.fetchModels")}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            onClick={() => {
                              setAddModelTargetProviderId(selectedProvider.id);
                              setAddModelDialogOpen(true);
                            }}
                            className="h-8 rounded-full bg-[var(--wf-accent)] gap-1 px-3 text-[13px] font-medium text-white hover:opacity-90"
                          >
                            <Plus size={16} />
                            {t("canvas.modelSettings.addModel")}
                          </Button>
                        </div>
                      </div>

                      {/* 搜索框 */}
                      <div className="relative">
                        <Search
                          size={16}
                          className="pointer-events-none absolute left-3 top-2 text-white/35"
                        />
                        <Input
                          value={modelSearch}
                          onChange={(e) => setModelSearch(e.target.value)}
                          placeholder={t("canvas.modelSettings.searchModel")}
                          className="h-[34px] rounded-xl pl-9 text-xs bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)]"
                        />
                      </div>
                    </div>

                    <VirtualList
                      key={`${listScope}:${listFilter}`}
                      label={t("canvas.modelSettings.providerModels")}
                      items={currentModels} itemKey={modelKey} renderItem={renderProviderModel}
                      estimatedHeight={88} position={listPosition}
                      className="min-h-0 flex-1 overflow-y-auto overscroll-contain rounded-2xl border border-white/[0.06] bg-white/[0.01]"
                      empty={
                        <div className="flex flex-col items-center justify-center py-12 px-4 text-center">
                          <Cpu size={22} className="mb-2 text-white/20" />
                          <div className="text-[12px] font-medium text-white/70">{t("settings.models.noModels")}</div>
                          <div className="text-[10px] text-[var(--wf-muted)] mt-1">{t("canvas.modelSettings.fetchHint")}</div>
                          <Button type="button" size="sm" onClick={() => handleDiscoverModels(selectedProvider)}
                            className="mt-3 h-8 rounded-full bg-white/[0.08] text-xs text-white hover:bg-white/[0.14]">
                            <RefreshCw size={11} className="mr-1.5 text-[#61a8fb]" />{t("settings.models.fetchModels")}
                          </Button>
                        </div>
                      }
                    />
                  </div>
                </div>
              ) : (
                <div className="flex min-h-full flex-col items-center justify-center py-6 text-center">
                  <Server size={30} className="mb-3 text-white/20" />
                  <div className="text-[13px] font-medium text-white/70">
                    {t("canvas.modelSettings.chooseOrAdd")}
                  </div>
                  <Button
                    type="button"
                    onClick={() => handleOpenAddProviderDialog()}
                    className="mt-3.5 h-8 rounded-full bg-[#0485f7] px-3.5 text-xs text-white hover:bg-[#2563EB]"
                  >
                    <Plus size={16} />
                    {t("settings.models.addProvider")}
                  </Button>
                </div>
              )}
            </main>
          </>
        ) : (
          /* ============================================================= */
          /* 模式二：全局模型管理 (整体不滚动，仅表格内滚动) */
          /* ============================================================= */
          <main className="wf-model-assets flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-6 py-[22px]">
            {/* 顶部操作与指标区 (fixed) */}
            <div className="shrink-0 space-y-3 pb-3 border-b border-white/[0.06]">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-[15px] font-semibold text-white/95">
                    {t("canvas.modelSettings.allModels")}
                  </h2>
                  <div className="text-xs text-[var(--wf-muted)]">
                    {t("canvas.modelSettings.overview")}
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      providers.forEach((p) => {
                        const updated = (p.models ?? []).map((m) => ({ ...m, enabled: true }));
                        updateProviderModels(p.id, updated);
                      });
                    }}
                    className="h-8 gap-1.5 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white shadow-none hover:bg-white/[0.07] px-3"
                  >
                    <RotateCcw size={16} />
                    {t("canvas.modelSettings.enableAll")}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    onClick={() => {
                      if (providers[0]) {
                        setAddModelTargetProviderId(providers[0].id);
                        setAddModelDialogOpen(true);
                      }
                    }}
                    disabled={providers.length === 0}
                    className="h-8 rounded-full bg-[var(--wf-accent)] gap-1 px-3 text-[13px] font-medium text-white hover:opacity-90"
                  >
                    <Plus size={16} />
                    {t("canvas.modelSettings.addModel")}
                  </Button>
                </div>
              </div>

              {/* 4 个轻量化指标卡片 */}
              <div className="wf-model-metrics grid grid-cols-2 md:grid-cols-4 gap-2.5">
                <div className="rounded-2xl bg-[var(--wf-card)] p-3">
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.total")}</div>
                  <div className="my-1 text-xl font-semibold text-[#61a8fb]">
                    {allModelsWithProvider.length}
                  </div>
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.acrossProviders")}</div>
                </div>

                <div className="rounded-2xl bg-[var(--wf-card)] p-3">
                  <div className="text-xs text-[var(--wf-muted)]">{t("settings.systemManagement.enabled")}</div>
                  <div className="my-1 text-xl font-semibold text-emerald-400">
                    {totalEnabledModels}
                  </div>
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.availableInNodes")}</div>
                </div>

                <div className="rounded-2xl bg-[var(--wf-card)] p-3">
                  <div className="text-xs text-[var(--wf-muted)]">{t("settings.models.providers")}</div>
                  <div className="my-1 text-xl font-semibold text-purple-400">
                    {providers.length}
                  </div>
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.configured")}</div>
                </div>

                <div className="rounded-2xl bg-[var(--wf-card)] p-3">
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.results")}</div>
                  <div className="my-1 text-xl font-semibold text-amber-400">
                    {filteredGlobalModels.length}
                  </div>
                  <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.matches")}</div>
                </div>
              </div>

              {/* 筛选与搜索工具栏 */}
              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <div className="wf-model-filters flex min-w-0 flex-1 items-center gap-2">
                  <div className="relative flex-1">
                    <Search
                      size={16}
                      className="pointer-events-none absolute left-3 top-2 text-white/35"
                    />
                    <Input
                      value={modelSearch}
                      onChange={(e) => setModelSearch(e.target.value)}
                      placeholder={t("canvas.modelSettings.filter")}
                      className="h-[34px] rounded-xl pl-9 text-xs bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)]"
                    />
                  </div>

                  <Select
                    value={globalProviderFilter}
                    onValueChange={(v) => setGlobalProviderFilter(v)}
                  >
                    <SelectTrigger className="h-[34px] w-[140px] rounded-xl border-white/[0.08] bg-white/[0.03] text-xs text-white/80 shrink-0">
                      <SelectValue placeholder={t("canvas.modelSettings.allProviders")} />
                    </SelectTrigger>
                    <SelectContent className="!z-[20000] !bg-[var(--wf-control)] border-white/10 text-white">
                      <SelectItem value="all" className="text-xs">
                        {t("canvas.modelSettings.allProviders")} ({providers.length})
                      </SelectItem>
                      {providers.map((p) => (
                        <SelectItem key={p.id} value={p.id} className="text-xs">
                          <div className="flex items-center gap-1.5">
                            <ProviderLogo logo={p.logo} name={p.name} size="xs" />
                            <span>{p.name}</span>
                          </div>
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>

                  <Select
                    value={globalScenarioFilter}
                    onValueChange={(v) => setGlobalScenarioFilter(v as ModelScenario | "all")}
                  >
                    <SelectTrigger className="h-[34px] w-[132px] rounded-lg border-white/[0.08] bg-white/[0.03] text-xs text-white/80 shrink-0">
                      <SelectValue placeholder={t("canvas.modelSettings.allScenarios")} />
                    </SelectTrigger>
                    <SelectContent className="!z-[20000] !bg-[var(--wf-control)] border-white/10 text-white">
                      <SelectItem value="all" className="text-xs">
                        {t("canvas.modelSettings.allScenarios")}
                      </SelectItem>
                      {MODEL_SCENARIO_OPTIONS.map((option) => (
                        <SelectItem key={option.value} value={option.value} className="text-xs">
                          {t(option.labelKey)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>

                <div className="flex items-center gap-1.5">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      providers.forEach((p) => {
                        const updated = (p.models ?? []).map((m) => ({ ...m, enabled: true }));
                        updateProviderModels(p.id, updated);
                      });
                    }}
                    className="h-8 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white hover:bg-white/[0.07] px-3 shadow-none"
                  >
                    {t("canvas.modelSettings.enableAll")}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      providers.forEach((p) => {
                        const updated = (p.models ?? []).map((m) => ({ ...m, enabled: false }));
                        updateProviderModels(p.id, updated);
                      });
                    }}
                    className="h-8 rounded-full border-white/[0.08] bg-transparent text-[13px] text-white hover:bg-white/[0.07] px-3 shadow-none"
                  >
                    {t("canvas.modelSettings.disableAll")}
                  </Button>
                </div>
              </div>
            </div>

            {/* 全局模型列表 (表头固定，列表内滚动) */}
            <div className="flex min-h-[180px] min-w-0 flex-1 flex-col pt-2.5">
              {/* 表头 */}
              <div className="wf-model-heading shrink-0 wf-model-columns items-center border-b border-white/[0.06] px-3 py-2 text-xs font-medium text-[var(--wf-muted)]">
                <span>{t("canvas.modelSettings.modelName")}</span>
                <span>{t("settings.models.providers")}</span>
                <span>{t("canvas.modelSettings.capabilities")}</span>
                <span>{t("canvas.modelSettings.useCases")}</span>
                <span className="text-right">{t("canvas.nodeSchema.operation")}</span>
              </div>

              <VirtualList
                key={`${listScope}:${listFilter}`}
                label={t("canvas.modelSettings.allModels")}
                items={filteredGlobalModels} itemKey={globalModelKey} renderItem={renderGlobalModel}
                estimatedHeight={60} position={listPosition}
                className="min-h-0 flex-1 overflow-y-auto overscroll-contain pr-1"
                empty={
                  <div className="py-16 text-center text-[var(--wf-muted)]">
                    <CircleAlert size={22} className="mx-auto mb-2 opacity-30" />
                    <div className="text-[12px]">{t("settings.models.noMatches")}</div>
                  </div>
                }
              />
            </div>
          </main>
        )}
      </div>

      {/* ============================================================= */}
      {/* 弹窗：添加模型 */}
      {/* ============================================================= */}
      <Dialog open={addModelDialogOpen} onOpenChange={setAddModelDialogOpen}>
        <DialogContent
          backdropClassName="bg-black/60"
          zIndexClass="z-[11000]"
          className="wf-model-dialog w-[min(460px,calc(100vw-32px))] !rounded-[22px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-2xl"
        >
          <CanvasDialogHeader title={t("canvas.modelSettings.addModel")} description={t("canvas.modelSettings.register")} />
          <div className="min-h-0 overflow-y-auto space-y-3.5 p-5">
            <div className="space-y-1.5">
              <Label className="block text-[13px] leading-[18px] text-white">{t("canvas.modelSettings.providerName")}</Label>
              <Select
                value={addModelTargetProviderId ?? ""}
                onValueChange={(v) => setAddModelTargetProviderId(v)}
              >
                <SelectTrigger className="border border-white/[0.08] bg-transparent text-sm text-white">
                  <SelectValue placeholder={t("onboarding.selectProvider")} />
                </SelectTrigger>
                <SelectContent className="!z-[20000] !bg-[var(--wf-control)] border-white/10 text-white">
                  {providers.map((p) => (
                    <SelectItem key={p.id} value={p.id} className="text-xs">
                      {p.name} ({p.protocol.toUpperCase()})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <div className="space-y-1.5">
              <Label className="block text-[13px] leading-[18px] text-white">{t("canvas.modelSettings.apiModel")}</Label>
              <Input
                value={newModelForm.id}
                onChange={(e) =>
                  setNewModelForm({ ...newModelForm, id: e.target.value })
                }
                placeholder="deepseek-chat, gpt-4o"
                className="text-sm bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)]"
              />
            </div>

            <div className="space-y-1.5">
              <Label className="block text-[13px] leading-[18px] text-white">{t("settings.modelEditor.name")}</Label>
              <Input
                value={newModelForm.name}
                onChange={(e) =>
                  setNewModelForm({ ...newModelForm, name: e.target.value })
                }
                placeholder="DeepSeek V3"
                className="text-sm bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)]"
              />
            </div>

            <div className="space-y-1.5">
              <Label className="block text-[13px] leading-[18px] text-white">{t("canvas.modelSettings.capabilities")}</Label>
              <Input
                value={newModelForm.description}
                onChange={(e) =>
                  setNewModelForm({ ...newModelForm, description: e.target.value })
                }
                placeholder={t("canvas.modelSettings.capabilitiesHint")}
                className="text-sm bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)]"
              />
            </div>
          </div>

          <div className="flex shrink-0 justify-end gap-2 border-t border-white/[0.08] px-5 py-3">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setAddModelDialogOpen(false)}
              className="rounded-full text-white hover:bg-white/[0.05]"
            >
              {t("canvas.common.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              disabled={!newModelForm.id.trim() || !addModelTargetProviderId}
              onClick={handleConfirmAddModel}
              className="rounded-full bg-[var(--wf-accent)] text-white"
            >
              {t("common.confirm")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      {/* ============================================================= */}
      {/* 弹窗：设置模型使用场景 */}
      {/* ============================================================= */}
      <Dialog
        open={Boolean(scenarioDialogTarget)}
        onOpenChange={(open) => {
          if (!open) setScenarioDialogTarget(null);
        }}
      >
        <DialogContent
          backdropClassName="bg-black/60"
          zIndexClass="z-[11000]"
          className="wf-model-dialog w-[min(440px,calc(100vw-32px))] !rounded-[22px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-2xl"
        >
          <CanvasDialogHeader title={t("canvas.modelSettings.configureScenarios")} description={scenarioDialogTarget?.modelName ?? t("composer.selectModel")} />
          <div className="min-h-0 overflow-y-auto space-y-[9px] p-5">
            <div className="text-xs text-white/50">
              {t("canvas.modelSettings.chooseScenarios")}
            </div>
            <div className="grid grid-cols-1 gap-[9px]">
              {MODEL_SCENARIO_OPTIONS.map((option) => {
                const checked = draftScenarios.includes(option.value);
                return (
                  <Label
                    key={option.value}
                    htmlFor={`model-scenario-${option.value}`}
                    className={cn(
                      "flex h-10 cursor-pointer items-center justify-between rounded-xl border px-3 text-left text-[13px] transition-colors",
                      checked
                        ? "border-[#0485f7]/45 bg-[#0485f7]/10 text-[#B9E1FF]"
                        : "border-white/[0.08] bg-transparent text-white hover:border-white/[0.16] hover:bg-white/[0.05]",
                    )}
                  >
                    <span>{t(option.labelKey)}</span>
                    <Checkbox className="rounded-[5px] border-white/20 bg-[var(--wf-panel)] text-white data-[state=checked]:border-[var(--wf-accent)] data-[state=checked]:bg-[var(--wf-accent)]"
                      id={`model-scenario-${option.value}`}
                      checked={checked}
                      onCheckedChange={() => toggleDraftScenario(option.value)}
                    />
                  </Label>
                );
              })}
            </div>
          </div>

          <div className="flex shrink-0 justify-end gap-2 border-t border-white/[0.08] px-5 py-3">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setScenarioDialogTarget(null)}
              className="rounded-full text-white hover:bg-white/[0.05]"
            >
              {t("canvas.common.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              onClick={handleSaveScenarios}
              className="rounded-full bg-[var(--wf-accent)] text-white"
            >
              {t("canvas.creativeLibrary.addDialog.save")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      {/* ============================================================= */}
      {/* 弹窗：删除服务商确认 */}
      {/* ============================================================= */}
      <Dialog
        open={Boolean(deleteConfirmProvider)}
        onOpenChange={(open) => {
          if (!open) setDeleteConfirmProvider(null);
        }}
      >
        <DialogContent
          backdropClassName="bg-black/60"
          zIndexClass="z-[11000]"
          className="wf-model-dialog w-[min(400px,calc(100vw-32px))] !rounded-[22px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-2xl"
        >
          <DialogTitle className="sr-only">{t("settings.models.deleteProvider")}</DialogTitle>
          <div className="min-h-0 overflow-y-auto p-5 text-center space-y-3.5">
            <div className="mx-auto flex h-10 w-10 items-center justify-center rounded-xl bg-red-500/15 text-red-400">
              <Trash2 size={18} />
            </div>
            <div className="text-[14px] leading-[22px] font-semibold text-white">
              {t("settings.models.removeTitle", { provider: deleteConfirmProvider?.name ?? "" })}
            </div>
            <div className="text-xs text-[var(--wf-muted)] max-w-xs mx-auto">
              {t("canvas.modelSettings.removeHint")}
            </div>
          </div>

          <div className="flex shrink-0 justify-end gap-2 border-t border-white/[0.08] px-5 py-3">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setDeleteConfirmProvider(null)}
              className="rounded-full text-white hover:bg-white/[0.05]"
            >
              {t("canvas.common.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              onClick={() => {
                if (deleteConfirmProvider) {
                  removeProvider(deleteConfirmProvider.id);
                  setDeleteConfirmProvider(null);
                }
              }}
              className="rounded-full bg-[#db3b3e] text-white"
            >
              {t("canvas.snippets.confirmRemove")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      {/* ============================================================= */}
      {/* 弹窗：添加 AI 供应商 */}
      {/* ============================================================= */}
      <Dialog open={addProviderDialogOpen} onOpenChange={setAddProviderDialogOpen}>
        <DialogContent
          backdropClassName="bg-black/60"
          zIndexClass="z-[11000]"
          className="wf-model-dialog w-[min(450px,calc(100vw-32px))] !rounded-[22px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-2xl overflow-hidden flex flex-col"
        >
          <CanvasDialogHeader title={t("settings.models.addProvider")} />
          <div className="min-h-0 overflow-y-auto p-5 space-y-3.5">
            {/* 1. 居中 Logo 预览与上传 */}
            <div className="flex flex-col items-center justify-center">
              <div className="relative group">
                <HoverInfo content={providerForm.logo ? t("canvas.modelSettings.changeLogo") : t("canvas.modelSettings.uploadLogo")}><button type="button" aria-label={t("canvas.modelSettings.providerLogo")}
                  onClick={() => fileInputRef.current?.click()}

                  className={`flex h-20 w-20 cursor-pointer items-center justify-center rounded-2xl border border-dashed transition-colors overflow-hidden ${
                    providerForm.logo
                      ? "border-white/30 bg-black/40"
                      : "border-white/15 bg-white/[0.02] hover:border-[#0485f7]/60 hover:bg-[#0485f7]/5 text-white/35 hover:text-[#61a8fb]"
                  }`}
                >
                  {providerForm.logo ? (
                    <img
                      src={providerForm.logo}
                      alt={t("canvas.modelSettings.logoPreview")}
                      className="h-full w-full object-cover"
                    />
                  ) : (
                    <div className="flex flex-col items-center justify-center gap-1">
                      <ImagePlus size={22} strokeWidth={1.8} />
                      <span className="text-xs font-medium">Logo</span>
                    </div>
                  )}
                </button></HoverInfo>

                {providerForm.logo && (
                  <HoverInfo content={t("canvas.modelSettings.clearLogo")}><button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      setProviderForm((prev) => ({ ...prev, logo: "" }));
                    }}

                    aria-label={t("canvas.modelSettings.clearLogo")}
                    className="absolute -right-2 -top-2 flex size-7 items-center justify-center rounded-lg bg-red-500 text-white shadow hover:bg-red-600 transition-colors"
                  >
                    <X size={16} strokeWidth={1.8} />
                  </button></HoverInfo>
                )}
              </div>

              <input
                ref={fileInputRef}
                type="file"
                accept="image/*"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (file) {
                    processImageFile(file, (dataUrl) => {
                      setProviderForm((prev) => ({ ...prev, logo: dataUrl }));
                    });
                  }
                  e.target.value = "";
                }}
              />
            </div>

            {/* 2. 两列并排：供应商名称 + 协议下拉框 */}
            <div className="grid grid-cols-2 gap-3 max-[430px]:grid-cols-1">
              <div className="space-y-1.5">
                <Label className="block text-[13px] leading-[18px] text-white">
                  {t("canvas.modelSettings.providerName")} <span className="text-red-400">*</span>
                </Label>
                <Input
                  value={providerForm.name}
                  onChange={(e) =>
                    setProviderForm({ ...providerForm, name: e.target.value })
                  }
                  placeholder="DeepSeek"
                  className="text-sm bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)] focus:border-white/30"
                />
              </div>

              <div className="space-y-1.5">
                <Label className="block text-[13px] leading-[18px] text-white">
                  {t("canvas.modelSettings.protocol")} <span className="text-red-400">*</span>
                </Label>
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <button
                      type="button"
                      className="flex h-10 w-full items-center justify-between gap-2 rounded-xl border border-white/[0.08] px-3 text-sm text-white/90 hover:bg-white/[0.06] transition-colors focus:outline-none focus-visible:border-white/30"
                    >
                      <span>
                        {PROTOCOLS.find((p) => p.value === providerForm.protocol)?.label ||
                          providerForm.protocol}
                      </span>
                      <ChevronDown size={16} className="text-[var(--wf-muted)] shrink-0" />
                    </button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    align="start"
                    sideOffset={4}
                    className="!z-[20000] min-w-[160px] rounded-xl border border-white/10 !bg-[var(--wf-control)] p-1 text-white shadow-2xl"
                  >
                    {PROTOCOLS.map((p) => {
                      const active = providerForm.protocol === p.value;
                      return (
                        <DropdownMenuItem
                          key={p.value}
                          onClick={() =>
                            setProviderForm({ ...providerForm, protocol: p.value })
                          }
                          className={cn(
                            "flex items-center justify-between rounded-lg px-2.5 py-1.5 text-[11.5px] cursor-pointer outline-none transition-colors",
                            active
                              ? "bg-[#0485f7]/15 text-[#61a8fb] font-medium"
                              : "text-white/80 hover:bg-white/[0.08] hover:text-white focus:bg-white/[0.08] focus:text-white data-[highlighted]:bg-white/[0.08] data-[highlighted]:text-white",
                          )}
                        >
                          <span>{p.label}</span>
                          {active && <Check size={16} className="text-[#61a8fb] shrink-0" />}
                        </DropdownMenuItem>
                      );
                    })}
                  </DropdownMenuContent>
                </DropdownMenu>
              </div>
            </div>

            {/* 3. API 代理地址 (整行) */}
            <div className="space-y-1.5">
              <Label className="block text-[13px] leading-[18px] text-white">
                {t("canvas.modelSettings.baseUrl")} <span className="text-red-400">*</span>
              </Label>
              <Input
                value={providerForm.baseUrl}
                onChange={(e) =>
                  setProviderForm({ ...providerForm, baseUrl: e.target.value })
                }
                placeholder="https://api.deepseek.com/v1"
                className="text-sm bg-transparent border-white/[0.08] text-white placeholder:text-[var(--wf-muted)] focus:border-white/30"
              />
            </div>
          </div>

          {/* Footer */}
          <div className="flex shrink-0 justify-end gap-2 border-t border-white/[0.08] px-5 py-3">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setAddProviderDialogOpen(false)}
              className="rounded-full text-white hover:bg-white/[0.05]"
            >
              {t("canvas.common.cancel")}
            </Button>
            <Button
              type="button"
              size="sm"
              disabled={!providerForm.name.trim() || !providerForm.baseUrl.trim()}
              onClick={handleConfirmAddProvider}
              className="rounded-full bg-[var(--wf-accent)] text-white disabled:opacity-40"
            >
              {t("common.confirm")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>

      {/* ============================================================= */}
      {/* 弹窗：更换供应商 Logo */}
      {/* ============================================================= */}
      <Dialog open={changeLogoDialogOpen} onOpenChange={setChangeLogoDialogOpen}>
        <DialogContent
          backdropClassName="bg-black/60"
          zIndexClass="z-[11000]"
          className="wf-model-dialog w-[min(380px,calc(100vw-32px))] !rounded-[22px] border border-white/10 bg-[var(--wf-panel)] p-0 text-white shadow-2xl overflow-hidden"
        >
          <CanvasDialogHeader title={t("canvas.modelSettings.changeNamedLogo", { name: selectedProvider?.name ?? "" })} />
          <div className="min-h-0 overflow-y-auto p-5 flex items-center gap-3">
            <HoverInfo content={t("canvas.modelSettings.uploadImage")}><button type="button" aria-label={t("canvas.modelSettings.uploadImage")}
              onClick={() => changeLogoFileInputRef.current?.click()}

              className="flex h-11 w-11 cursor-pointer items-center justify-center rounded-xl border border-dashed border-white/20 bg-white/[0.03] transition-all hover:border-[#0485f7]/60 hover:bg-[#0485f7]/10 overflow-hidden shrink-0"
            >
              <ProviderLogo
                logo={selectedProvider?.logo}
                name={selectedProvider?.name}
                size="lg"
              />
            </button></HoverInfo>

            <div className="min-w-0 flex-1 min-h-[60px] space-y-1">
              <div className="text-xs text-white/80">{t("canvas.modelSettings.uploadHint")}</div>
              <div className="text-xs text-[var(--wf-muted)]">{t("canvas.modelSettings.formats")}</div>
              {selectedProvider?.logo && (
                <button
                  type="button"
                  onClick={() => {
                    if (selectedProvider) {
                      updateProvider(selectedProvider.id, { logo: undefined });
                      setChangeLogoDialogOpen(false);
                    }
                  }}
                  className="text-xs text-red-400 hover:underline transition-colors block pt-0.5"
                >
                  {t("canvas.modelSettings.restoreLogo")}
                </button>
              )}
            </div>

            <input
              ref={changeLogoFileInputRef}
              type="file"
              accept="image/*"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file && selectedProvider) {
                  processImageFile(file, (dataUrl) => {
                    updateProvider(selectedProvider.id, { logo: dataUrl });
                    setChangeLogoDialogOpen(false);
                  });
                }
                e.target.value = "";
              }}
            />
          </div>

          <div className="flex shrink-0 justify-end gap-2 border-t border-white/[0.08] px-5 py-3">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setChangeLogoDialogOpen(false)}
              className="min-w-[54px] rounded-full text-white hover:bg-white/[0.05]"
            >
              {t("feedback.done")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
