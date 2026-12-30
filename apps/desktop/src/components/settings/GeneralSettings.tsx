import { HoverInfo } from "../ui/HoverInfo";
import { SegmentedControl } from "./SegmentedControl";
import { DictationSettingsSection } from "./DictationSettingsSection";
import { NotificationSettingsSection } from "./NotificationSettingsSection";
import { availableOpenTargetOptions, OpenTargetIcon } from "../openTargets";
import { changeSidebarPreferences, loadSidebarPreferences, useSidebarPreferences } from "../sidebarPreferences";
import { message } from "../message";
import { BriefcaseBusiness, Check, ChevronDown, Circle, CircleCheck, CodeXml, Search } from "lucide-react";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { Button } from "../shadcn/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger } from "../shadcn/popover";
import { changeComposerPreferences, loadComposerPreferences, useComposerPreferences } from "../composerPreferences";
import { useState, useRef, useEffect } from "react";
import { useTranslation } from "react-i18next";
import {
  getSettings,
  getPermissionRules,
  setPermissionRules,
  setTerminalShell as persistTerminalShell,
  getPermissionPresetVisibility,
  setPermissionPresetVisibility,
  setExecutionFeatures,
  setOutputStyle as persistOutputStyle,
  listTrustedProjects,
  setProjectTrust,
} from "../../api";
import type { OutputStyle } from "../../api";
import type { ExecutionFeatures } from "../../types";

type TargetOption = ReturnType<typeof availableOpenTargetOptions>[number];
type PreferenceOption = { title: string; description?: string } | TargetOption;

const preferenceTrigger = "preference-field inline-flex min-w-0 items-center gap-2 rounded-[12px] bg-ui-tint px-3 text-[13px] font-medium text-text-base transition-colors duration-100 ease-out hover:bg-ui-tint-strong aria-expanded:bg-ui-tint-strong";

function PreferenceDropdown({
  options,
  selectedTitle,
  onChange,
  dropdownWidth = "w-[320px]",
}: {
  options: PreferenceOption[];
  selectedTitle: string;
  onChange: (title: string) => void;
  dropdownWidth?: string;
}) {
  const selected = options.find(option => option.title === selectedTitle) ?? options[0];
  return (
    <DropdownMenu>
      <DropdownMenuTrigger className={preferenceTrigger}>
        {"logoUrl" in selected && <OpenTargetIcon src={selected.logoUrl} />}
        <span className="truncate">{selected.title}</span>
        <ChevronDown className="ml-auto text-text-secondary" size={14} />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" sideOffset={4} collisionPadding={12} motionTone="compact"
        className={`${dropdownWidth} max-h-[min(352px,var(--radix-dropdown-menu-content-available-height))] max-w-[calc(100vw-24px)] overflow-y-auto`}>
        {options.map(opt => (
          <DropdownMenuItem key={opt.title} role="menuitemradio" aria-checked={selected.title === opt.title}
            className="min-h-9 gap-2 px-2.5 text-[13px] data-[highlighted]:bg-ui-tint"
            onSelect={() => onChange(opt.title)}>
            {"logoUrl" in opt && <OpenTargetIcon src={opt.logoUrl} />}
            <span className="min-w-0 flex-1">
              {opt.title}
              {"description" in opt && opt.description && (
                <span className="mt-0.5 block text-xs leading-snug text-text-secondary">{opt.description}</span>
              )}
            </span>
            {selected.title === opt.title && <Check className="shrink-0" size={16} strokeWidth={1.8} />}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function SearchableDropdown({
  options,
  selectedTitle,
  onChange,
  searchLabel,
  noResultsLabel,
}: {
  options: { title: string }[];
  selectedTitle: string;
  onChange: (title: string) => void;
  searchLabel: string;
  noResultsLabel: string;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const [search, setSearch] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const filteredOptions = options.filter(opt => opt.title.toLowerCase().includes(search.toLowerCase()));

  return (
    <Popover open={isOpen} onOpenChange={open => {
      if (open) setSearch("");
      setIsOpen(open);
    }}>
      <PopoverTrigger className={preferenceTrigger}>
        <span className="truncate">{selectedTitle}</span>
        <ChevronDown className="ml-auto text-text-secondary" size={14} />
      </PopoverTrigger>
      <PopoverContent align="end" sideOffset={4} motionTone="compact" initialFocus={searchRef} aria-label={searchLabel}
        className="flex max-h-[min(320px,var(--available-height))] w-[280px] max-w-[calc(100vw-24px)] flex-col gap-1.5 p-1.5">
        <label className="flex h-9 shrink-0 items-center gap-2 rounded-[12px] bg-ui-tint px-2.5 focus-within:ring-1 focus-within:ring-[var(--theme-accent)]">
          <Search className="shrink-0 text-text-secondary" size={16} strokeWidth={1.8} />
          <input type="text" ref={searchRef} aria-label={searchLabel} placeholder={searchLabel}
            className="min-w-0 flex-1 border-none bg-transparent text-[13px] outline-none placeholder:text-text-secondary"
            value={search} onChange={event => setSearch(event.target.value)} />
        </label>
        <div className="min-h-0 overflow-y-auto">
          {filteredOptions.map(opt => (
            <button type="button" key={opt.title} aria-pressed={selectedTitle === opt.title}
              className="flex min-h-9 w-full items-center justify-between gap-2 rounded-[12px] px-2.5 text-left text-[13px] text-text-base transition-colors duration-100 ease-out hover:bg-ui-tint focus-visible:bg-ui-tint"
              onClick={() => {
                onChange(opt.title);
                setIsOpen(false);
              }}>
              {opt.title}
              {selectedTitle === opt.title && <Check className="shrink-0" size={16} strokeWidth={1.8} />}
            </button>
          ))}
          {filteredOptions.length === 0 && (
            <div role="status" className="px-4 py-3 text-center text-xs text-text-secondary">{noResultsLabel}</div>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

const WINDOWS_SHELL_OPTIONS = [
  { title: "PowerShell" },
  { title: "Command Prompt" },
  { title: "Git Bash" },
  { title: "WSL" }
];

const POSIX_SHELL_OPTIONS = [
  { title: "Bash" },
  { title: "Zsh" },
  { title: "Sh" },
  { title: "PowerShell" }
];

function detectHostPlatform(): string {
  const browserPlatform = (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData?.platform
    ?? navigator.platform
    ?? "";
  const value = browserPlatform.toLowerCase();
  if (value.includes("win")) return "windows-x64";
  if (value.includes("mac") || value.includes("darwin")) return "macos-x64";
  if (value.includes("linux")) return "linux-x64";
  return "unsupported";
}

function isWindowsPlatform(platform: string): boolean {
  return platform.startsWith("windows-");
}

function shellOptionsForPlatform(platform: string) {
  return isWindowsPlatform(platform) ? WINDOWS_SHELL_OPTIONS : POSIX_SHELL_OPTIONS;
}

function shellKeyToTitle(shell: "powershell" | "command_prompt" | "git_bash" | "wsl" | "bash" | "zsh" | "sh"): string {
  switch (shell) {
    case "command_prompt":
      return "Command Prompt";
    case "git_bash":
      return "Git Bash";
    case "wsl":
      return "WSL";
    case "bash":
      return "Bash";
    case "zsh":
      return "Zsh";
    case "sh":
      return "Sh";
    case "powershell":
    default:
      return "PowerShell";
  }
}

function shellTitleToKey(title: string): "powershell" | "command_prompt" | "git_bash" | "wsl" | "bash" | "zsh" | "sh" {
  switch (title) {
    case "Command Prompt":
      return "command_prompt";
    case "Git Bash":
      return "git_bash";
    case "WSL":
      return "wsl";
    case "Bash":
      return "bash";
    case "Zsh":
      return "zsh";
    case "Sh":
      return "sh";
    case "PowerShell":
    default:
      return "powershell";
  }
}

const LANGUAGE_OPTIONS = [
  { key: "auto", titleKey: "auto" },
  { key: "sq", titleKey: "albanian" },
  { key: "is", titleKey: "icelandic" },
  { key: "ka", titleKey: "georgian" },
  { key: "mk", titleKey: "macedonian" },
  { key: "mn", titleKey: "mongolian" },
  { key: "my", titleKey: "burmese" },
  { key: "ja", titleKey: "japanese" },
  { key: "so", titleKey: "somali" },
  { key: "hy", titleKey: "armenian" },
  { key: "zh-TW", titleKey: "traditionalChinese" },
  { key: "zh-HK", titleKey: "hongKongChinese" },
  { key: "zh", titleKey: "simplifiedChinese" },
  { key: "en", titleKey: "english" },
];

export function GeneralSettings() {
  const { t, i18n } = useTranslation();

  const [workMode, setWorkMode] = useState<"code" | "daily">(() => (localStorage.getItem("workMode") as any) || "code");

  const handleWorkModeChange = (mode: "code" | "daily") => {
    setWorkMode(mode);
    localStorage.setItem("workMode", mode);
  };
  const [permDefault, setPermDefault] = useState(true);
  const [permAuto, setPermAuto] = useState(true);
  const [permFull, setPermFull] = useState(true);

  useEffect(() => {
    getPermissionPresetVisibility()
      .then((v) => {
        setPermDefault(v.default_enabled);
        setPermAuto(v.auto_review_enabled);
        setPermFull(v.full_access_enabled);
      })
      .catch(() => {});
  }, []);

  const togglePerm = (type: "default" | "auto" | "full", val: boolean) => {
    const next = {
      default_enabled: type === "default" ? val : permDefault,
      auto_review_enabled: type === "auto" ? val : permAuto,
      full_access_enabled: type === "full" ? val : permFull,
    };
    if (!next.default_enabled && !next.auto_review_enabled && !next.full_access_enabled) return;
    if (type === "default") setPermDefault(val);
    if (type === "auto") setPermAuto(val);
    if (type === "full") setPermFull(val);
    setPermissionPresetVisibility(next).catch(() => {});
    window.dispatchEvent(new Event("approvalMenuChanged"));
  };

  // Declarative permission rules (allow/ask/deny patterns, one per line).
  const [rulesAllow, setRulesAllow] = useState("");
  const [rulesAsk, setRulesAsk] = useState("");
  const [rulesDeny, setRulesDeny] = useState("");
  useEffect(() => {
    getPermissionRules()
      .then((r) => {
        setRulesAllow(r.allow.join("\n"));
        setRulesAsk(r.ask.join("\n"));
        setRulesDeny(r.deny.join("\n"));
      })
      .catch(() => {});
  }, []);
  const toLines = (s: string) =>
    s.split("\n").map((l) => l.trim()).filter((l) => l !== "");
  const saveRules = () => {
    setPermissionRules({
      allow: toLines(rulesAllow),
      ask: toLines(rulesAsk),
      deny: toLines(rulesDeny),
    }).catch(() => {});
  };

  const editorTarget = useSidebarPreferences((state) => state.preferences.default_open_target);
  useEffect(() => { void loadSidebarPreferences().catch((error) => message.error(String(error))); }, []);
  const [agentEnv, setAgentEnv] = useState<"windows" | "wsl">("windows");
  const [hostPlatform, setHostPlatform] = useState(detectHostPlatform);
  const [terminalShell, setTerminalShell] = useState(() => isWindowsPlatform(detectHostPlatform()) ? "PowerShell" : "Bash");
  useEffect(() => {
    getSettings()
      .then((view) => {
        if (view?.platform) {
          setHostPlatform(view.platform);
        }
        if (view?.terminal_shell) {
          setTerminalShell(shellKeyToTitle(view.terminal_shell));
        }
        if (view?.execution_features) {
          setExecFeatures(view.execution_features);
        }
        if (view?.output_style) {
          setOutputStyle(view.output_style as OutputStyle);
        }
      })
      .catch(() => {});
  }, []);

  // Built-in output style (§7.1): default / explanatory / learning. Switching
  // persists via set_output_style and takes effect on the next run's system
  // prompt (a stable, cacheable style block).
  const [outputStyle, setOutputStyle] = useState<OutputStyle>("default");
  const changeOutputStyle = (next: OutputStyle) => {
    const prev = outputStyle;
    setOutputStyle(next);
    persistOutputStyle(next).catch((e) => {
      console.error("set_output_style failed:", e);
      setOutputStyle(prev);
    });
  };

  // Opt-in advanced execution safeguards (§2.2/§2.3/§6.1/§6.2). All default
  // OFF; toggling persists via set_execution_features. The matching
  // DEEPAGENT_* env var force-enables regardless of this switch.
  const [execFeatures, setExecFeatures] = useState<ExecutionFeatures>({
    stall_detector: false,
    command_guard: false,
    project_trust: false,
    adversarial_verify: false,
  });
  const toggleExecFeature = (key: keyof ExecutionFeatures) => {
    const next = { ...execFeatures, [key]: !execFeatures[key] };
    setExecFeatures(next);
    setExecutionFeatures(next).catch((e) => {
      console.error("set_execution_features failed:", e);
      // Roll back the optimistic toggle on failure.
      setExecFeatures(execFeatures);
    });
  };

  // §6.2 trusted-project revoke list: the explicit grants the user made via the
  // TrustDialog. Revoking removes the grant (descendants lose implicit trust).
  const [trustedProjects, setTrustedProjects] = useState<string[]>([]);
  useEffect(() => {
    listTrustedProjects().then(setTrustedProjects).catch(() => {});
  }, []);
  const revokeTrust = (path: string) => {
    setProjectTrust(path, false)
      .then(() => listTrustedProjects())
      .then(setTrustedProjects)
      .catch((e) => console.error("revoke trust failed:", e));
  };

  const languageLabel = (key: string) => t(`settings.general.languages.${key}`);
  const languageOptions = LANGUAGE_OPTIONS.map(option => ({ title: languageLabel(option.titleKey), key: option.key }));
  const mapLangToTitle = (lng: string) => languageLabel(LANGUAGE_OPTIONS.find(option => option.key === lng)?.titleKey ?? "auto");
  const mapTitleToLang = (title: string) => languageOptions.find(option => option.title === title)?.key ?? "zh";
  const [appLanguage, setAppLanguage] = useState(mapLangToTitle(i18n.language));

  useEffect(() => {
    setAppLanguage(mapLangToTitle(i18n.language));
  }, [i18n.language]);

  const composerPreferences = useComposerPreferences();
  useEffect(() => { void loadComposerPreferences().catch(() => {}); }, []);
  const saveComposerPreference = (patch: Parameters<typeof changeComposerPreferences>[0]) => {
    void changeComposerPreferences(patch).catch(error => message.error(t("settings.general.errors.saveComposer", { error: String(error) })));
  };
  const [suggestPrompt, setSuggestPrompt] = useState(true);
  const [noProjectChat, setNoProjectChat] = useState(false);

  const [codeReviewView, setCodeReviewView] = useState<"inline" | "split">("inline");

  const handleLanguageChange = (title: string) => {
    setAppLanguage(title);
    const lng = mapTitleToLang(title);
    i18n.changeLanguage(lng);
    localStorage.setItem("appLanguage", lng);
    localStorage.setItem("appLanguageMode", "manual");
  };

  const agentEnvOptions = (["windows", "wsl"] as const).map(id => ({
    id,
    title: t(`settings.general.agentEnvironments.${id}`),
    description: t(`settings.general.agentEnvironments.${id}Desc`),
  }));

  return (
    <>
      <h1 className="text-2xl font-semibold text-text-base mb-10">{t("settings.general.title")}</h1>

      {/* Section: 工作模式 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="preference-heading mb-2.5">{t("settings.general.workMode.title")}</h2>
        <div className="preference-modes" role="group" aria-label={t("settings.general.workMode.desc")}>
          {(["code", "daily"] as const).map(mode => {
            const Icon = mode === "code" ? CodeXml : BriefcaseBusiness;
            const active = workMode === mode;
            const Choice = active ? CircleCheck : Circle;
            return <button key={mode} type="button" aria-pressed={active} onClick={() => handleWorkModeChange(mode)}>
              <Icon size={18} aria-hidden />
              <span className="min-w-0 flex-1">
                <span className="block text-[15px] font-medium text-text-base">{t("settings.general.workMode." + mode)}</span>
                <span className="mt-1 block text-[13px] leading-[18px] text-text-secondary">{t("settings.general.workMode." + mode + "Desc")}</span>
              </span>
              <Choice size={18} aria-hidden />
            </button>;
          })}
        </div>
      </div>

      {/* Section: 权限 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.general.permissions.title")}</h2>
        <div data-app-surface="card" className="preference-card preference-control-list">
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.default")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.defaultDesc")}
              </div>
            </div>
            <ToggleSwitch aria-label={t("settings.general.permissions.default")} checked={permDefault} onChange={() => togglePerm("default", !permDefault)} />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.auto")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.autoDesc")}
              </div>
            </div>
            <ToggleSwitch aria-label={t("settings.general.permissions.auto")} checked={permAuto} onChange={() => togglePerm("auto", !permAuto)} />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.full")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.fullDesc")}
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-3">
              <span className="preference-tag bg-red-500/10 text-red-600 dark:text-red-400">{t("settings.general.permissions.highRisk")}</span>
              <ToggleSwitch aria-label={t("settings.general.permissions.full")} checked={permFull} onChange={() => togglePerm("full", !permFull)} />
            </div>
          </div>
        </div>

        {/* 声明式权限规则（allow / ask / deny 模式，每行一条；支持 Bash(git:*)） */}
        <div className="mt-5">
          <div className="preference-heading-row mb-2.5">
            <h2 className="preference-heading">{t("settings.general.permissionRules.title")}</h2>
            <HoverInfo content={t("settings.general.permissionRules.help")}>
              <p tabIndex={0} className="text-[13px] text-text-secondary">{t("settings.general.permissionRules.priority")}</p>
            </HoverInfo>
          </div>
          <div className="preference-card permission-rules bg-white" data-app-surface="card">
            <div>
              <label htmlFor="rule-allow" className="preference-tag mb-2 bg-green-500/10 text-green-700 dark:text-green-400">{t("settings.general.permissionRules.allow")}</label>
              <textarea
                id="rule-allow"
                value={rulesAllow}
                onChange={(e) => setRulesAllow(e.target.value)}
                onBlur={saveRules}
                rows={2}
                placeholder={"Bash(git:*)\nread_file"}
                className="w-full border border-border-theme rounded-[12px] p-2 text-[12px] font-mono resize-none focus:outline-none focus:border-text-secondary bg-elevated-bg"
              />
            </div>
            <div>
              <label htmlFor="rule-ask" className="preference-tag mb-2 bg-amber-500/10 text-amber-700 dark:text-amber-400">{t("settings.general.permissionRules.ask")}</label>
              <textarea
                id="rule-ask"
                value={rulesAsk}
                onChange={(e) => setRulesAsk(e.target.value)}
                onBlur={saveRules}
                rows={2}
                placeholder={"Bash(rm:*)\nwrite_file"}
                className="w-full border border-border-theme rounded-[12px] p-2 text-[12px] font-mono resize-none focus:outline-none focus:border-text-secondary bg-elevated-bg"
              />
            </div>
            <div>
              <label htmlFor="rule-deny" className="preference-tag mb-2 bg-red-500/10 text-red-700 dark:text-red-400">{t("settings.general.permissionRules.deny")}</label>
              <textarea
                id="rule-deny"
                value={rulesDeny}
                onChange={(e) => setRulesDeny(e.target.value)}
                onBlur={saveRules}
                rows={2}
                placeholder={"WebSearch\nBash(sudo:*)"}
                className="w-full border border-border-theme rounded-[12px] p-2 text-[12px] font-mono resize-none focus:outline-none focus:border-text-secondary bg-elevated-bg"
              />
            </div>
          </div>
        </div>
      </div>

      {/* Section: 高级执行防护（§2.2/§2.3/§6.1/§6.2，默认均关） */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">{t("settings.general.execution.title")}</h2>
        <div data-settings-copy className="text-[12px] text-text-secondary mb-4 leading-relaxed">
          {t("settings.general.execution.desc")}
        </div>
        <div className="preference-card preference-control-list">
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.execution.stall.title")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.execution.stall.desc")}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.general.execution.stall.title")}
              checked={execFeatures.stall_detector}
              onChange={() => toggleExecFeature("stall_detector")}
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.execution.command.title")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.execution.command.desc")}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.general.execution.command.title")}
              checked={execFeatures.command_guard}
              onChange={() => toggleExecFeature("command_guard")}
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.execution.trust.title")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.execution.trust.desc")}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.general.execution.trust.title")}
              checked={execFeatures.project_trust}
              onChange={() => toggleExecFeature("project_trust")}
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.execution.adversarial.title")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.execution.adversarial.desc")}
              </div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.general.execution.adversarial.title")}
              checked={execFeatures.adversarial_verify}
              onChange={() => toggleExecFeature("adversarial_verify")}
            />
          </div>
        </div>

        {/* §6.2 已信任项目列表 + 撤销 */}
        <div className="mt-4 rounded-[18px] border border-border-theme bg-elevated-bg p-4">
          <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.execution.trustedProjects.title")}</div>
          <div className="text-[12px] text-text-secondary mb-3 leading-relaxed">
            {t("settings.general.execution.trustedProjects.desc")}
          </div>
          {trustedProjects.length === 0 ? (
            <div className="text-[12px] text-text-secondary italic">{t("settings.general.execution.trustedProjects.empty")}</div>
          ) : (
            <div className="flex flex-col gap-2">
              {trustedProjects.map((path) => (
                <div
                  key={path}
                  className="flex items-center justify-between gap-3 rounded-[12px] border border-border-theme px-3 py-2"
                >
                  <span className="text-[12px] font-mono text-text-base break-all">{path}</span>
                  <button
                    type="button"
                    onClick={() => revokeTrust(path)}
                    className="preference-action shrink-0" data-tone="danger"
                  >
                    {t("settings.general.execution.trustedProjects.revoke")}
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>

      {/* Section: 输出风格（§7.1 output styles） */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">{t("settings.general.outputStyle.title")}</h2>
        <div data-settings-copy className="text-[12px] text-text-secondary mb-4 leading-relaxed">
          {t("settings.general.outputStyle.desc")}
        </div>
        <div className="preference-card preference-control-list">
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.outputStyle.replyTitle")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.outputStyle.replyDesc")}
              </div>
            </div>
            <SegmentedControl label={t("settings.general.outputStyle.replyTitle")}
              options={[
                { label: t("settings.general.outputStyle.default"), value: "default" },
                { label: t("settings.general.outputStyle.explanatory"), value: "explanatory" },
                { label: t("settings.general.outputStyle.learning"), value: "learning" },
              ]}
              value={outputStyle}
              onChange={changeOutputStyle}
            />
          </div>
        </div>
      </div>

      {/* Section: 常规 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.general.generalSection.title")}</h2>
        <div className="preference-card preference-control-list">
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.defaultTarget")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.defaultTargetDesc")}</div>
            </div>
            <PreferenceDropdown dropdownWidth="w-[232px]"
              options={availableOpenTargetOptions()}
              selectedTitle={editorTarget}
              onChange={(target) => { void changeSidebarPreferences({ type: "set_open_target", target }).catch((error) => message.error(String(error))); }}
            />
          </div>

          {isWindowsPlatform(hostPlatform) && (
            <div className="preference-row justify-between">
              <div>
                <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.agentEnv")}</div>
                <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.agentEnvDesc")}</div>
              </div>
              <PreferenceDropdown
                options={agentEnvOptions}
                selectedTitle={t(`settings.general.agentEnvironments.${agentEnv}`)}
                onChange={title => {
                  const option = agentEnvOptions.find(item => item.title === title);
                  if (option) setAgentEnv(option.id);
                }}
              />
            </div>
          )}

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.shell")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.shellDesc")}</div>
            </div>
            <PreferenceDropdown
              options={shellOptionsForPlatform(hostPlatform)}
              selectedTitle={terminalShell}
              onChange={(title) => {
                setTerminalShell(title);
                persistTerminalShell(shellTitleToKey(title)).catch(() => {});
              }}
              dropdownWidth="w-[200px]"
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.language")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.languageDesc")}</div>
            </div>
            <SearchableDropdown
              options={languageOptions}
              selectedTitle={appLanguage}
              onChange={handleLanguageChange}
              searchLabel={t("settings.general.generalSection.searchLanguage")}
              noResultsLabel={t("settings.general.generalSection.noLanguageFound")}
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.longText")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.longTextDesc")}</div>
            </div>
            {composerPreferences.ready ? <ToggleSwitch
              aria-label={t("settings.general.generalSection.longText")}
              checked={composerPreferences.preferences.long_text_protection} disabled={composerPreferences.saving}
              onChange={() => saveComposerPreference({ long_text_protection: !composerPreferences.preferences.long_text_protection })} />
              : <span role="status" className="text-xs text-text-secondary">{composerPreferences.error ? t("settings.general.generalSection.loadFailed") : t("settings.general.generalSection.loading")}</span>}
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.followUp")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.generalSection.followUpDesc")}
              </div>
            </div>
            <SegmentedControl label={t("settings.general.generalSection.followUp")}
              options={(["queue", "guide"] as const).map(value => ({ value, label: t(`settings.general.generalSection.${value}`) }))}
              value={composerPreferences.ready ? composerPreferences.preferences.follow_up_behavior : undefined}
              disabled={!composerPreferences.ready || composerPreferences.saving}
              onChange={value => saveComposerPreference({ follow_up_behavior: value })}>
              {composerPreferences.status === "unsupported" ? <span className="px-2 text-xs text-text-secondary">{t("settings.general.generalSection.restartRequired")}</span> : composerPreferences.error && <Button variant="ghost" size="sm" onClick={() => void loadComposerPreferences(true).catch(() => {})}>{t("settings.general.generalSection.retry")}</Button>}
            </SegmentedControl>
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.codeReview")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.codeReviewDesc")}</div>
            </div>
            <SegmentedControl label={t("settings.general.generalSection.codeReview")}
              options={[{label: t("settings.general.generalSection.inline"), value: 'inline'}, {label: t("settings.general.generalSection.split"), value: 'split'}]}
              value={codeReviewView}
              onChange={setCodeReviewView}
            />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.suggestions")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.suggestionsDesc")}</div>
            </div>
            <ToggleSwitch aria-label={t("settings.general.generalSection.suggestions")} checked={suggestPrompt} onChange={() => setSuggestPrompt(!suggestPrompt)} />
          </div>

          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.import")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.importDesc")}</div>
            </div>
            <button type="button" className="preference-action">
              {t("settings.general.generalSection.importBtn")}
            </button>
          </div>
        </div>
      </div>

      {/* Section: 弹出窗口 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.general.popup.title")}</h2>
        <div className="preference-card preference-control-list">
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.popup.shortcut")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.popup.shortcutDesc")}</div>
            </div>
            <div className="flex items-center">
              <span className="text-[12px] text-text-secondary mr-3">{t("settings.general.popup.disabled")}</span>
              <button type="button" className="preference-action">{t("settings.general.popup.set")}</button>
            </div>
          </div>
          <div className="preference-row justify-between">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.popup.noProject")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.popup.noProjectDesc")}</div>
            </div>
            <ToggleSwitch aria-label={t("settings.general.popup.noProject")} checked={noProjectChat} onChange={() => setNoProjectChat(!noProjectChat)} />
          </div>
        </div>
      </div>

      <DictationSettingsSection />
      <NotificationSettingsSection />
    </>
  );
}
