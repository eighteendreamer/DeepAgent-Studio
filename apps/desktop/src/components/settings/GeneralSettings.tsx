import { HoverInfo } from "../ui/HoverInfo";
import { DictationSettingsSection } from "./DictationSettingsSection";
import { NotificationSettingsSection } from "./NotificationSettingsSection";
import { OPEN_TARGET_OPTIONS, OpenTargetIcon } from "../openTargets";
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

function SegmentedControl({ options, value, onChange }: { options: { label: string, value: string }[], value: string, onChange: (val: string) => void }) {
  return (
    <div className="inline-flex shrink-0 items-center gap-0.5 rounded-[14px] bg-ui-tint p-1">
      {options.map((opt) => (
        <button
          type="button"
          aria-pressed={value === opt.value}
          key={opt.value}
          onClick={() => onChange(opt.value)}
          className={`px-3.5 py-1.5 text-[12px] font-medium leading-none whitespace-nowrap transition-colors duration-100 ease-out rounded-[10px] ${value === opt.value ? 'bg-elevated-bg shadow-[0_1px_2px_rgb(0,0,0,0.1)] text-text-base' : 'text-text-secondary hover:text-text-base'}`}
        >
          {opt.label}
        </button>
      ))}
    </div>
  );
}

type TargetOption = (typeof OPEN_TARGET_OPTIONS)[number];
type PreferenceOption = { title: string; description?: string } | TargetOption;

const preferenceTrigger = "inline-flex h-9 min-w-0 items-center gap-2 rounded-[12px] bg-ui-tint px-3 text-[13px] font-medium text-text-base transition-colors duration-100 ease-out hover:bg-ui-tint-strong aria-expanded:bg-ui-tint-strong";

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
      <DropdownMenuTrigger className={`${preferenceTrigger} w-[200px]`}>
        {"logoUrl" in selected && <OpenTargetIcon src={selected.logoUrl} />}
        <span className="truncate">{selected.title}</span>
        <ChevronDown className="ml-auto text-text-secondary" size={16} />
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
}: {
  options: { title: string }[];
  selectedTitle: string;
  onChange: (title: string) => void;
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
      <PopoverTrigger className={`${preferenceTrigger} w-[200px]`}>
        <span className="truncate">{selectedTitle}</span>
        <ChevronDown className="ml-auto text-text-secondary" size={16} />
      </PopoverTrigger>
      <PopoverContent align="end" sideOffset={4} motionTone="compact" initialFocus={searchRef} aria-label="搜索语言"
        className="flex max-h-[min(320px,var(--available-height))] w-[280px] max-w-[calc(100vw-24px)] flex-col gap-1.5 p-1.5">
        <label className="flex h-9 shrink-0 items-center gap-2 rounded-[12px] bg-ui-tint px-2.5 focus-within:ring-1 focus-within:ring-[var(--theme-accent)]">
          <Search className="shrink-0 text-text-secondary" size={16} strokeWidth={1.8} />
          <input type="text" ref={searchRef} aria-label="搜索语言" placeholder="搜索语言"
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
            <div role="status" className="px-4 py-3 text-center text-xs text-text-secondary">未找到相关语言</div>
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

const AGENT_ENV_OPTIONS = [
  { title: "Windows 原生", description: "直接在 Windows 中运行智能体" },
  { title: "适用于 Linux 的 Windows 子系统", description: "在 WSL 中运行智能体" }
];

const SHELL_OPTIONS = [
  { title: "PowerShell" },
  { title: "Command Prompt" },
  { title: "Git Bash" },
  { title: "WSL" }
];

function shellKeyToTitle(shell: "powershell" | "command_prompt" | "git_bash" | "wsl"): string {
  switch (shell) {
    case "command_prompt":
      return "Command Prompt";
    case "git_bash":
      return "Git Bash";
    case "wsl":
      return "WSL";
    case "powershell":
    default:
      return "PowerShell";
  }
}

function shellTitleToKey(title: string): "powershell" | "command_prompt" | "git_bash" | "wsl" {
  switch (title) {
    case "Command Prompt":
      return "command_prompt";
    case "Git Bash":
      return "git_bash";
    case "WSL":
      return "wsl";
    case "PowerShell":
    default:
      return "powershell";
  }
}

const LANGUAGE_OPTIONS = [
  { title: "自动检测" },
  { title: "阿尔巴尼亚语 (阿尔巴尼亚)" },
  { title: "冰岛语 (冰岛)" },
  { title: "格鲁吉亚语 (格鲁吉亚)" },
  { title: "马其顿语 (北马其顿)" },
  { title: "蒙古语" },
  { title: "缅甸语 (缅甸)" },
  { title: "日本语 (日本) · 日语 (日本)" },
  { title: "索马里语 (索马里)" },
  { title: "亚美尼亚语 (亚美尼亚)" },
  { title: "中文 (台湾) · 中文 (台湾)" },
  { title: "中文 (香港)" },
  { title: "中文 (简体)" },
  { title: "English (US)" }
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
  const [agentEnv, setAgentEnv] = useState("Windows 原生");
  const [terminalShell, setTerminalShell] = useState("PowerShell");
  useEffect(() => {
    getSettings()
      .then((view) => {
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

  const mapLangToTitle = (lng: string) => {
    switch (lng) {
      case "sq": return "阿尔巴尼亚语 (阿尔巴尼亚)";
      case "is": return "冰岛语 (冰岛)";
      case "ka": return "格鲁吉亚语 (格鲁吉亚)";
      case "mk": return "马其顿语 (北马其顿)";
      case "mn": return "蒙古语";
      case "my": return "缅甸语 (缅甸)";
      case "ja": return "日本语 (日本) · 日语 (日本)";
      case "so": return "索马里语 (索马里)";
      case "hy": return "亚美尼亚语 (亚美尼亚)";
      case "zh-TW": return "中文 (台湾) · 中文 (台湾)";
      case "zh-HK": return "中文 (香港)";
      case "zh": return "中文 (简体)";
      case "en": return "English (US)";
      default: return "自动检测";
    }
  };

  const mapTitleToLang = (title: string) => {
    switch (title) {
      case "阿尔巴尼亚语 (阿尔巴尼亚)": return "sq";
      case "冰岛语 (冰岛)": return "is";
      case "格鲁吉亚语 (格鲁吉亚)": return "ka";
      case "马其顿语 (北马其顿)": return "mk";
      case "蒙古语": return "mn";
      case "缅甸语 (缅甸)": return "my";
      case "日本语 (日本) · 日语 (日本)": return "ja";
      case "索马里语 (索马里)": return "so";
      case "亚美尼亚语 (亚美尼亚)": return "hy";
      case "中文 (台湾) · 中文 (台湾)": return "zh-TW";
      case "中文 (香港)": return "zh-HK";
      case "中文 (简体)": return "zh";
      case "English (US)": return "en";
      default: return "zh"; // Fallback
    }
  };

  const [appLanguage, setAppLanguage] = useState(mapLangToTitle(i18n.language));

  const composerPreferences = useComposerPreferences();
  useEffect(() => { void loadComposerPreferences().catch(() => {}); }, []);
  const saveComposerPreference = (patch: Parameters<typeof changeComposerPreferences>[0]) => {
    void changeComposerPreferences(patch).catch(error => message.error(`保存发送设置失败：${String(error)}`));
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
        <div data-app-surface="card" className="preference-card permission-choices bg-white">
          <div className="flex items-start justify-between p-4 border-b border-border-theme">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.default")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.defaultDesc")}
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch aria-label={t("settings.general.permissions.default")} checked={permDefault} onChange={() => togglePerm("default", !permDefault)} />
            </div>
          </div>

          <div className="flex items-start justify-between p-4 border-b border-border-theme">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.auto")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.autoDesc")}
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch aria-label={t("settings.general.permissions.auto")} checked={permAuto} onChange={() => togglePerm("auto", !permAuto)} />
            </div>
          </div>

          <div className="flex items-start justify-between p-4">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.permissions.full")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.permissions.fullDesc")}
              </div>
            </div>
            <div className="pt-1">
              <span className="preference-tag mr-3 bg-red-500/10 text-red-600 dark:text-red-400">高风险</span><ToggleSwitch aria-label={t("settings.general.permissions.full")} checked={permFull} onChange={() => togglePerm("full", !permFull)} />
            </div>
          </div>
        </div>

        {/* 声明式权限规则（allow / ask / deny 模式，每行一条；支持 Bash(git:*)） */}
        <div className="mt-5">
          <div className="preference-heading-row mb-2.5">
            <h2 className="preference-heading">工具权限规则</h2>
            <HoverInfo content="每行一条，支持工具名或命令前缀。">
              <p tabIndex={0} className="text-[13px] text-text-secondary">拒绝优先，其次询问，最后允许</p>
            </HoverInfo>
          </div>
          <div className="preference-card permission-rules bg-white" data-app-surface="card">
            <div>
              <label htmlFor="rule-allow" className="preference-tag mb-2 bg-green-500/10 text-green-700 dark:text-green-400">允许</label>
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
              <label htmlFor="rule-ask" className="preference-tag mb-2 bg-amber-500/10 text-amber-700 dark:text-amber-400">询问</label>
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
              <label htmlFor="rule-deny" className="preference-tag mb-2 bg-red-500/10 text-red-700 dark:text-red-400">拒绝</label>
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
        <h2 className="text-[15px] font-medium text-text-base mb-1">高级执行防护</h2>
        <div data-settings-copy className="text-[12px] text-text-secondary mb-4 leading-relaxed">
          选入式安全岗哨，默认关闭。均为“宁可漏过不可误杀”的建议性机制（fail-open，不会阻断 run）。开启后会在相应时机额外调用一次轻量模型判定。
        </div>
        <div className="border border-border-theme rounded-xl overflow-hidden bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)]">
          <div className="flex items-start justify-between p-4 border-b border-border-theme">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">停滞/假完成检测</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                终答时审查是否“只声称完成但无实际证据”，命中时注入一次建议提醒让模型继续。
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch
                aria-label="停滞/假完成检测"
                checked={execFeatures.stall_detector}
                onChange={() => toggleExecFeature("stall_detector")}
              />
            </div>
          </div>

          <div className="flex items-start justify-between p-4 border-b border-border-theme">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">命令注入检测（LLM）</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                对结构可疑的 shell 命令做一次模型复审，疑似注入/渗出时升级为人工审批。
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch
                aria-label="命令注入检测（LLM）"
                checked={execFeatures.command_guard}
                onChange={() => toggleExecFeature("command_guard")}
              />
            </div>
          </div>

          <div className="flex items-start justify-between p-4 border-b border-border-theme">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">项目信任网关</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                未信任的项目目录下，即使是白名单命令也将 bash/shell 升级为人工审批。
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch
                aria-label="项目信任网关"
                checked={execFeatures.project_trust}
                onChange={() => toggleExecFeature("project_trust")}
              />
            </div>
          </div>

          <div className="flex items-start justify-between p-4">
            <div className="pr-8">
              <div className="text-[14px] font-medium text-text-base mb-1">对抗式目标验证</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                任务改动文件并声称完成后，由一个只读“怀疑者面板”审核目标是否真正达成（多数驳回）。
              </div>
            </div>
            <div className="pt-1">
              <ToggleSwitch
                aria-label="对抗式目标验证"
                checked={execFeatures.adversarial_verify}
                onChange={() => toggleExecFeature("adversarial_verify")}
              />
            </div>
          </div>
        </div>

        {/* §6.2 已信任项目列表 + 撤销 */}
        <div className="mt-4 rounded-[18px] border border-border-theme bg-elevated-bg p-4">
          <div className="text-[14px] font-medium text-text-base mb-1">已信任的项目</div>
          <div className="text-[12px] text-text-secondary mb-3 leading-relaxed">
            你通过信任弹框授予信任的项目目录（子目录自动继承，不单列）。撤销后，开启信任网关时该目录将重新需要确认。
          </div>
          {trustedProjects.length === 0 ? (
            <div className="text-[12px] text-text-secondary italic">暂无已信任的项目。</div>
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
                    撤销
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>

      {/* Section: 输出风格（§7.1 output styles） */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-1">输出风格</h2>
        <div data-settings-copy className="text-[12px] text-text-secondary mb-4 leading-relaxed">
          内置系统提示风格，切换后自下一次会话生效（注入稳定可缓存的风格块）。
        </div>
        <div className="border border-border-theme rounded-xl bg-white p-4 flex items-center justify-between">
          <div className="pr-8">
            <div className="text-[14px] font-medium text-text-base mb-1">回复风格</div>
            <div className="text-[12px] text-text-secondary leading-relaxed">
              默认：由基座提示词控制；解释型：边交付边补“为何”洞见；学习型：教学式讲解概念与思路。
            </div>
          </div>
          <SegmentedControl
            options={[
              { label: "默认", value: "default" },
              { label: "解释型", value: "explanatory" },
              { label: "学习型", value: "learning" },
            ]}
            value={outputStyle}
            onChange={(val) => changeOutputStyle(val as OutputStyle)}
          />
        </div>
      </div>

      {/* Section: 常规 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.general.generalSection.title")}</h2>
        <div className="border border-border-theme rounded-xl overflow-hidden bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)]">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.defaultTarget")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.defaultTargetDesc")}</div>
            </div>
            <PreferenceDropdown dropdownWidth="w-[232px]"
              options={OPEN_TARGET_OPTIONS}
              selectedTitle={editorTarget}
              onChange={(target) => { void changeSidebarPreferences({ type: "set_open_target", target }).catch((error) => message.error(String(error))); }}
            />
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.agentEnv")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.agentEnvDesc")}</div>
            </div>
            <PreferenceDropdown
              options={AGENT_ENV_OPTIONS}
              selectedTitle={agentEnv}
              onChange={setAgentEnv}
            />
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.shell")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.shellDesc")}</div>
            </div>
            <PreferenceDropdown
              options={SHELL_OPTIONS}
              selectedTitle={terminalShell}
              onChange={(title) => {
                setTerminalShell(title);
                persistTerminalShell(shellTitleToKey(title)).catch(() => {});
              }}
              dropdownWidth="w-[200px]"
            />
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.language")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.languageDesc")}</div>
            </div>
            <SearchableDropdown
              options={LANGUAGE_OPTIONS}
              selectedTitle={appLanguage}
              onChange={handleLanguageChange}
            />
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.longText")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.longTextDesc")}</div>
            </div>
            {composerPreferences.ready ? <ToggleSwitch
              aria-label={t("settings.general.generalSection.longText")}
              checked={composerPreferences.preferences.long_text_protection} disabled={composerPreferences.saving}
              onChange={() => saveComposerPreference({ long_text_protection: !composerPreferences.preferences.long_text_protection })} />
              : <span role="status" className="text-xs text-text-secondary">{composerPreferences.error ? "加载失败" : "加载中…"}</span>}
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div className="pr-4">
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.followUp")}</div>
              <div className="text-[12px] text-text-secondary leading-relaxed">
                {t("settings.general.generalSection.followUpDesc")}
              </div>
            </div>
            <div role="group" aria-label={t("settings.general.generalSection.followUp")} className="inline-flex shrink-0 gap-0.5 rounded-[14px] bg-ui-tint p-1">
              {(["queue", "guide"] as const).map(value => <Button key={value} variant="ghost" size="sm"
                aria-pressed={composerPreferences.ready && composerPreferences.preferences.follow_up_behavior === value}
                disabled={!composerPreferences.ready || composerPreferences.saving}
                className="rounded-[10px] aria-pressed:bg-elevated-bg aria-pressed:shadow-sm"
                onClick={() => saveComposerPreference({ follow_up_behavior: value })}>
                {t(`settings.general.generalSection.${value}`)}
              </Button>)}
              {composerPreferences.status === "unsupported" ? <span className="px-2 text-xs text-text-secondary">重启应用后可用</span> : composerPreferences.error && <Button variant="ghost" size="sm" onClick={() => void loadComposerPreferences(true).catch(() => {})}>重试</Button>}
            </div>
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.codeReview")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.codeReviewDesc")}</div>
            </div>
            <SegmentedControl
              options={[{label: t("settings.general.generalSection.inline"), value: 'inline'}, {label: t("settings.general.generalSection.split"), value: 'split'}]}
              value={codeReviewView}
              onChange={(val) => setCodeReviewView(val as "inline" | "split")}
            />
          </div>

          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.suggestions")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.suggestionsDesc")}</div>
            </div>
            <ToggleSwitch aria-label={t("settings.general.generalSection.suggestions")} checked={suggestPrompt} onChange={() => setSuggestPrompt(!suggestPrompt)} />
          </div>

          <div className="flex items-center justify-between p-4">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.generalSection.import")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.generalSection.importDesc")}</div>
            </div>
            <button type="button" className="preference-action ml-4">
              {t("settings.general.generalSection.importBtn")}
            </button>
          </div>
        </div>
      </div>

      {/* Section: 弹出窗口 */}
      <div className="mb-12 max-w-[700px]">
        <h2 className="text-[15px] font-medium text-text-base mb-4">{t("settings.general.popup.title")}</h2>
        <div className="border border-border-theme rounded-xl overflow-hidden bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)]">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.popup.shortcut")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.popup.shortcutDesc")}</div>
            </div>
            <div className="flex items-center">
              <span className="text-[12px] text-text-secondary mr-3">{t("settings.general.popup.disabled")}</span>
              <button type="button" className="preference-action">{t("settings.general.popup.set")}</button>
            </div>
          </div>
          <div className="flex items-center justify-between p-4">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.general.popup.noProject")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.general.popup.noProjectDesc")}</div>
            </div>
            <div>
              <ToggleSwitch aria-label={t("settings.general.popup.noProject")} checked={noProjectChat} onChange={() => setNoProjectChat(!noProjectChat)} />
            </div>
          </div>
        </div>
      </div>

      <DictationSettingsSection />
      <NotificationSettingsSection />
    </>
  );
}
