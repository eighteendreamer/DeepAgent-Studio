import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getHarnessModelSelection,
  getSettings,
  listActiveHarnessModels,
  selectHarnessModel,
  SETTINGS_CHANGED_EVENT,
} from "../api";
import type { HarnessActiveModelView } from "../api";
import { message } from "../components/message";
import type { SettingsView } from "../types";
import type { HarnessThinkingLevel } from "../harnessModelsApi";

export type ThinkingLevel = HarnessThinkingLevel;
export type ThinkingSelection = ThinkingLevel | "auto";
type Choice<T> = { revision: number; value: T };
type Pending = { model?: Choice<string>; effort?: Choice<ThinkingSelection> & { model: string } };
type ModelSwitch = { target: string; previous: string; previousThinking: ThinkingSelection };

function levelFromBackend(value: string | null | undefined): ThinkingSelection {
  if (value == null || value === "default" || value === "auto") return "auto";
  if (value === "none") return "off";
  if (value === "minimal") return "low";
  if (value === "xhigh") return "max";
  return ["off", "low", "medium", "high", "max"].includes(value)
    ? value as ThinkingLevel
    : "auto";
}

function backendEffort(value: ThinkingSelection): string {
  if (value === "auto") return "auto";
  return value === "off" ? "none" : value;
}

function canChooseEffort(model: ComposerModelOption, level: ThinkingSelection): boolean {
  return model.hasApiKey !== false && model.thinkingLevels.some(item => item !== "off")
    && (level === "auto" || model.thinkingLevels.includes(level));
}

function selectedEffortForModel(
  model: Pick<ComposerModelOption, "thinkingLevels"> | null,
  value: string | null | undefined,
): ThinkingSelection {
  if (!model?.thinkingLevels.some(level => level !== "off")) return "off";
  const level = levelFromBackend(value);
  return model.thinkingLevels.includes(level) ? level : "auto";
}

export interface ComposerModelOption {
  hasApiKey?: boolean;
  id: string;
  label: string;
  modelName: string;
  providerId: string;
  providerLabel: string;
  contextWindow: number;
  thinkingLevels: string[];
  thinkingDistinct: string[];
  thinkingDisable: boolean;
  defaultThinking: ThinkingSelection;
}

function optionId(model: HarnessActiveModelView): string {
  return JSON.stringify([model.providerId, model.modelName]);
}

function optionFromActive(model: HarnessActiveModelView): ComposerModelOption {
  const declared = model.thinkingDistinct.length ? model.thinkingDistinct : model.thinkingLevels;
  const thinkingLevels = [...new Set(declared.map(levelFromBackend)
    .filter(level => level !== "auto" && (level !== "off" || model.thinkingDisable)))];
  return {
    id: optionId(model),
    hasApiKey: model.hasApiKey,
    label: model.displayName || model.modelName,
    modelName: model.modelName,
    providerId: model.providerId,
    providerLabel: model.providerChannel || model.providerId,
    contextWindow: model.effectiveContextWindow ?? model.contextWindow,
    thinkingLevels,
    thinkingDistinct: model.thinkingDistinct.length ? thinkingLevels : [],
    thinkingDisable: model.thinkingDisable,
    defaultThinking: selectedEffortForModel({ thinkingLevels }, model.defaultReasoningEffort),
  };
}

/** Composer model state keeps the existing ordered settings writer intact. */
export function useComposerModelSettings() {
  const { t } = useTranslation();
  const current = useRef<SettingsView | null>(null);
  const optionsRef = useRef<ComposerModelOption[]>([]);
  const catalog = useRef<ComposerModelOption[]>([]);
  const selectedOption = useRef<ComposerModelOption | null>(null);
  const pending = useRef<Pending>({});
  const acceptedModel = useRef<string | null>(null);
  const acceptedEffort = useRef<ThinkingSelection>("auto");
  const revision = useRef(0);
  const readVersion = useRef(0);
  const draining = useRef(false);
  const mounted = useRef(false);
  const [modelSwitchFailed, setModelSwitchFailed] = useState(false);
  const [state, setState] = useState({
    view: null as SettingsView | null,
    options: [] as ComposerModelOption[],
    activeOptions: [] as ComposerModelOption[],
    model: "",
    effort: "auto" as ThinkingSelection,
    modelSwitch: null as ModelSwitch | null,
    saving: false,
  });

  const displayedEffort = () => pending.current.effort?.value ?? (pending.current.model
    ? optionsRef.current.find(option => option.id === pending.current.model?.value)?.defaultThinking ?? "auto"
    : acceptedEffort.current);

  const publish = () => {
    if (!mounted.current) return;
    setState({
      view: current.current,
      options: optionsRef.current,
      activeOptions: catalog.current,
      model: pending.current.model?.value ?? acceptedModel.current ?? "",
      effort: displayedEffort(),
      modelSwitch: pending.current.model ? {
        target: pending.current.model.value,
        previous: acceptedModel.current ?? "",
        previousThinking: acceptedEffort.current,
      } : null,
      saving: draining.current,
    });
  };

  const updateOptions = () => {
    const selected = selectedOption.current;
    if (!selected) {
      optionsRef.current = catalog.current;
      return;
    }
    const index = catalog.current.findIndex(option => option.id === selected.id);
    if (index < 0) {
      optionsRef.current = [selected, ...catalog.current];
      return;
    }
    // The receipt can already contain new capabilities while the catalog is reloading.
    if (catalog.current[index] !== selected) {
      const updated = catalog.current.slice();
      updated[index] = updated[index].hasApiKey === false ? { ...selected, hasApiKey: false } : selected;
      catalog.current = updated;
    }
    optionsRef.current = catalog.current;
  };

  const acceptSelection = (receipt: HarnessActiveModelView | null) => {
    selectedOption.current = receipt ? optionFromActive(receipt) : null;
    acceptedModel.current = selectedOption.current?.id ?? "";
    acceptedEffort.current = selectedEffortForModel(
      selectedOption.current, receipt?.reasoningEffort ?? receipt?.defaultReasoningEffort,
    );
    updateOptions();
  };

  const reload = async () => {
    const version = ++readVersion.current;
    let reported = false;
    const valid = () => mounted.current && version === readVersion.current && !draining.current;
    const failed = (source: string, error: unknown) => {
      if (!valid()) return;
      console.error(`load composer ${source} failed:`, error);
      if (!reported) message.error(t("composer.modelLoadFailed"));
      reported = true;
    };
    await Promise.all([
      getSettings().then(result => {
        if (!valid()) return;
        current.current = result;
        publish();
      }).catch(error => failed("settings", error)),
      getHarnessModelSelection().then(result => {
        if (!valid()) return;
        acceptSelection(result);
        publish();
      }).catch(error => failed("selection", error)),
      listActiveHarnessModels().then(result => {
        if (!valid()) return;
        catalog.current = result.map(optionFromActive);
        updateOptions();
        publish();
      }).catch(error => failed("catalog", error)),
    ]);
  };

  useEffect(() => {
    mounted.current = true;
    void reload();
    const changed = (event: Event) => {
      if (draining.current) return;
      const reason = (event as CustomEvent<{ reason?: string }>).detail?.reason;
      if (reason && !["api_key", "models", "chat_model", "reasoning_effort", "model_capabilities", "slash_settings", "other"].includes(reason)) return;
      void reload();
    };
    window.addEventListener(SETTINGS_CHANGED_EVENT, changed);
    return () => {
      mounted.current = false;
      ++readVersion.current;
      window.removeEventListener(SETTINGS_CHANGED_EVENT, changed);
    };
  }, []);

  const drain = async () => {
    if (draining.current) return;
    draining.current = true;
    publish();
    try {
      while (pending.current.model || pending.current.effort) {
        const model = pending.current.model;
        const effort = pending.current.effort;
        try {
          if (model) {
            const option = optionsRef.current.find((candidate) => candidate.id === model.value);
            if (!option) throw new Error("selected model is not in the available catalog");
            const previous = optionsRef.current.find((candidate) => candidate.id === acceptedModel.current);
            const receipt = await selectHarnessModel(option.providerId, option.modelName, previous?.providerId !== option.providerId);
            acceptSelection(receipt);
            if (pending.current.model?.revision === model.revision && mounted.current) {
              message.success(t("composer.modelSwitched", { model: option?.label ?? model.value }));
            }
          } else if (effort) {
            const option = optionsRef.current.find(candidate => candidate.id === effort.model);
            if (!option || acceptedModel.current !== effort.model) throw new Error("model selection changed before reasoning selection");
            if (canChooseEffort(option, effort.value) && effort.value !== acceptedEffort.current) {
              const receipt = await selectHarnessModel(option.providerId, option.modelName, false, backendEffort(effort.value));
              acceptSelection(receipt);
            }
          }
        } catch (error) {
          console.error(model ? "set_harness_model failed:" : "set_reasoning_effort failed:", error);
          if (model && model.revision === pending.current.model?.revision) {
            // The queued effort belongs to the rejected route, never to the previous model.
            delete pending.current.effort;
            if (mounted.current) setModelSwitchFailed(true);
          }
          if (mounted.current) message.error(t(model ? "composer.modelSwitchFailed" : "composer.thinkingSwitchFailed"));
        }
        if (model) {
          if (pending.current.model?.revision === model.revision) delete pending.current.model;
        } else if (effort && pending.current.effort?.revision === effort.revision) {
          delete pending.current.effort;
        }
        publish();
      }
    } finally {
      draining.current = false;
      publish();
      if (mounted.current) void reload();
    }
  };

  const chooseModel = (value: string) => {
    setModelSwitchFailed(false);
    if (!optionsRef.current.some(option => option.id === value && option.hasApiKey !== false)
      || value === (pending.current.model?.value ?? acceptedModel.current)) return;
    pending.current.model = { value, revision: ++revision.current };
    delete pending.current.effort;
    ++readVersion.current;
    publish();
    void drain();
  };

  const chooseThinking = (value: ThinkingSelection | "none") => {
    const level = value === "none" ? "off" : value;
    const model = pending.current.model?.value ?? acceptedModel.current;
    const option = optionsRef.current.find(candidate => candidate.id === model);
    if (!model || !option || !canChooseEffort(option, level) || level === displayedEffort()) return;
    pending.current.effort = { value: level, model, revision: ++revision.current };
    ++readVersion.current;
    publish();
    void drain();
  };

  const models = useMemo(() => state.options.map((option) => option.modelName), [state.options]);

  return {
    models,
    modelOptions: state.options,
    activeModelOptions: state.activeOptions,
    selectedModel: state.model,
    selectedThinking: state.effort,
    switching: state.saving,
    modelSwitch: state.modelSwitch,
    modelSwitchFailed,
    chooseModel,
    chooseThinking,
  };
}
