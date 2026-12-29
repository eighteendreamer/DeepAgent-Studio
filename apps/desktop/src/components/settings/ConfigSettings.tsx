import { ChevronDown, ExternalLink, Eye, EyeOff, Info, Settings2 } from "lucide-react";
import { ReorderableList } from "../arc/reorderable-list/reorderable-list";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "../shadcn/popover";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "../shadcn/tooltip";
import { WorkspaceToolsSettings } from "./WorkspaceToolsSettings";
import { useContext, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getSettings,
  listActiveHarnessModels,
  setSandboxMode,
  type SandboxMode,
  getToolSearchMode,
  setToolSearchMode,
  type ToolSearchMode,
  getToolSearchThreshold,
  setToolSearchThreshold,
  getAnySearchApiKeyInfo,
  setAnySearchApiKey,
  clearAnySearchApiKey,
  testWebSearchEngine,
  openExternalUrl,
  getSkillCatalogEnabled,
  setSkillCatalogEnabled,
  getSkillCatalogCharBudget,
  setSkillCatalogCharBudget,
  getSkillInstallAiReviewEnabled,
  setSkillInstallAiReviewEnabled,
  getSkillInstallAiReviewModel,
  setSkillInstallAiReviewModel,
} from "../../api";
import type { WebSearchSettings, WebSearchEngineId } from "../../types";
import { message } from "../message";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Button } from "../shadcn/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "../shadcn/base-dropdown-menu";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { HoverInfo } from "../ui/HoverInfo";
import { useWebSearchSettings } from "./useWebSearchSettings";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../shadcn/select";

// Sentinel "default model" option for the AI review model dropdown. Maps to
// `null` on the backend (R10.4: "default = follow chat model").
const SKILL_REVIEW_MODEL_DEFAULT = "__default__";
// Hard cap on the catalog reminder character budget input (R10.2 / task 21).
const SKILL_CATALOG_BUDGET_MAX = 32000;
const SEARCH_ENGINE_LABELS = { deepseek: "DeepSeek Search", anysearch: "AnySearch", searxng: "SearXNG", duckduckgo: "DuckDuckGo" };

function ComplexDropdown({ label, options, selectedTitle, onChange }: {
  label: string;
  options: { title: string; description: string; displayTitle: string }[];
  selectedTitle: string;
  onChange: (title: string) => void;
}) {
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger aria-label={label}
        render={<Button variant="outline" className="h-10 w-[220px] max-w-full justify-between rounded-xl" />}>
        <span className="truncate">{selectedTitle}</span>
        <ChevronDown size={16} aria-hidden />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-[300px] max-w-[var(--available-width)]">
        <DropdownMenuRadioGroup value={selectedTitle} onValueChange={onChange}>
          {options.map(({ title, displayTitle, description }) => (
            <DropdownMenuRadioItem key={title} value={displayTitle} label={displayTitle}>
              <span className="min-w-0">
                <span className="block text-sm font-medium">{displayTitle}</span>
                <span className="block text-xs text-text-secondary">{description}</span>
              </span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function SkillReviewModelMenu({ value, models, disabled, onChange }: {
  value: string | null;
  models: string[];
  disabled: boolean;
  onChange: (model: string | null) => void;
}) {
  const visible = useContext(SurfaceVisibility);
  const [open, setOpen] = useState(false);
  const canOpen = visible && !disabled;
  useEffect(() => { if (!canOpen) setOpen(false); }, [canOpen]);

  const { t } = useTranslation();
  const defaultLabel = t("advancedConfig.defaultModel");
  const options = [
    { value: SKILL_REVIEW_MODEL_DEFAULT, label: defaultLabel, description: t("advancedConfig.defaultHint") },
    ...models.map(model => ({ value: model, label: model, description: t("advancedConfig.fixed", { model }) })),
  ];

  return (
    <DropdownMenu open={open && canOpen} onOpenChange={setOpen} modal={false}>
      <DropdownMenuTrigger disabled={disabled} aria-label={t("advancedConfig.modelName", { model: value ?? defaultLabel })}
        render={<Button variant="ghost" size="sm" className="w-[220px] justify-between bg-black/5" />}>
        <span className="truncate text-text-base">{value ?? defaultLabel}</span>
        <ChevronDown aria-hidden="true" className="size-3 shrink-0" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="max-h-[min(300px,var(--available-height))] w-[300px] max-w-[var(--available-width)] overscroll-contain">
        <DropdownMenuRadioGroup value={value ?? SKILL_REVIEW_MODEL_DEFAULT} onValueChange={(next: string) => {
          onChange(next === SKILL_REVIEW_MODEL_DEFAULT ? null : next);
        }}>
          {options.map(option => (
            <DropdownMenuRadioItem key={option.value} value={option.value} label={option.label}>
              <span className="min-w-0">
                <span className="block truncate text-[13px] font-medium">{option.label}</span>
                <span className="block truncate text-text-secondary">{option.description}</span>
              </span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function ConfigSettings({ onOpenResources }: { onOpenResources?: () => void } = {}) {
  const { t, i18n } = useTranslation();
  const [approvalStrategy, setApprovalStrategy] = useState("onDemand");
  const [sandboxSetting, setSandboxSetting] = useState<SandboxMode>("workspace_write");
  // Tool-search lazy loading (tool-search spec).
  const [toolSearchModeState, setToolSearchModeState] = useState<ToolSearchMode>("disabled");
  const [toolSearchThresholdState, setToolSearchThresholdState] = useState<number>(8000);
  const [thresholdInput, setThresholdInput] = useState<string>("8000");
  const searchEditor = useWebSearchSettings((error) => {
    const detail = error instanceof Error ? error.message : String(error);
    message.error(`${t("settings.config.webSearch.saveFailed")}：${detail}`);
  });
  const webSearchSettings = searchEditor.settings;
  const visible = useContext(SurfaceVisibility);
  const [configuring, setConfiguring] = useState<WebSearchEngineId | null>(null);
  const configButton = useRef<HTMLButtonElement>(null);
  const searxngButton = useRef<HTMLButtonElement>(null);
  const anysearchButton = useRef<HTMLButtonElement>(null);
  useEffect(() => { if (!visible) setConfiguring(null); }, [visible]);
  const [anysearchApiKeyConfigured, setAnysearchApiKeyConfigured] = useState<boolean>(false);
  const [keyVisible, setKeyVisible] = useState(false);
  useEffect(() => { if (configuring !== "anysearch") setKeyVisible(false); }, [configuring]);
  const [anysearchKeyInput, setAnysearchKeyInput] = useState<string>("");
  const anysearchKeySave = useRef<{ key: string; promise: Promise<boolean> } | null>(null);
  const [testingWebSearchEngine, setTestingWebSearchEngine] = useState<WebSearchEngineId | null>(null);
  const webSearchTestInFlight = useRef(false);

  // Skill marketplace settings (R10.1-R10.5 / task 21).
  const [availableModels, setAvailableModels] = useState<string[]>([]);
  const [skillCatalogEnabled, setSkillCatalogEnabledState] = useState<boolean>(true);
  const [skillCatalogBudget, setSkillCatalogBudgetState] = useState<number>(8000);
  const [skillCatalogBudgetInput, setSkillCatalogBudgetInput] = useState<string>("8000");
  const [skillReviewEnabled, setSkillReviewEnabledState] = useState<boolean>(true);
  const [skillReviewModel, setSkillReviewModelState] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    getSettings()
      .then((settings) => {
        if (cancelled) return;
        if (settings?.sandbox_mode) {
          setSandboxSetting(settings.sandbox_mode);
        }
      })
      .catch((e) => console.error("get_settings failed:", e));
    listActiveHarnessModels().then(models => {
      if (!cancelled) setAvailableModels(models.map(model => `${model.providerId}/${model.modelName}`));
    }).catch(error => console.error("active model list failed:", error));
    // Tool-search initial state (separate Tauri commands).
    getToolSearchMode()
      .then((m) => {
        if (!cancelled) setToolSearchModeState(m);
      })
      .catch((e) => console.error("get_tool_search_mode failed:", e));
    getToolSearchThreshold()
      .then((v) => {
        if (!cancelled) {
          setToolSearchThresholdState(v);
          setThresholdInput(String(v));
        }
      })
      .catch((e) => console.error("get_tool_search_threshold failed:", e));
    getAnySearchApiKeyInfo()
      .then((v) => {
        if (!cancelled) setAnysearchApiKeyConfigured(v.has_user_key);
      })
      .catch((e) => console.error("get_anysearch_api_key failed:", e));
    // Skill marketplace settings (R10).
    getSkillCatalogEnabled()
      .then((v) => {
        if (!cancelled) setSkillCatalogEnabledState(v);
      })
      .catch((e) => console.error("get_skill_catalog_enabled failed:", e));
    getSkillCatalogCharBudget()
      .then((v) => {
        if (!cancelled) {
          setSkillCatalogBudgetState(v);
          setSkillCatalogBudgetInput(String(v));
        }
      })
      .catch((e) => console.error("get_skill_catalog_char_budget failed:", e));
    getSkillInstallAiReviewEnabled()
      .then((v) => {
        if (!cancelled) setSkillReviewEnabledState(v);
      })
      .catch((e) => console.error("get_skill_install_ai_review_enabled failed:", e));
    getSkillInstallAiReviewModel()
      .then((v) => {
        if (!cancelled) setSkillReviewModelState(v);
      })
      .catch((e) => console.error("get_skill_install_ai_review_model failed:", e));
    return () => {
      cancelled = true;
    };
  }, []);

  const approvalOptions = [
    { title: "untrusted", description: t("settings.config.untrustedDesc"), displayTitle: t("settings.config.untrusted") },
    { title: "onFailure", description: t("settings.config.onFailureDesc"), displayTitle: t("settings.config.onFailure") },
    { title: "onDemand", description: t("settings.config.onDemandDesc"), displayTitle: t("settings.config.onDemand") },
    { title: "never", description: t("settings.config.neverDesc"), displayTitle: t("settings.config.never") }
  ];

  const sandboxOptions = [
    { title: "read_only", description: t("settings.config.readOnlyDesc"), displayTitle: t("settings.config.readOnly") },
    { title: "workspace_write", description: t("settings.config.workspaceWriteDesc"), displayTitle: t("settings.config.workspaceWrite") },
    { title: "full_access", description: t("settings.config.fullAccessDesc"), displayTitle: t("settings.config.fullAccess") }
  ];

  const toolSearchOptions = [
    {
      title: "disabled",
      description: t("advancedConfig.allTools"),
      displayTitle: t("advancedConfig.disabled"),
    },
    {
      title: "enabled",
      description: t("advancedConfig.searchTools"),
      displayTitle: t("advancedConfig.enabled"),
    },
    {
      title: "auto",
      description: t("advancedConfig.autoTools"),
      displayTitle: t("advancedConfig.auto"),
    },
  ];

  const reorderSearchEngines = (
    sourceId: WebSearchSettings["engines"][number]["id"],
    targetId: WebSearchSettings["engines"][number]["id"],
  ) => {
    if (sourceId === targetId) return;
    searchEditor.update((current) => {
      const engines = [...current.engines];
      const sourceIndex = engines.findIndex((engine) => engine.id === sourceId);
      const targetIndex = engines.findIndex((engine) => engine.id === targetId);
      if (sourceIndex < 0 || targetIndex < 0) return current;
      const [source] = engines.splice(sourceIndex, 1);
      engines.splice(targetIndex, 0, source);
      return { ...current, engines };
    });
  };

  const persistAnySearchApiKey = async (nextKey: string): Promise<boolean> => {
    const trimmed = nextKey.trim();
    if (!trimmed) return false;
    const pending = anysearchKeySave.current;
    if (pending) {
      // Clicking test blurs the input first; both actions share that save.
      if (pending.key === trimmed) return pending.promise;
      await pending.promise;
      return persistAnySearchApiKey(trimmed);
    }
    const promise = (async () => {
      try {
        await setAnySearchApiKey(trimmed);
        setAnysearchApiKeyConfigured(true);
        setAnysearchKeyInput((current) => current.trim() === trimmed ? "" : current);
        await searchEditor.refresh();
        return true;
      } catch {
        message.error(t("advancedConfig.saveKey"));
        return false;
      } finally {
        anysearchKeySave.current = null;
      }
    })();
    anysearchKeySave.current = { key: trimmed, promise };
    return promise;
  };

  const runWebSearchEngineTest = async (engineId: WebSearchEngineId) => {
    if (webSearchTestInFlight.current) return;
    webSearchTestInFlight.current = true;
    setTestingWebSearchEngine(engineId);
    try {
      if (!await searchEditor.flush()) return;
      const snapshot = searchEditor.getCommittedSettings();
      const engine = snapshot?.engines.find((item) => item.id === engineId);
      if (!engine?.enabled) throw new Error(t("advancedConfig.enableFirst", { engine: SEARCH_ENGINE_LABELS[engineId] }));
      const savingKey = engineId === "anysearch" && !!anysearchKeyInput.trim();
      if (savingKey && !await persistAnySearchApiKey(anysearchKeyInput)) return;
      if (!savingKey && snapshot?.engine_statuses.find((item) => item.id === engineId)?.state !== "ready") {
        throw new Error(t(`advancedConfig.${engineId}`));
      }
      const result = await testWebSearchEngine(engineId);
      if (result.ok) {
        message.success(t("advancedConfig.passed", { engine: SEARCH_ENGINE_LABELS[engineId], total: result.count ?? 0 }));
      } else {
        message.error(result.error || t("advancedConfig.failed", { engine: SEARCH_ENGINE_LABELS[engineId] }));
      }
    } catch (error) {
      const text = error instanceof Error ? error.message : String(error);
      message.error(text || t("advancedConfig.failed", { engine: SEARCH_ENGINE_LABELS[engineId] }));
    } finally {
      await searchEditor.refresh();
      webSearchTestInFlight.current = false;
      setTestingWebSearchEngine(null);
    }
  };

  const clearAnySearchApiKeyLocal = async () => {
    try {
      await anysearchKeySave.current?.promise;
      await clearAnySearchApiKey();
      setAnysearchApiKeyConfigured(false);
      setAnysearchKeyInput("");
      await searchEditor.refresh();
    } catch (e) {
      message.error(t("advancedConfig.clearKey"));
      console.error("clear_anysearch_api_key failed:", e);
    }
  };

  return (
    <>
      <header className="preference-heading-row mb-5">
        <h1 className="mr-auto">{t("settings.config.title")}</h1>
        <Popover>
          <PopoverTrigger ref={configButton} render={<Button variant="ghost" size="sm" />}>
            {t("settings.config.openConfig")} <ChevronDown size={16} aria-hidden />
          </PopoverTrigger>
          <PopoverContent liquidFrom={configButton} align="end" className="w-[320px] max-w-[var(--available-width)] p-4">
            <PopoverTitle>{t("settings.config.userConfig")}</PopoverTitle>
            <dl className="mt-3 space-y-2 text-sm">
              {[
                [t("settings.config.approvalStrategy"), approvalOptions.find(o => o.title === approvalStrategy)?.displayTitle],
                [t("settings.config.sandboxSettings"), sandboxOptions.find(o => o.title === sandboxSetting)?.displayTitle],
                [t("advancedConfig.toolMode"), toolSearchOptions.find(o => o.title === toolSearchModeState)?.displayTitle],
              ].map(([name, value]) => (
                <div className="flex justify-between gap-3" key={name}>
                  <dt className="text-text-secondary">{name}</dt><dd>{value}</dd>
                </div>
              ))}
            </dl>
          </PopoverContent>
        </Popover>
      </header>

      <div className="mb-5">
        <h2 className="preference-heading mb-3">{t("settings.config.customSettings")}</h2>
        <div className="preference-card">
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.approvalStrategy")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.approvalDesc")}</div>
            </div>
            <ComplexDropdown label={t("settings.config.approvalStrategy")} options={approvalOptions} selectedTitle={approvalOptions.find(o => o.title === approvalStrategy)?.displayTitle || ""} onChange={(t) => {
              const opt = approvalOptions.find(o => o.displayTitle === t);
              if (opt) setApprovalStrategy(opt.title);
            }} />
          </div>
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.sandboxSettings")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.sandboxDesc")}</div>
            </div>
            <ComplexDropdown label={t("settings.config.sandboxSettings")} options={sandboxOptions} selectedTitle={sandboxOptions.find(o => o.title === sandboxSetting)?.displayTitle || ""} onChange={async (title) => {
              const opt = sandboxOptions.find(o => o.displayTitle === title);
              if (!opt) return;
              const next = opt.title as SandboxMode;
              const previous = sandboxSetting;
              setSandboxSetting(next);
              try {
                const view = await setSandboxMode(next);
                setSandboxSetting(view.sandbox_mode);
              } catch (e) {
                setSandboxSetting(previous);
                message.error(t("advancedConfig.sandboxFailed"));
                console.error("set_sandbox_mode failed:", e);
              }
            }} />
          </div>
        </div>
      </div>

      {/* Section: 工具懒加载（tool-search） */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">{t("advancedConfig.toolTitle")}</h2>
        <div className="text-[13px] leading-[18px] text-text-secondary mb-2.5">
          {t("advancedConfig.toolHint", { tool: "tool_search" })}
        </div>
        <div className="preference-card">
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.toolMode")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.modeHelp")}
              </div>
            </div>
            <ComplexDropdown label={t("advancedConfig.toolMode")}
              options={toolSearchOptions}
              selectedTitle={
                toolSearchOptions.find((o) => o.title === toolSearchModeState)
                  ?.displayTitle ?? t("advancedConfig.disabled")
              }
              onChange={async (display) => {
                const opt = toolSearchOptions.find((o) => o.displayTitle === display);
                if (!opt) return;
                const next = opt.title as ToolSearchMode;
                const previous = toolSearchModeState;
                setToolSearchModeState(next);
                try {
                  const persisted = await setToolSearchMode(next);
                  setToolSearchModeState(persisted);
                } catch (e) {
                  setToolSearchModeState(previous);
                  message.error(t("advancedConfig.modeFailed"));
                  console.error("set_tool_search_mode failed:", e);
                }
              }}
            />
          </div>
          <div
            className={`flex flex-wrap items-center justify-between gap-3 py-3.5 ${
              toolSearchModeState === "auto" ? "" : "opacity-50 pointer-events-none"
            }`}
          >
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">
                {t("advancedConfig.threshold")}
              </div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.thresholdHint")}
              </div>
            </div>
            <div className="flex items-center gap-2">
              <input
                type="number"
                min={1}
                step={1000}
                disabled={toolSearchModeState !== "auto"}
                value={thresholdInput}
                onChange={(e) => setThresholdInput(e.target.value)}
                onBlur={async () => {
                  const trimmed = thresholdInput.trim();
                  const previous = toolSearchThresholdState;
                  const value = trimmed === "" ? null : Number.parseInt(trimmed, 10);
                  if (value !== null && (Number.isNaN(value) || value < 1)) {
                    setThresholdInput(String(previous));
                    message.error(t("advancedConfig.positive"));
                    return;
                  }
                  try {
                    const persisted = await setToolSearchThreshold(value);
                    setToolSearchThresholdState(persisted);
                    setThresholdInput(String(persisted));
                  } catch (e) {
                    setThresholdInput(String(previous));
                    message.error(t("advancedConfig.thresholdFailed"));
                    console.error("set_tool_search_threshold failed:", e);
                  }
                }}
                className="w-[110px] px-2 py-1 text-[13px] font-mono border border-border-theme rounded-[12px] bg-elevated-bg focus:outline-none focus:border-text-secondary disabled:bg-hover-bg"
              />
              <span className="text-[12px] text-text-secondary">{t("advancedConfig.chars")}</span>
            </div>
          </div>
        </div>
      </div>

      {/* Section: unified direct web_search engines */}
      {webSearchSettings ? (
      <div className="mb-12 max-w-[700px]">
        <div className="mb-2 flex flex-wrap items-center gap-3">
          <HoverInfo content={t("advancedConfig.searchHint")}>
            <h2 className="preference-heading">{t("settings.config.webSearch.title")}</h2>
          </HoverInfo>
          <div className="ml-auto flex flex-wrap items-center gap-4 text-[12px] text-text-secondary">
            <div className="flex items-center gap-2">
              <Label id="web-search-strategy-label">{t("advancedConfig.strategy")}</Label>
              <Select value={webSearchSettings.strategy} onValueChange={(value) => searchEditor.update((current) => ({ ...current, strategy: value as WebSearchSettings["strategy"] }))}>
                <SelectTrigger aria-labelledby="web-search-strategy-label" className="h-10 w-auto"><SelectValue placeholder={webSearchSettings.strategy === "verify" ? t("advancedConfig.verify") : t("advancedConfig.fallback")} /></SelectTrigger>
                <SelectContent><SelectItem value="fallback">{t("advancedConfig.fallback")}</SelectItem><SelectItem value="verify">{t("advancedConfig.verify")}</SelectItem></SelectContent>
              </Select>
            </div>
            <div className="flex items-center gap-2">
              <Label id="web-search-ranking-label">{t("advancedConfig.ranking")}</Label>
              <Select value={webSearchSettings.ranking.profile} onValueChange={(value) => searchEditor.update((current) => ({ ...current, ranking: { ...current.ranking, profile: value as WebSearchSettings["ranking"]["profile"] } }))}>
                <SelectTrigger aria-labelledby="web-search-ranking-label" className="h-10 w-auto"><SelectValue placeholder={webSearchSettings.ranking.profile === "timely" ? t("advancedConfig.timely") : t("advancedConfig.balanced")} /></SelectTrigger>
                <SelectContent><SelectItem value="balanced">{t("advancedConfig.balanced")}</SelectItem><SelectItem value="timely">{t("advancedConfig.timely")}</SelectItem></SelectContent>
              </Select>
            </div>
          </div>
        </div>
        <p id="web-search-reorder-help" className="sr-only">{t("advancedConfig.orderHint")}</p>
        <div data-web-search-engines>
          {/* Retain the editor, but don't let Motion measure hidden rows as zero-size drag slots. */}
          {visible && <ReorderableList label="web_search" helpId="web-search-reorder-help"
            values={webSearchSettings.engines.map(engine => engine.id)}
            rowAttributes={id => ({ "data-search-engine": id })}
            handleLabel={id => t("advancedConfig.drag", { engine: SEARCH_ENGINE_LABELS[id] })}
            onMove={reorderSearchEngines}>
          {webSearchSettings.engines.map(engine => {
            const trigger = engine.id === "searxng" ? searxngButton : anysearchButton;
            const engineStatus = webSearchSettings.engine_statuses?.find((item) => item.id === engine.id);
            const status = engineStatus?.state;
            const label = SEARCH_ENGINE_LABELS[engine.id];
            const testResult = engineStatus?.last_test;
            const testing = testingWebSearchEngine === engine.id;
            const statusLabel = !engine.enabled ? t("advancedConfig.off") : testing ? t("advancedConfig.testing")
              : status !== "ready" ? t("advancedConfig.setup") : testResult ? testResult.ok ? t("advancedConfig.ok") : t("advancedConfig.bad")
              : t("advancedConfig.untested");
            const statusColor = !engine.enabled ? "bg-gray-400" : testing ? "bg-blue-500 animate-pulse"
              : status !== "ready" ? "bg-amber-500" : testResult ? testResult.ok ? "bg-green-500" : "bg-red-500"
              : "bg-slate-400";
            return (
              <div key={engine.id} className="flex min-w-0 flex-1 items-center justify-between gap-1">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span className="truncate text-sm font-medium text-text-base">{label}</span>
                      <span data-search-status={engine.id} className={`size-1.5 shrink-0 rounded-full ${statusColor}`} aria-label={t("advancedConfig.status", { engine: label })} aria-hidden="false" />
                      <HoverInfo content={<div className="max-w-64 space-y-1 text-xs"><p className="font-medium">{statusLabel}</p>{testResult && <p>{t("advancedConfig.tested", { time: new Date(testResult.tested_at_ms).toLocaleString(i18n.language) })}</p>}<p>{t(`advancedConfig.${engine.id}`)}</p></div>}>
                        <Button variant="ghost" size="icon" aria-label={t("advancedConfig.info", { engine: label })}>
                          <Info size={16} className="text-text-secondary" aria-hidden="true" />
                        </Button>
                      </HoverInfo>
                    </div>
                  <div className="flex shrink-0 items-center gap-2 sm:gap-3">
                    {(engine.id === "anysearch" || engine.id === "searxng") && (
                      <Popover open={visible && configuring === engine.id}
                        onOpenChange={open => setConfiguring(current => open ? engine.id : current === engine.id ? null : current)}>
                        <TooltipProvider>
                          <Tooltip>
                            <TooltipTrigger render={<PopoverTrigger ref={trigger} render={<Button variant="ghost" size="icon" />} />}
                              aria-label={t("advancedConfig.configure", { engine: label })}>
                              <Settings2 size={16} aria-hidden="true"/>
                            </TooltipTrigger>
                            {configuring !== engine.id && <TooltipContent>{t("advancedConfig.configure", { engine: label })}</TooltipContent>}
                          </Tooltip>
                        </TooltipProvider>
                        <PopoverContent liquidFrom={trigger} align="end" className="flex w-[400px] max-w-[calc(100vw-2rem)] items-center gap-2 rounded-[16px] p-2.5 pl-3">
                          <PopoverTitle className="sr-only">{label}</PopoverTitle>
                          {engine.id === "searxng" ? <>
                            <Label htmlFor="searxng-instance-url" className="shrink-0">{t("advancedConfig.url")}</Label>
                            <Input id="searxng-instance-url" type="url" aria-label={t("advancedConfig.engineUrl", { engine: label })}
                              value={engine.base_url ?? ""} placeholder="https://search.example.com" className="h-9 min-w-0 flex-1 font-mono text-xs"
                              onChange={event => {
                                const base_url = event.target.value.trim() || null;
                                searchEditor.update(current => ({ ...current, engines: current.engines.map(item => item.id === engine.id ? { ...item, base_url } : item) }));
                              }}/>
                          </> : <>
                            <Label htmlFor="anysearch-api-key" className="shrink-0">API Key</Label>
                            <div className="relative min-w-0 flex-1" onBlur={event => {
                              if (event.currentTarget.contains(event.relatedTarget)) return;
                              setKeyVisible(false);
                              void persistAnySearchApiKey(anysearchKeyInput);
                            }}>
                              <Input id="anysearch-api-key" type={keyVisible ? "text" : "password"} autoComplete="off" spellCheck={false}
                                aria-label="AnySearch API Key" value={anysearchKeyInput}
                                placeholder={anysearchApiKeyConfigured ? t("advancedConfig.savedKey") : t("advancedConfig.inputKey")}
                                onChange={event => setAnysearchKeyInput(event.target.value)} className="h-10 w-full min-w-0 bg-ui-tint pr-10 text-sm shadow-none" />
                              <Button variant="ghost" size="icon" aria-label={t(keyVisible ? "onboarding.hideKey" : "onboarding.showKey")}
                                className="absolute right-1 top-1 size-8 text-text-secondary"
                                onMouseDown={event => event.preventDefault()} disabled={!anysearchKeyInput}
                                onClick={() => setKeyVisible(value => !value)}>
                                {keyVisible ? <EyeOff size={16} /> : <Eye size={16} />}
                              </Button>
                            </div>
                            <Button variant="ghost" size="sm" className="h-9 px-2" onClick={clearAnySearchApiKeyLocal} disabled={!anysearchApiKeyConfigured}>{t("advancedConfig.clear")}</Button>
                            <HoverInfo content={t("advancedConfig.visitAny")}>
                              <Button variant="ghost" size="icon" aria-label={t("advancedConfig.visitAny")}
                                onClick={() => void openExternalUrl("https://www.anysearch.com/").catch((error: unknown) => message.error(t("advancedConfig.openFailed", { error: String(error) })))}>
                                <ExternalLink size={16} strokeWidth={1.8} aria-hidden="true" />
                              </Button>
                            </HoverInfo>
                          </>}
                        </PopoverContent>
                      </Popover>
                    )}
                    <HoverInfo content={t("advancedConfig.testHint")}>
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={testingWebSearchEngine !== null}
                        onClick={() => void runWebSearchEngineTest(engine.id)}
                        className="h-8 rounded-[10px] px-2 text-[13px] disabled:cursor-not-allowed"
                      >{testingWebSearchEngine === engine.id ? t("advancedConfig.busy") : t("advancedConfig.test")}</Button>
                    </HoverInfo>
                    <ToggleSwitch
                      checked={engine.enabled}
                      aria-label={t("advancedConfig.toggle", { engine: label })}
                      onChange={() => searchEditor.update((current) => ({ ...current, engines: current.engines.map((item) => item.id === engine.id ? { ...item, enabled: !item.enabled } : item) }))}
                    />
                  </div>
              </div>
            );
          })}
          </ReorderableList>}
        </div>
        <p className="mt-2 text-[12px] text-text-secondary">{t("advancedConfig.verifyHint")}</p>
      </div>
      ) : <div className="mb-12" role="status">{searchEditor.loadFailed ? t("advancedConfig.loadError") : t("advancedConfig.loading")}{searchEditor.loadFailed && <Button variant="outline" size="sm" onClick={() => void searchEditor.refresh()}>{t("advancedConfig.retry")}</Button>}</div>}

      {/* Section: 技能 (skill marketplace) */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">{t("advancedConfig.skills")}</h2>
        <div className="text-[13px] leading-[18px] text-text-secondary mb-2.5">
          {t("advancedConfig.skillHint")}
        </div>
        <div className="preference-card">
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.catalog")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.catalogHint", { tag: "<available-skills>" })}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("advancedConfig.catalog")}
              checked={skillCatalogEnabled}
              onChange={async () => {
                const next = !skillCatalogEnabled;
                const previous = skillCatalogEnabled;
                setSkillCatalogEnabledState(next);
                try {
                  const persisted = await setSkillCatalogEnabled(next);
                  setSkillCatalogEnabledState(persisted);
                } catch (e) {
                  setSkillCatalogEnabledState(previous);
                  message.error(t("advancedConfig.catalogFailed"));
                  console.error("set_skill_catalog_enabled failed:", e);
                }
              }}
            />
          </div>
          <div
            className={`flex flex-wrap items-center justify-between gap-3 py-3.5 ${
              skillCatalogEnabled ? "" : "opacity-50 pointer-events-none"
            }`}
          >
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.budget")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.budgetHint", { max: SKILL_CATALOG_BUDGET_MAX })}
              </div>
            </div>
            <div className="flex items-center gap-2">
              <input
                type="number"
                min={0}
                max={SKILL_CATALOG_BUDGET_MAX}
                step={500}
                disabled={!skillCatalogEnabled}
                value={skillCatalogBudgetInput}
                onChange={(e) => setSkillCatalogBudgetInput(e.target.value)}
                onBlur={async () => {
                  const trimmed = skillCatalogBudgetInput.trim();
                  const previous = skillCatalogBudget;
                  if (trimmed === "") {
                    setSkillCatalogBudgetInput(String(previous));
                    return;
                  }
                  const parsed = Number.parseInt(trimmed, 10);
                  if (Number.isNaN(parsed) || parsed < 0 || parsed > SKILL_CATALOG_BUDGET_MAX) {
                    setSkillCatalogBudgetInput(String(previous));
                    message.error(t("advancedConfig.invalidBudget", { max: SKILL_CATALOG_BUDGET_MAX }));
                    return;
                  }
                  try {
                    const persisted = await setSkillCatalogCharBudget(parsed);
                    setSkillCatalogBudgetState(persisted);
                    setSkillCatalogBudgetInput(String(persisted));
                  } catch (e) {
                    setSkillCatalogBudgetInput(String(previous));
                    message.error(t("advancedConfig.budgetFailed"));
                    console.error("set_skill_catalog_char_budget failed:", e);
                  }
                }}
                className="w-[110px] px-2 py-1 text-[13px] font-mono border border-border-theme rounded-[12px] bg-elevated-bg focus:outline-none focus:border-text-secondary disabled:bg-hover-bg"
              />
              <span className="text-[12px] text-text-secondary">{t("advancedConfig.chars")}</span>
            </div>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.review")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.reviewHint")}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("advancedConfig.review")}
              checked={skillReviewEnabled}
              onChange={async () => {
                const next = !skillReviewEnabled;
                const previous = skillReviewEnabled;
                setSkillReviewEnabledState(next);
                try {
                  const persisted = await setSkillInstallAiReviewEnabled(next);
                  setSkillReviewEnabledState(persisted);
                } catch (e) {
                  setSkillReviewEnabledState(previous);
                  message.error(t("advancedConfig.reviewFailed"));
                  console.error("set_skill_install_ai_review_enabled failed:", e);
                }
              }}
            />
          </div>
          <div
            className={`flex flex-wrap items-center justify-between gap-3 py-3.5 ${
              skillReviewEnabled ? "" : "opacity-50 pointer-events-none"
            }`}
          >
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.reviewModel")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.reviewModelHint")}
              </div>
            </div>
            <SkillReviewModelMenu
              value={skillReviewModel}
              models={availableModels}
              disabled={!skillReviewEnabled}
              onChange={async (next) => {
                const previous = skillReviewModel;
                setSkillReviewModelState(next);
                try {
                  const persisted = await setSkillInstallAiReviewModel(next);
                  setSkillReviewModelState(persisted);
                } catch (e) {
                  setSkillReviewModelState(previous);
                  message.error(t("advancedConfig.modelFailed"));
                  console.error("set_skill_install_ai_review_model failed:", e);
                }
              }}
            />
          </div>
        </div>
      </div>

      <WorkspaceToolsSettings onOpenResources={onOpenResources} />
    </>
  );
}
