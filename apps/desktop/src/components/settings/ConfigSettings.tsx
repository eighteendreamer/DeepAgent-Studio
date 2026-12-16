import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { ChevronDown, ExternalLink, GripVertical, Info } from "lucide-react";
import { getVersion } from "@tauri-apps/api/app";
import { useContext, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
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
import packageJson from "../../../package.json";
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
import { ToggleSwitch as SearchEngineSwitch } from "../ui/ToggleSwitch";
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

function ToggleSwitch({ checked, onChange }: { checked: boolean; onChange: () => void }) {
  return (
    <div 
      className={`w-9 h-5 rounded-full relative cursor-pointer transition-colors ${checked ? 'bg-blue-500' : 'bg-gray-300'}`}
      onClick={onChange}
    >
      <div className={`w-3.5 h-3.5 rounded-full bg-white absolute top-[3px] transition-transform ${checked ? 'translate-x-[20px]' : 'translate-x-[3px]'}`} />
    </div>
  );
}

interface DropdownOption {
  title: string;
  description: string;
}

function ComplexDropdown({ 
  options, 
  selectedTitle, 
  onChange 
}: { 
  options: DropdownOption[], 
  selectedTitle: string, 
  onChange: (title: string) => void 
}) {
  const [isOpen, setIsOpen] = useState(false);

  return (
    <div className="relative">
      <div 
        className="flex items-center bg-black/5 hover:bg-black/5 rounded-lg px-3 py-1.5 cursor-pointer transition-colors w-[220px] justify-between"
        onClick={() => setIsOpen(!isOpen)}
        onBlur={() => setTimeout(() => setIsOpen(false), 200)}
        tabIndex={0}
      >
        <span className="text-[12px] font-medium text-text-base">{selectedTitle}</span>
        <FontAwesomeIcon icon={["fas", "chevron-down"]} className="text-[10px] text-text-secondary" />
      </div>

      {isOpen && (
        <div data-app-surface="popover" className="absolute top-full right-0 mt-1 bg-elevated-bg rounded-xl shadow-[0_6px_24px_rgba(0,0,0,0.10)] z-20 py-2 w-[300px]">
          {options.map((opt) => (
            <div 
              key={opt.title}
              className="px-4 py-2 hover:bg-black/5 cursor-pointer flex items-center justify-between"
              onMouseDown={(e) => {
                e.preventDefault(); // Prevent blur
                onChange((opt as any).displayTitle || opt.title);
                setIsOpen(false);
              }}
            >
              <div className="flex-1 pr-4">
                <div className="text-[13px] font-medium text-text-base mb-0.5">{(opt as any).displayTitle || opt.title}</div>
                <div className="text-[12px] text-text-secondary leading-snug">{opt.description}</div>
              </div>
              <div className="w-4 flex justify-end">
                {selectedTitle === ((opt as any).displayTitle || opt.title) && (
                  <FontAwesomeIcon icon={["fas", "check"]} className="text-[12px] text-text-base" />
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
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

export function ConfigSettings() {
  const { t, i18n } = useTranslation();
  const [dependencies, setDependencies] = useState(true);
  const [approvalStrategy, setApprovalStrategy] = useState("onDemand");
  const [sandboxSetting, setSandboxSetting] = useState<SandboxMode>("workspace_write");
  const [appVersion, setAppVersion] = useState(packageJson.version);
  // Tool-search lazy loading (tool-search spec).
  const [toolSearchModeState, setToolSearchModeState] = useState<ToolSearchMode>("disabled");
  const [toolSearchThresholdState, setToolSearchThresholdState] = useState<number>(8000);
  const [thresholdInput, setThresholdInput] = useState<string>("8000");
  const searchEditor = useWebSearchSettings((error) => {
    const detail = error instanceof Error ? error.message : String(error);
    message.error(`${t("settings.config.webSearch.saveFailed")}：${detail}`);
  });
  const webSearchSettings = searchEditor.settings;
  const [draggingSearchEngine, setDraggingSearchEngine] = useState<WebSearchSettings["engines"][number]["id"] | null>(null);
  const [searchEngineDropTarget, setSearchEngineDropTarget] = useState<WebSearchEngineId | null>(null);
  const searchEnginePointer = useRef<{
    source: WebSearchEngineId; target: WebSearchEngineId | null;
    pointerId: number; x: number; y: number; moved: boolean;
  } | null>(null);
  const [anysearchApiKeyConfigured, setAnysearchApiKeyConfigured] = useState<boolean>(false);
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

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    let cancelled = false;
    getVersion()
      .then((version) => {
        if (!cancelled) setAppVersion(version);
      })
      .catch((e) => console.error("get app version failed:", e));
    return () => {
      cancelled = true;
    };
  }, []);

  const displayVersion = `v${appVersion.replace(/^v/i, "")}`;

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

  // WebView's native file-drop handling can intercept HTML drag/drop. Pointer
  // capture keeps this in-page sort independent of the native drag protocol.
  const startSearchEngineDrag = (event: ReactPointerEvent<HTMLButtonElement>, source: WebSearchEngineId) => {
    if (event.button !== 0 || searchEnginePointer.current) return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    searchEnginePointer.current = {
      source, target: source, pointerId: event.pointerId,
      x: event.clientX, y: event.clientY, moved: false,
    };
  };
  const moveSearchEngineDrag = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const drag = searchEnginePointer.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    if (!drag.moved && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 5) return;
    drag.moved = true;
    event.preventDefault();
    const list = event.currentTarget.closest("[data-web-search-engines]");
    const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-search-engine]");
    drag.target = row && list?.contains(row) ? row.dataset.searchEngine as WebSearchEngineId : null;
    setDraggingSearchEngine(drag.source);
    setSearchEngineDropTarget(drag.target);
  };
  const finishSearchEngineDrag = (event: ReactPointerEvent<HTMLButtonElement>, cancelled = false) => {
    const drag = searchEnginePointer.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    searchEnginePointer.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    setDraggingSearchEngine(null);
    setSearchEngineDropTarget(null);
    if (!cancelled && drag.moved && drag.target) reorderSearchEngines(drag.source, drag.target);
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
      <div className="mb-10">
        <h1 className="text-2xl font-semibold text-text-base mb-1">{t("settings.config.title")}</h1>
        <div className="text-[13px] text-text-secondary flex items-center">
          {t("settings.config.desc")} <a href="#" className="text-blue-500 hover:underline ml-1">{t("settings.config.learnMore")}</a>
        </div>
      </div>

      {/* Section: 自定义 config.toml 设置 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-6">{t("settings.config.customSettings")}</h2>

        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center bg-black/5 hover:bg-black/5 rounded-lg px-3 py-1.5 cursor-pointer transition-colors">
            <span className="text-[12px] font-medium text-text-base mr-2">{t("settings.config.userConfig")}</span>
            <FontAwesomeIcon icon={["fas", "chevron-down"]} className="text-[10px] text-text-secondary" />
          </div>
          <div className="flex items-center text-[12px] text-text-secondary hover:text-text-base cursor-pointer transition-colors">
            {t("settings.config.openConfig")} <FontAwesomeIcon icon={["fas", "arrow-up-right-from-square"]} className="ml-1.5 text-[10px]" />
          </div>
        </div>

        <div className="border border-border-theme rounded-xl shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.approvalStrategy")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.approvalDesc")}</div>
            </div>
            <ComplexDropdown options={approvalOptions} selectedTitle={approvalOptions.find(o => o.title === approvalStrategy)?.displayTitle || ""} onChange={(t) => {
              const opt = approvalOptions.find(o => o.displayTitle === t);
              if (opt) setApprovalStrategy(opt.title);
            }} />
          </div>
          <div className="flex items-center justify-between p-4">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.sandboxSettings")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.sandboxDesc")}</div>
            </div>
            <ComplexDropdown options={sandboxOptions} selectedTitle={sandboxOptions.find(o => o.title === sandboxSetting)?.displayTitle || ""} onChange={async (title) => {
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
        <div className="text-[12px] text-text-secondary mb-6">
          {t("advancedConfig.toolHint", { tool: "tool_search" })}
        </div>
        <div className="border border-border-theme rounded-xl shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.toolMode")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.modeHelp")}
              </div>
            </div>
            <ComplexDropdown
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
            className={`flex items-center justify-between p-4 ${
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
                className="w-[110px] px-2 py-1 text-[13px] font-mono border border-border-theme rounded-md bg-white focus:outline-none focus:border-text-secondary disabled:bg-gray-50"
              />
              <span className="text-[12px] text-text-secondary">{t("advancedConfig.chars")}</span>
            </div>
          </div>
        </div>
      </div>

      {/* Section: unified direct web_search engines */}
      {webSearchSettings ? (
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">web_search</h2>
        <div className="text-[12px] text-text-secondary mb-6">{t("advancedConfig.searchHint")}</div>
        <p id="web-search-reorder-help" className="sr-only">{t("advancedConfig.orderHint")}</p>
        <div data-web-search-engines className="border border-border-theme rounded-xl bg-white divide-y divide-border-theme">
          {webSearchSettings.engines.map((engine, index) => {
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
              <div
                key={engine.id}
                data-search-engine={engine.id}
                className={`p-4 space-y-3 ${draggingSearchEngine === engine.id ? "opacity-60" : ""} ${searchEngineDropTarget === engine.id && draggingSearchEngine !== engine.id ? "bg-ui-tint ring-1 ring-inset ring-primary" : ""}`}
              >
                <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <Button
                      variant="ghost"
                      size="icon"
                      draggable={false}
                      aria-label={t("advancedConfig.drag", { engine: label })}
                      aria-describedby="web-search-reorder-help"
                      onPointerDown={(event) => startSearchEngineDrag(event, engine.id)}
                      onPointerMove={moveSearchEngineDrag}
                      onPointerUp={(event) => finishSearchEngineDrag(event)}
                      onPointerCancel={(event) => finishSearchEngineDrag(event, true)}
                      onLostPointerCapture={(event) => finishSearchEngineDrag(event, true)}
                      onKeyDown={(event) => {
                        if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
                        const target = webSearchSettings.engines[index + (event.key === "ArrowUp" ? -1 : 1)];
                        if (!target) return;
                        event.preventDefault();
                        reorderSearchEngines(engine.id, target.id);
                      }}
                      className="h-7 w-7 shrink-0 rounded-md text-text-secondary hover:text-text-base touch-none select-none cursor-grab active:cursor-grabbing"
                    ><GripVertical size={16} aria-hidden="true" /></Button>
                    <div className="flex min-w-0 flex-wrap items-center gap-x-1.5">
                      <div className="text-[14px] font-medium text-text-base">{index + 1}. {label}</div>
                      <span data-search-status={engine.id} className={`size-1.5 shrink-0 rounded-full ${statusColor}`} aria-label={t("advancedConfig.status", { engine: label })} aria-hidden="false" />
                      <HoverInfo content={<div className="max-w-64 space-y-1 text-xs"><p className="font-medium">{statusLabel}</p>{testResult && <p>{t("advancedConfig.tested", { time: new Date(testResult.tested_at_ms).toLocaleString(i18n.language) })}</p>}<p>{t(`advancedConfig.${engine.id}`)}</p></div>}>
                        <Button variant="ghost" size="sm" aria-label={t("advancedConfig.info", { engine: label })} className="h-7 w-6 rounded-md p-0">
                          <Info className="size-3.5 text-text-secondary" aria-hidden="true" />
                        </Button>
                      </HoverInfo>
                    </div>
                  </div>
                  <div className="flex items-center gap-3 shrink-0">
                    {engine.id === "anysearch" && engine.enabled && (
                      <Button variant="ghost" size="sm" aria-label={t("advancedConfig.visitAny")} className="h-7 gap-1 px-1 text-xs" onClick={() => void openExternalUrl("https://www.anysearch.com/").catch((error: unknown) => message.error(t("advancedConfig.openFailed", { error: String(error) })))}>
                        {t("advancedConfig.visit")}<ExternalLink className="size-3" aria-hidden="true" />
                      </Button>
                    )}
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={testingWebSearchEngine !== null}
                      title={t("advancedConfig.testHint")}
                      onClick={() => void runWebSearchEngineTest(engine.id)}
                      className="h-7 rounded-md px-3 text-[12px] disabled:cursor-not-allowed"
                    >{testingWebSearchEngine === engine.id ? t("advancedConfig.busy") : t("advancedConfig.test")}</Button>
                    <SearchEngineSwitch
                      checked={engine.enabled}
                      aria-label={t("advancedConfig.toggle", { engine: label })}
                      onChange={() => searchEditor.update((current) => ({ ...current, engines: current.engines.map((item) => item.id === engine.id ? { ...item, enabled: !item.enabled } : item) }))}
                    />
                  </div>
                </div>
                {engine.id === "searxng" && engine.enabled && (
                  <div className="space-y-2 sm:ml-9">
                    <Label htmlFor="searxng-instance-url" className="text-xs text-text-secondary">{t("advancedConfig.url")}</Label>
                    <Input id="searxng-instance-url" type="url" aria-label={t("advancedConfig.engineUrl", { engine: label })} value={engine.base_url ?? ""} placeholder="https://search.example.com" onChange={(event) => { const base_url = event.target.value.trim() || null; searchEditor.update((current) => ({ ...current, engines: current.engines.map((item) => item.id === engine.id ? { ...item, base_url } : item) })); }} className="h-9 min-w-0 rounded-lg font-mono text-xs" />
                  </div>
                )}
                {engine.id === "anysearch" && engine.enabled && (
                  <div className="flex items-center gap-2 sm:ml-9">
                    <Label htmlFor="anysearch-api-key" className="shrink-0 text-xs text-text-secondary">API Key</Label>
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                      <Input id="anysearch-api-key" type="password" autoComplete="off" spellCheck={false} aria-label="AnySearch API Key" value={anysearchKeyInput} placeholder={anysearchApiKeyConfigured ? t("advancedConfig.savedKey") : t("advancedConfig.inputKey")} onChange={(event) => setAnysearchKeyInput(event.target.value)} onBlur={() => void persistAnySearchApiKey(anysearchKeyInput)} className="h-9 min-w-0 flex-1 rounded-lg font-mono text-xs" />
                      <Button variant="outline" size="sm" className="h-9 rounded-lg" onClick={clearAnySearchApiKeyLocal} disabled={!anysearchApiKeyConfigured}>{t("advancedConfig.clear")}</Button>
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
        <div className="mt-4 flex items-center gap-4 text-[12px] text-text-secondary">
          <div className="flex items-center gap-2">
            <Label id="web-search-strategy-label">{t("advancedConfig.strategy")}</Label>
            <Select value={webSearchSettings.strategy} onValueChange={(value) => searchEditor.update((current) => ({ ...current, strategy: value as WebSearchSettings["strategy"] }))}>
              <SelectTrigger aria-labelledby="web-search-strategy-label" className="h-8 w-auto"><SelectValue placeholder={webSearchSettings.strategy === "verify" ? t("advancedConfig.verify") : t("advancedConfig.fallback")} /></SelectTrigger>
              <SelectContent><SelectItem value="fallback">{t("advancedConfig.fallback")}</SelectItem><SelectItem value="verify">{t("advancedConfig.verify")}</SelectItem></SelectContent>
            </Select>
          </div>
          <div className="flex items-center gap-2">
            <Label id="web-search-ranking-label">{t("advancedConfig.ranking")}</Label>
            <Select value={webSearchSettings.ranking.profile} onValueChange={(value) => searchEditor.update((current) => ({ ...current, ranking: { ...current.ranking, profile: value as WebSearchSettings["ranking"]["profile"] } }))}>
              <SelectTrigger aria-labelledby="web-search-ranking-label" className="h-8 w-auto"><SelectValue placeholder={webSearchSettings.ranking.profile === "timely" ? t("advancedConfig.timely") : t("advancedConfig.balanced")} /></SelectTrigger>
              <SelectContent><SelectItem value="balanced">{t("advancedConfig.balanced")}</SelectItem><SelectItem value="timely">{t("advancedConfig.timely")}</SelectItem></SelectContent>
            </Select>
          </div>
        </div>
        <p className="mt-2 text-[12px] text-text-secondary">{t("advancedConfig.verifyHint")}</p>
      </div>
      ) : <div className="mb-12" role="status">{searchEditor.loadFailed ? t("advancedConfig.loadError") : t("advancedConfig.loading")}{searchEditor.loadFailed && <Button variant="outline" size="sm" onClick={() => void searchEditor.refresh()}>{t("advancedConfig.retry")}</Button>}</div>}

      {/* Section: 技能 (skill marketplace) */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">{t("advancedConfig.skills")}</h2>
        <div className="text-[12px] text-text-secondary mb-6">
          {t("advancedConfig.skillHint")}
        </div>
        <div className="border border-border-theme rounded-xl shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.catalog")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.catalogHint", { tag: "<available-skills>" })}
              </div>
            </div>
            <ToggleSwitch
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
            className={`flex items-center justify-between p-4 border-b border-border-theme ${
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
                className="w-[110px] px-2 py-1 text-[13px] font-mono border border-border-theme rounded-md bg-white focus:outline-none focus:border-text-secondary disabled:bg-gray-50"
              />
              <span className="text-[12px] text-text-secondary">{t("advancedConfig.chars")}</span>
            </div>
          </div>
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("advancedConfig.review")}</div>
              <div className="text-[12px] text-text-secondary">
                {t("advancedConfig.reviewHint")}
              </div>
            </div>
            <ToggleSwitch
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
            className={`flex items-center justify-between p-4 ${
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

      {/* Section: 工作空间依赖项 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.config.dependencies")}</h2>
        <div className="border border-border-theme rounded-xl overflow-hidden shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div className="text-[14px] font-medium text-text-base">{t("settings.config.currentVersion")}</div>
            <div className="text-[13px] text-text-secondary font-mono">{displayVersion}</div>
          </div>
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.codexDependencies")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.codexDependenciesDesc")}</div>
            </div>
            <ToggleSwitch checked={dependencies} onChange={() => setDependencies(!dependencies)} />
          </div>
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.diagnose")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.diagnoseDesc")}</div>
            </div>
            <button className="flex items-center px-4 py-1.5 bg-black/5 hover:bg-black/5 rounded-md text-[12px] font-medium text-text-base transition-colors shadow-sm">
              <FontAwesomeIcon icon={["fas", "magnifying-glass"]} className="mr-2 text-[11px] text-text-secondary" /> {t("settings.config.diagnoseBtn")}
            </button>
          </div>
          <div className="flex items-center justify-between p-4">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.config.resetWorkspace")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.config.resetDesc")}</div>
            </div>
            <button className="flex items-center px-4 py-1.5 bg-red-50/50 hover:bg-red-50 border border-red-200 rounded-md text-[12px] font-medium text-red-500 transition-colors shadow-sm">
              <FontAwesomeIcon icon={["fas", "download"]} className="mr-2 text-[11px]" /> {t("settings.config.reinstall")}
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
