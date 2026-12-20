import { HoverInfo } from "./ui/HoverInfo";
import { useEffect, useId, useMemo, useRef, useState, type RefObject } from "react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { useTranslation } from "react-i18next";
import { ArrowLeft, Brain, Check, ChevronDown, CircleHelp, Search, X, type LucideIcon } from "lucide-react";
import type { ThinkingSelection } from "../hooks/useComposerModelSettings";

import { EffortSlider } from "./ui/EffortSlider";

import { formatTokens } from "./chat-timeline/format";
import { Input } from "./shadcn/input";

import { TintButton } from "./ui/TintButton";

import { MorphingMenuShell } from "./ui/MorphingMenuShell";

import { cn } from "./shadcn/utils";
import { Button } from "./shadcn/button";



type ReasoningEffort = ThinkingSelection;



type ThinkingOption = {

  id: ReasoningEffort;

  label: string;

  icon: LucideIcon;

};



export type ModelOption = {
  hasApiKey?: boolean;
  id: string;
  label: string;
  providerLabel: string;
  providerId: string;
  modelName: string;
  contextWindow: number;
  thinkingLevels?: string[];
  thinkingDistinct?: string[];
  thinkingDisable?: boolean;
  defaultThinking?: ThinkingSelection;
};

type Props = {
  modelOnly?: boolean;

  open: boolean;

  disabled?: boolean;

  switching?: boolean;

  models: readonly ModelOption[];

  selectedModel: string;

  selectedThinking: ThinkingSelection;

  thinkingOptions: readonly ThinkingOption[];

  thinkingLevels?: readonly string[];

  thinkingDisable?: boolean;

  selectModelLabel: string;

  noModelsLabel: string;

  onOpenChange: (open: boolean) => void;

  onChooseModel: (id: string) => void;

  onChooseThinking: (id: ThinkingSelection) => void;

  triggerClassName?: string;
  horizontalBoundaryRef?: RefObject<HTMLElement | null>;

};



function ModelList({ models, selectedModel, switching, noModelsLabel, onChooseModel }: Pick<Props,
  "models" | "selectedModel" | "switching" | "noModelsLabel" | "onChooseModel">) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [provider, setProvider] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState(new Set<string>());
  const [searchCollapsed, setSearchCollapsed] = useState(new Set<string>());
  const [cursor, setCursor] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const needle = query.trim().toLocaleLowerCase();
  const groups = useMemo(() => {
    const result = new Map<string, { id: string; name: string; items: ModelOption[] }>();
    for (const model of models) {
      const group = result.get(model.providerId) ?? { id: model.providerId, name: model.providerLabel, items: [] };
      if (!needle || [model.label, model.modelName, model.providerLabel].some(text => text.toLocaleLowerCase().includes(needle))) {
        group.items.push(model);
      }
      result.set(group.id, group);
    }
    return [...result.values()];
  }, [models, needle]);
  const selectedProvider = groups.some(group => group.id === provider) ? provider : null;
  const visible = groups.filter(group => group.items.length && (!selectedProvider || group.id === selectedProvider));
  const expanded = (id: string) => !!selectedProvider || !(needle ? searchCollapsed : collapsed).has(id);
  const choices = visible.flatMap(group => expanded(group.id) ? group.items : []).filter(model => model.hasApiKey !== false);
  const count = groups.reduce((sum, group) => sum + group.items.length, 0);
  const current = choices.find(model => model.id === cursor);
  useEffect(() => {
    const frame = requestAnimationFrame(() => search.current?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  }, []);
  useEffect(() => {
    if (list.current) list.current.scrollTop = 0;
    setCursor(null);
  }, [needle, selectedProvider]);
  useEffect(() => {
    if (cursor) list.current?.querySelector('[data-cursor="true"]')?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  if (!models.length) return <div className="px-2 py-3 text-xs text-text-secondary">{noModelsLabel}</div>;
  return <div data-model-picker>
    <div className="relative">
      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-text-secondary" />
      <Input ref={search} value={query} onChange={event => {
        setQuery(event.target.value);
        setSearchCollapsed(new Set());
      }}
        className="h-9 rounded-lg pl-8 pr-8 text-[13px]" aria-label={t("composer.searchModels")} placeholder={t("composer.searchModels")}
        onKeyDown={event => {
          if (event.nativeEvent.isComposing) { event.stopPropagation(); return; }
          if (!choices.length) return;
          if (event.key === "Enter") {
            event.preventDefault();
            if (current || needle) onChooseModel((current ?? choices[0]).id);
          } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            const step = event.key === "ArrowDown" ? 1 : -1;
            const index = current ? choices.indexOf(current) : step === 1 ? -1 : 0;
            setCursor(choices[(index + step + choices.length) % choices.length].id);
          }
        }} />
      {query && <Button variant="ghost" size="icon" className="absolute right-1 top-1 size-7 text-text-secondary"
        aria-label={t("composer.clearModelSearch")} onClick={() => { setQuery(""); search.current?.focus(); }}>
        <X className="size-3.5" />
      </Button>}
    </div>
    <div className="custom-scrollbar my-2 flex max-h-20 flex-wrap gap-1 overflow-y-auto overscroll-contain" role="group" aria-label={t("composer.modelProviders")}>
      {[{ id: null, name: t("composer.allModels"), count }, ...groups.map(group => ({
        id: group.id, name: group.name, count: group.items.length,
      }))].map(item => <Button key={item.id ?? ""} variant="ghost" size="sm" title={item.name}
        aria-pressed={item.id === selectedProvider}
        onClick={event => {
          setProvider(item.id);
          event.currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" });
        }}
        className={cn("h-6 max-w-[155px] shrink-0 gap-1.5 rounded-full px-2.5 text-xs",
          item.id === selectedProvider ? "bg-sidebar-highlight text-text-base" : "text-text-secondary hover:bg-hover-bg")}>
        <span className="truncate">{item.name}</span><span className="text-[11px] tabular-nums opacity-70">{item.count}</span>
      </Button>)}
    </div>
    <div ref={list} className="custom-scrollbar overflow-y-auto overscroll-contain"
      style={{ height: `min(${Math.min(298, models.length * 34 + groups.length * 30 + 4)}px, 42vh)` }}>
      {!visible.length && <p role="status" className="py-6 text-center text-xs text-text-secondary">{t("composer.noMatchingModels")}</p>}
      {visible.map(group => <div key={group.id}>
        {!selectedProvider && <Button variant="ghost" size="sm" aria-expanded={expanded(group.id)}
          className="h-[30px] w-full justify-start gap-1.5 rounded-md px-1.5 text-xs font-medium text-text-secondary"
          onClick={() => (needle ? setSearchCollapsed : setCollapsed)(previous => {
            const next = new Set(previous);
            if (next.has(group.id)) next.delete(group.id); else next.add(group.id);
            return next;
          })}>
          <ChevronDown className={cn("size-3.5 transition-transform", !expanded(group.id) && "-rotate-90")} />
          <span className="truncate">{group.name}</span><span className="ml-auto tabular-nums">{group.items.length}</span>
        </Button>}
        {expanded(group.id) && group.items.map(model => {
          const selected = model.id === selectedModel;
          const reasoning = model.thinkingLevels?.some(level => level !== "off" && level !== "none");
          return <Button key={model.id} variant="ghost" size="sm" data-menu-item={model.id}
            disabled={model.hasApiKey === false}
            aria-pressed={selected} aria-busy={switching || undefined} data-cursor={cursor === model.id}
            title={model.label === model.modelName ? model.label : `${model.label} · ${model.modelName}`}
            onClick={() => onChooseModel(model.id)}
            className={cn("h-[34px] w-full justify-start gap-2 rounded-lg pr-2 text-left text-[13px] font-normal hover:bg-hover-bg",
              selectedProvider ? "pl-2" : "pl-7", selected && "bg-ui-tint font-medium", cursor === model.id && "bg-sidebar-highlight")}>
            <span className="min-w-0 flex-1 truncate">{model.label}</span>
            {model.hasApiKey === false && <span className="shrink-0 text-xs">{t("composer.missingModelKey")}</span>}
            {model.contextWindow > 0 && <span className="shrink-0 text-[11px] tabular-nums text-text-secondary">{formatTokens(model.contextWindow)}</span>}
            {reasoning && <Brain aria-label={t("composer.selectThinking")} className="size-3.5 text-text-secondary" />}
            <Check className={cn("size-3.5", !selected && "invisible")} />
          </Button>;
        })}
      </div>)}
    </div>
  </div>;
}

function RollingEffort({ label, index }: { label: string; index: number }) {
  const reducedMotion = useReducedMotion();
  const [shown, setShown] = useState({ index, direction: 1 });
  if (shown.index !== index) {
    setShown({ index, direction: index > shown.index ? 1 : -1 });
  }

  return (
    <span className="relative inline-flex h-5 min-w-10 items-center justify-end overflow-hidden text-text-secondary" aria-live="polite">
      <AnimatePresence initial={false} mode="popLayout" custom={shown.direction}>
        <motion.span
          key={index}
          custom={shown.direction}
          initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: shown.direction > 0 ? "100%" : "-100%" }}
          animate={{ opacity: 1, y: 0 }}
          exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: shown.direction > 0 ? "-100%" : "100%" }}
          transition={{ duration: reducedMotion ? 0 : 0.18, ease: "easeOut" }}
          className="absolute right-0 whitespace-nowrap font-medium"
        >
          {label}
        </motion.span>
      </AnimatePresence>
    </span>
  );
}



export function ModelThinkingSelector({
  modelOnly = false,

  open,

  disabled = false,

  switching = false,

  models,

  selectedModel,

  selectedThinking,

  thinkingOptions,
  thinkingLevels,
  thinkingDisable,

  selectModelLabel,

  noModelsLabel,

  onOpenChange,

  onChooseModel,

  onChooseThinking,

  triggerClassName,
  horizontalBoundaryRef,

}: Props) {
  const { t } = useTranslation();

  const morphLayoutId = useId().replace(/:/g, "");
  const [panelView, setPanelView] = useState<"thinking" | "models">(modelOnly ? "models" : "thinking");
  const [previewThinking, setPreviewThinking] = useState<ThinkingSelection>();

  const unavailableOption = { label: t("composer.thinkingUnavailable"), icon: CircleHelp };
  const shownThinking = previewThinking ?? selectedThinking;
  const selectedThinkingOption = thinkingOptions.find(option => option.id === shownThinking) ?? unavailableOption;
  const selectedThinkingIndex = Math.max(0, thinkingOptions.findIndex(option => option.id === shownThinking));

  const selectedOption = models.find((model) => model.id === selectedModel);
  const declaredLevels = selectedOption?.thinkingDistinct?.length ? selectedOption.thinkingDistinct : thinkingLevels ?? selectedOption?.thinkingLevels ?? [];
  const supportedLevels = new Set(declaredLevels.map((level) => level === "none" ? "off" : level));
  const canDisableThinking = thinkingDisable ?? selectedOption?.thinkingDisable ?? true;
  const hasReasoning = declaredLevels.some(level => level !== "off" && level !== "none");
  const effortOptions = thinkingOptions.filter(option => option.id === "auto"
    ? hasReasoning
    : supportedLevels.has(option.id)
      && (option.id !== "off" || canDisableThinking));
  const pillModel = selectedOption?.hasApiKey === false
    ? `${t("composer.missingModelKey")} · ${selectedOption.label}`
    : selectedOption?.label || (selectedModel ? selectedModel : selectModelLabel);

  useEffect(() => {
    if (open) {
      setPanelView(modelOnly ? "models" : "thinking");
      setPreviewThinking(undefined);
    }
  }, [open, modelOnly]);

  useEffect(() => {
    setPreviewThinking(undefined);
  }, [selectedThinking]);

  const trigger = (
    <HoverInfo content={`${selectModelLabel} / ${selectedThinkingOption.label}`}><TintButton
      type="button"
      disabled={disabled}
      aria-expanded={open}
      onClick={() => onOpenChange(!open)}
      className={cn("flex h-8 min-w-0 max-w-[210px] items-center rounded-full px-3 text-xs", triggerClassName)}

    >
      {!modelOnly && <selectedThinkingOption.icon size={12} className="mr-1.5 shrink-0 text-text-secondary" />}
      <span className="truncate font-medium" title={pillModel}>{pillModel}</span>
      {!modelOnly && <span className="ml-1.5 shrink-0 text-text-secondary">{selectedThinkingOption.label}</span>}
      <ChevronDown size={10} className="ml-2 shrink-0 text-text-secondary" />
    </TintButton></HoverInfo>
  );

  return (
    <MorphingMenuShell
      open={open}
      onOpenChange={onOpenChange}
      layoutId={morphLayoutId}
      trigger={trigger}
      className="flex h-8 min-w-0 max-w-full items-center"
      panelClassName={modelOnly || panelView === "models" ? "w-[364px]" : "w-[280px]"}
      panelAlign="right"
      horizontalBoundaryRef={horizontalBoundaryRef}
      zIndex={50}
    >
      <div className="py-2">
        {modelOnly || panelView === "models" ? (
          <div className="px-3 pb-1">
            {!modelOnly && (
              <div className="mb-1 flex items-center">
                <Button
                  variant="ghost"
                  size="sm"
                  className="-ml-2 h-7 px-2 text-[12px] text-text-secondary"
                  onClick={() => setPanelView("thinking")}
                >
                  <ArrowLeft size={13} aria-hidden="true" />
                  {t("composer.backToThinking")}
                </Button>
              </div>
            )}
            <ModelList models={models} selectedModel={selectedModel} switching={switching} noModelsLabel={noModelsLabel}
              onChooseModel={id => { onChooseModel(id); onOpenChange(false); }} />
          </div>
        ) : (
          <div className="px-3 pb-1 pt-0.5">
            <div className="mb-1.5 flex items-center justify-between text-[12px]">
              <Button
                variant="ghost"
                className="-ml-2 h-7 min-w-0 max-w-[210px] justify-start px-2 text-left text-[12px] font-medium text-text-base"
                aria-label={t("composer.selectModel")}
                onClick={() => setPanelView("models")}
              >
                <span className="truncate">{pillModel}</span>
              </Button>
              <RollingEffort label={selectedThinkingOption.label} index={selectedThinkingIndex} />
            </div>
            <div className="pt-2">
              {effortOptions.length <= 1 ? (
                <div className="py-1 text-sm text-text-secondary">{effortOptions[0]?.label ?? unavailableOption.label}</div>
              ) : (
                <EffortSlider
                  stops={effortOptions.map((option) => ({
                    value: option.id,
                    label: option.label,
                    icon: option.icon,
                  }))}
                  value={selectedThinking ?? ""}
                  onPreview={(value) => setPreviewThinking(value as ThinkingSelection)}
                  onChange={(value) => onChooseThinking(value as ThinkingSelection)}
                  showStops={false}
                  ariaLabel={t("composer.selectThinking")}
                  disabled={disabled}
                />
              )}
            </div>
          </div>
        )}
      </div>
    </MorphingMenuShell>
  );

}

