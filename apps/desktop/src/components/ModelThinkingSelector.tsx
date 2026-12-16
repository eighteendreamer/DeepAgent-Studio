import { HoverInfo } from "./ui/HoverInfo";
import { useEffect, useId, useState, type RefObject } from "react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { useTranslation } from "react-i18next";
import { ArrowLeft, Check, ChevronDown, CircleHelp, type LucideIcon } from "lucide-react";
import type { ThinkingSelection } from "../hooks/useComposerModelSettings";

import { EffortSlider } from "./ui/EffortSlider";

import { ListItem } from "./ui/ListItem";

import { TintButton } from "./ui/TintButton";

import { MorphingMenuShell } from "./ui/MorphingMenuShell";

import { MENU_ITEM_ATTR, SlidingMenuList } from "./ui/SlidingMenuList";

import { cn } from "./shadcn/utils";
import { Button } from "./shadcn/button";



type ReasoningEffort = ThinkingSelection;



type ThinkingOption = {

  id: ReasoningEffort;

  label: string;

  icon: LucideIcon;

};



export type ModelOption = {
  id: string;
  label: string;
  providerLabel: string;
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



/** 标题、选项容器与滑轨统一外沿，选项文字保留独立内边距。 */
const MODEL_MENU = {
  padX: "px-3",
  section: "flex items-center py-1 text-[12px]",
  pill: "left-0 right-0 rounded-lg",
} as const;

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
  const pillModel = selectedOption?.label || (selectedModel ? selectedModel : selectModelLabel);

  useEffect(() => {
    if (open) {
      setPanelView(modelOnly ? "models" : "thinking");
      setPreviewThinking(undefined);
    }
  }, [open, modelOnly]);

  useEffect(() => {
    setPreviewThinking(undefined);
  }, [selectedThinking]);

  const modelList = models.length === 0 ? (
    <div className="rounded-lg px-2.5 py-2 text-[12px] text-text-secondary">{noModelsLabel}</div>
  ) : (
    <SlidingMenuList activeId={selectedModel} pillClassName={MODEL_MENU.pill} className="w-full py-0.5">
      {Array.from(new Map(models.map((model) => [model.providerLabel, model])).keys()).map((provider) => (
        <div key={provider} className="pb-1 last:pb-0">
          <div className="flex items-center gap-2 px-2.5 pb-1 pt-2 text-[11px] font-normal text-text-secondary">
            <span className="min-w-0 truncate">{provider}</span>
            <span aria-hidden="true" className="h-px min-w-3 flex-1 bg-border-theme opacity-[0.55]" />
          </div>
          {models.filter((model) => model.providerLabel === provider).map((model) => {
            const selected = model.id === selectedModel;
            return (
              <ListItem
                key={model.id}
                {...{ [MENU_ITEM_ATTR]: model.id }}
                sliding
                selected={selected}
                aria-busy={switching || undefined}
                onClick={() => {
                  onChooseModel(model.id);
                  onOpenChange(false);
                }}
                className="cursor-pointer gap-2 py-2 pl-5 pr-2.5 text-left text-[13px] text-text-base"
              >
                <span className={cn("min-w-0 truncate", selected ? "font-semibold" : "font-medium")}>{model.label}</span>
                {selected && <Check size={12} className="shrink-0 text-text-base" />}
              </ListItem>
            );
          })}
        </div>
      ))}
    </SlidingMenuList>
  );

  const trigger = (
    <HoverInfo content={`${selectModelLabel} / ${selectedThinkingOption.label}`}><TintButton
      type="button"
      disabled={disabled}
      aria-expanded={open}
      onClick={() => onOpenChange(!open)}
      className={cn("flex h-8 min-w-0 max-w-[min(210px,100%)] items-center rounded-full px-3 text-xs", triggerClassName)}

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
      panelClassName="w-[280px]"
      panelAlign="right"
      horizontalBoundaryRef={horizontalBoundaryRef}
      zIndex={50}
    >
      <div className="py-2">
        {modelOnly || panelView === "models" ? (
          <div className={cn(MODEL_MENU.padX, "pb-1")}>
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
            <div className={MODEL_MENU.section}>
              <span className="font-medium text-text-base">{t("composer.selectModel")}</span>
            </div>
            <div className="max-h-[280px] overflow-y-auto overscroll-contain">
              {modelList}
            </div>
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

