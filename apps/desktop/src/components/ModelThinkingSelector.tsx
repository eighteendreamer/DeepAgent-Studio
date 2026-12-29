import { useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUpRight, Brain, Check, ChevronDown, CircleAlert, Clock3, Cpu, LoaderCircle, Search, SearchX, X, type LucideIcon } from "lucide-react";
import type { ComposerModelOption, ThinkingSelection } from "../hooks/useComposerModelSettings";
import { ModelFamilyIcon } from "./ModelFamilyIcon";
import { OpenModelSettingsContext } from "./ModelSettingsContext";
import { Button } from "./shadcn/button";
import { cn } from "./shadcn/utils";
import { EffortSlider } from "./ui/EffortSlider";
import { HoverInfo } from "./ui/HoverInfo";
import { MorphingMenuShell } from "./ui/MorphingMenuShell";
import { MENU_LIST } from "./ui/motion";
import { TintButton } from "./ui/TintButton";

type ThinkingOption = { id: ThinkingSelection; label: string; icon: LucideIcon };
export type ModelOption = ComposerModelOption;

type Props = {
  modelOnly?: boolean;
  open: boolean;
  disabled?: boolean;
  switchingTo?: string;
  switchFailed?: boolean;
  models: readonly ModelOption[];
  selectedModel: string;
  selectedThinking: ThinkingSelection;
  thinkingOptions: readonly ThinkingOption[];
  selectModelLabel: string;
  noModelsLabel: string;
  onOpenChange: (open: boolean) => void;
  onChooseModel: (id: string) => void;
  onChooseThinking: (id: ThinkingSelection) => void;
  triggerClassName?: string;
  horizontalBoundaryRef?: RefObject<HTMLElement | null>;
};

const glyph = "size-4 shrink-0 stroke-[1.8]";
const supportsThinking = (model: ModelOption) => model.thinkingLevels.some(level => level !== "off");

function ModelList({ open, models, selectedModel, switchingTo, noModelsLabel, disabled,
  onChooseModel, onOpenChange, modelOnly }: Props) {
  const { t } = useTranslation();
  const openSettings = useContext(OpenModelSettingsContext);
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  // Keep the current model in reach on open, without reordering rows under the pointer.
  const [initialModel, setInitialModel] = useState(selectedModel);
  const searchable = models.length > 1;
  const needle = searchable ? query.trim().toLocaleLowerCase() : "";
  const orderedGroups = useMemo(() => {
    const groups = new Map<string, { id: string; name: string; models: ModelOption[] }>();
    for (const model of models) {
      let group = groups.get(model.providerId);
      if (!group) {
        group = { id: model.providerId, name: model.providerLabel, models: [] };
        groups.set(group.id, group);
      }
      if (model.id === initialModel) group.models.unshift(model);
      else group.models.push(model);
    }
    const ordered = [...groups.values()];
    const current = ordered.findIndex(group => group.models[0].id === initialModel);
    if (current > 0) ordered.unshift(...ordered.splice(current, 1));
    return ordered;
  }, [initialModel, models]);
  // Filter within the original groups so typing never changes the order of matching providers.
  const providers = !needle ? orderedGroups : orderedGroups.map(group => ({
    ...group,
    models: group.models.filter(model => [model.label, model.modelName, group.name]
      .some(text => text.toLocaleLowerCase().includes(needle))),
  })).filter(group => group.models.length);
  const choices = providers.flatMap(group => group.models).filter(model => model.hasApiKey !== false);
  const busy = !!switchingTo;

  // A panel reopened during its exit is still mounted. Start a new search session.
  useLayoutEffect(() => {
    if (!open) return;
    setInitialModel(selectedModel);
    setQuery("");
  }, [open]);
  useEffect(() => {
    if (open) search.current?.focus({ preventScroll: true });
  }, [open]);
  useLayoutEffect(() => {
    if (!open) return;
    if (list.current) list.current.scrollTop = 0;
    setCursor(null);
  }, [open, needle]);
  useEffect(() => {
    if (cursor) list.current?.querySelector('[data-cursor="true"]')?.scrollIntoView({ block: "nearest" });
  }, [cursor]);

  const choose = (model: ModelOption) => {
    if (disabled || busy || model.hasApiKey === false) return;
    setCursor(null);
    if (model.id !== selectedModel) onChooseModel(model.id);
    if (modelOnly) onOpenChange(false);
  };

  if (!models.length) return openSettings ? (
    <div className="flex items-center justify-between gap-2 p-3 text-[13px] text-text-secondary">
      <Cpu className={glyph} /><span className="min-w-0 flex-1 truncate">{t("composer.modelNotConfigured")}</span>
      <Button size="sm" variant="ghost" className="gap-1 px-2 text-[13px] text-primary"
        onClick={() => { onOpenChange(false); openSettings(); }}>
        {t("composer.openModelSettings")}<ArrowUpRight className={glyph} />
      </Button>
    </div>
  ) : <div className="p-4 text-xs text-text-secondary">{noModelsLabel}</div>;

  return <div data-model-picker className={cn("flex flex-col p-2 [--ui-interactive-radius:10px]",
    searchable ? "min-h-[120px]" : "min-h-[52px]")}>
    {searchable && <div className="studio-picker-search shrink-0 !gap-3">
      <Search className={glyph} aria-hidden="true" />
      <input ref={search} value={query} onChange={event => setQuery(event.target.value)}
        aria-label={t("composer.searchModels")} placeholder={t("composer.searchModels")}
        onBlur={() => setCursor(null)}
        onKeyDown={event => {
          if (event.nativeEvent.isComposing) { event.stopPropagation(); return; }
          if (busy || !choices.length) return;
          const index = choices.findIndex(model => model.id === cursor);
          if (event.key === "Enter") {
            event.preventDefault();
            if (index >= 0 || needle) choose(choices[Math.max(index, 0)]);
          } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            const next = event.key === "ArrowDown" ? index + 1 : (index <= 0 ? choices.length : index) - 1;
            setCursor(choices[next % choices.length].id);
          }
        }} />
      {query && <Button variant="ghost" size="icon" className="-mr-1 size-7 text-text-secondary"
        aria-label={t("composer.clearModelSearch")} onClick={() => { setQuery(""); search.current?.focus(); }}>
        <X className={glyph} />
      </Button>}
    </div>}
    <div ref={list} onPointerMove={() => { if (cursor) setCursor(null); }}
      className={cn("custom-scrollbar flex min-h-9 max-h-[280px] flex-col gap-1 overflow-y-auto overscroll-contain", searchable && "mt-1 scroll-pt-7")}>
      {!providers.length && <div role="status" className="flex flex-col items-center gap-2 py-4 text-[13px] text-text-secondary">
        <SearchX className={glyph} />{t("composer.noMatchingModels")}
      </div>}
      {providers.map(group => <div key={group.id} role="group" aria-label={group.name} className="flex shrink-0 flex-col gap-1">
        {searchable && <div data-model-provider className="sticky -top-px z-10 h-6 truncate bg-elevated-bg px-2 text-xs font-medium leading-6 text-text-secondary">
          {group.name}
        </div>}
        {group.models.map(model => {
          const selected = model.id === selectedModel;
          const pending = model.id === switchingTo;
          const missingKey = model.hasApiKey === false;
          const detail = [model.label, model.label !== model.modelName && model.modelName, model.providerLabel].filter(Boolean).join(" · ");
          return <HoverInfo key={model.id} content={!searchable || model.label !== model.modelName ||
            model.label.length > 24 ? detail : undefined}>
            <Button variant="ghost" size="sm" data-menu-item={model.id} disabled={missingKey || disabled}
              aria-disabled={busy || undefined} aria-pressed={selected} aria-busy={pending || undefined}
              data-cursor={cursor === model.id} onClick={() => choose(model)}
              className={cn("h-9 w-full shrink-0 justify-start gap-2 px-2 text-left text-[13px] font-medium",
                MENU_LIST.choiceFeedback, cursor === model.id && "bg-ui-tint",
                cursor && cursor !== model.id && "enabled:hover:bg-transparent")}>
              <ModelFamilyIcon modelName={model.modelName} />
              <span className="ml-1 min-w-0 flex-1 truncate">{model.label}</span>
              {missingKey && <span className="shrink-0 text-xs text-text-secondary">{t("composer.missingModelKey")}</span>}
              {pending ? <LoaderCircle aria-label={t("composer.modelSwitching")} className={cn(glyph, "animate-spin text-primary motion-reduce:animate-none")} />
                : !missingKey && <Check className={cn(glyph, "text-text-base", !selected && "invisible")} />}
            </Button>
          </HoverInfo>;
        })}
      </div>)}
    </div>
  </div>;
}

export function ModelThinkingSelector(props: Props) {
  const { open, onOpenChange, selectedModel, selectedThinking, thinkingOptions, modelOnly,
    selectModelLabel, triggerClassName, horizontalBoundaryRef, onChooseThinking, disabled, switchingTo } = props;
  const { t } = useTranslation();
  const id = useId();
  const [preview, setPreview] = useState<ThinkingSelection>();
  const [attemptedSwitch, setAttemptedSwitch] = useState(false);
  const current = props.models.find(model => model.id === selectedModel);
  // Auto is a separate choice unless the model has one declared stop and it is the default.
  const fixed = current?.thinkingLevels.length === 1 && current.thinkingLevels[0] === current.defaultThinking;
  const options = !modelOnly && current && supportsThinking(current) ? thinkingOptions.filter(option =>
    option.id === "auto" ? !fixed : current.thinkingLevels.includes(option.id)) : [];
  const effort = options.find(option => option.id === selectedThinking) ?? options[0];
  const shown = options.find(option => option.id === preview) ?? effort;
  const pillModel = current?.label || selectModelLabel;

  useLayoutEffect(() => { setPreview(undefined); }, [open, selectedModel, selectedThinking]);
  useEffect(() => { if (!open) setAttemptedSwitch(false); }, [open]);
  const switchStatus = switchingTo
    ? <span role="status" className="flex items-center gap-2 text-xs text-text-secondary">
        <Clock3 className={glyph} />{t("composer.modelSwitching")}
      </span>
    : attemptedSwitch && props.switchFailed && <span role="status" className="flex items-center gap-2 text-xs text-red-600 dark:text-red-400">
        <CircleAlert className={glyph} />{t("composer.modelSwitchRetry")}
      </span>;

  const trigger = (
    <HoverInfo content={[pillModel, effort?.label, current?.hasApiKey === false && t("composer.missingModelKey")].filter(Boolean).join(" / ")}>
      <TintButton type="button" disabled={disabled} aria-expanded={open} aria-haspopup="dialog"
        aria-label={current ? `${selectModelLabel} · ${pillModel}` : selectModelLabel}
        onClick={() => onOpenChange(!open)}
        className={cn("flex h-8 min-w-0 max-w-[218px] items-center gap-2 rounded-[10px] bg-transparent px-2.5 text-[13px] hover:bg-ui-tint aria-expanded:bg-ui-tint",
          modelOnly && "max-w-[210px]", triggerClassName)}>
        {current && <ModelFamilyIcon modelName={current.modelName} />}
        <span data-model-label className="truncate font-medium">{pillModel}</span>
        {effort && <span className="inline-grid shrink-0 text-center text-xs text-text-secondary">
          {options.map(option => <span key={option.id} aria-hidden="true" className="invisible col-start-1 row-start-1">{option.label}</span>)}
          <span className="col-start-1 row-start-1">{effort.label}</span>
        </span>}
        <ChevronDown size={14} strokeWidth={1.8} className="shrink-0 text-text-secondary" />
      </TintButton>
    </HoverInfo>
  );

  return (
    <MorphingMenuShell liquid open={open} onOpenChange={onOpenChange} layoutId={id} trigger={trigger}
      className="flex h-8 min-w-0 max-w-full items-center"
      panelClassName="flex w-[356px] max-h-[inherit] flex-col"
      panelLabel={selectModelLabel} panelAlign="right" panelPlacement="auto" panelGap={12}
      panelShadow="var(--studio-menu-shadow)"
      horizontalBoundaryRef={horizontalBoundaryRef} zIndex={50}>
      <ModelList {...props} onChooseModel={model => { setAttemptedSwitch(true); props.onChooseModel(model); }} />
      {(effort || switchStatus) && <div data-model-effort={effort ? "" : undefined} className="mx-4 shrink-0 border-t border-border-theme pt-3 pb-2">
        <div className="mb-2 flex h-5 items-center gap-3 text-[13px] font-medium">
          {switchStatus || <><Brain className={glyph} /><span>{t("composer.thinkingIntensity")}</span></>}
          {shown && <span aria-live="polite" className={options.length > 1 ? "sr-only" : "ml-auto text-xs text-text-secondary"}>{shown.label}</span>}
        </div>
        {options.length > 1 && <EffortSlider key={selectedModel}
          stops={options.map(({ id, label }) => ({ value: id, label }))}
          value={effort.id} ariaLabel={t("composer.thinkingIntensity")}
          onPreview={setPreview} onChange={level => { setAttemptedSwitch(false); onChooseThinking(level); }}
          disabled={disabled || !!switchingTo || current?.hasApiKey === false} />}
      </div>}
    </MorphingMenuShell>
  );
}

