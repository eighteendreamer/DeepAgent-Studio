import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useTheme } from "../../hooks/useTheme";
import { useThemeContext } from "../../theme/ThemeProvider";
import { contrastRatio } from "../../theme/colorUtils";
import { FONT_OPTIONS, resolveFont, type FontId, type FontKind } from "../../theme/themeFonts";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Slider } from "../shadcn/slider";
import { Switch } from "../shadcn/arc/switch";
import { ColorPicker } from "../shadcn/arc/color-picker";
import { useThemeSweep } from "../liquid-glass/use-theme-sweep";
import { ThemePresetMenu } from "./ThemePresetMenu";
import { processModes, setProcessViewMode, useProcessViewMode } from "../chat-timeline/processViewMode";

import { Button } from "../shadcn/button";
import { ChevronDown, ChevronLeft, ChevronRight, MessageSquare } from "lucide-react";

import { useInteractionPreferences } from "./appearancePreferences";
import { defaultInteractions, setInteractionPreferences } from "./interactionPreferences";
import type { ThemeFontStyle } from "../../theme/themeTypes";
import { FONT_SIZE_LIMITS } from "../../theme/themeStorage";

function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  indicatorLayoutId,
}: {
  options: { label: React.ReactNode, value: T }[];
  value: T;
  onChange: (val: T, control: HTMLButtonElement) => void;
  indicatorLayoutId?: string;
}) {
  return (
    <div className="relative inline-flex shrink-0 items-center bg-hover-bg p-1 rounded-[14px]" data-sweep-keep={indicatorLayoutId ? "" : undefined}>
      {options.map((opt) => {
        const selected = value === opt.value;
        return (
          <button
            type="button"
            key={opt.value}
            aria-pressed={selected}
            onClick={(event) => onChange(opt.value, event.currentTarget)}
            className={`relative flex items-center justify-center px-3 py-1.5 text-[13px] font-medium transition-colors duration-100 ease-out rounded-[10px] ${selected ? `text-text-base ${indicatorLayoutId ? '' : 'bg-elevated-bg shadow-[0_1px_2px_rgb(0,0,0,0.1)]'}` : 'text-text-secondary hover:text-text-base'}`}
          >
            {selected && indicatorLayoutId && (
              <span
                className="absolute inset-0 z-0 rounded-[10px] bg-elevated-bg shadow-[0_1px_2px_rgb(0,0,0,0.1)]"
              />
            )}
            <span className="relative z-10 flex items-center">{opt.label}</span>
          </button>
        );
      })}
    </div>
  );
}

function FontSelect<K extends FontKind>({
  kind,
  value,
  label,
  onChange,
  inherit,
}: {
  kind: K;
  value: FontId<K>;
  label: string;
  onChange: (value: FontId<K>) => void;
  inherit?: { active: boolean; select: () => void };
}) {
  const { t } = useTranslation();
  const systemLabel = t("settings.appearance.system");
  const same = t("settings.appearance.contentFontSameAsUi");
  return (
    <Select value={inherit?.active ? "inherit" : value} onValueChange={id =>
      id === "inherit" ? inherit?.select() : onChange(resolveFont(kind, id).id)}>
      <SelectTrigger aria-label={label} className="h-8 w-auto rounded-full border border-border-theme bg-transparent text-[13px]">
        <SelectValue placeholder={inherit?.active ? same : resolveFont(kind, value).label || systemLabel} />
      </SelectTrigger>
      <SelectContent align="end">
        {inherit && <SelectItem value="inherit">{same}</SelectItem>}
        {FONT_OPTIONS[kind].map(option => (
          <SelectItem key={option.id} value={option.id}>{option.label || systemLabel}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function FontStyleSelect({ value, onChange, label, disabled }: {
  value: ThemeFontStyle;
  onChange: (value: ThemeFontStyle) => void;
  label: string;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const styles: Record<ThemeFontStyle, string> = {
    normal: t("settings.appearance.regular"), medium: t("settings.appearance.medium"),
    semibold: t("settings.appearance.semibold"), bold: t("settings.appearance.bold"),
    italic: t("settings.appearance.italic"),
  };
  return (
    <Select value={value} onValueChange={next => onChange(next as ThemeFontStyle)}>
      <SelectTrigger aria-label={label} disabled={disabled} className="h-8 w-auto rounded-full border border-border-theme bg-transparent text-[13px]">
        <SelectValue placeholder={styles[value]} />
      </SelectTrigger>
      <SelectContent align="end">
        {Object.entries(styles).map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

function FontSizeField({ label, value, limits, onChange }: {
  label: string;
  value: number;
  limits: { min: number; max: number };
  onChange: (size: number) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <label className="flex items-center gap-2 text-[13px] text-text-secondary">
      <input type="number" {...limits} value={draft ?? value} aria-label={label}
        className="h-8 w-[68px] rounded-lg border border-border-theme bg-transparent px-2 text-sm text-text-base"
        onChange={event => setDraft(event.target.value)}
        onKeyDown={event => {
          if (event.key === "Enter") event.currentTarget.blur();
          if (event.key === "Escape") setDraft(null);
        }}
        onBlur={event => {
          const size = event.currentTarget.valueAsNumber;
          setDraft(null);
          if (Number.isFinite(size)) {
            const next = Math.max(limits.min, Math.min(limits.max, Math.round(size)));
            if (next !== value) onChange(next);
          }
        }} />
      px
    </label>
  );
}

function AppearanceRow({ title, children }: {
  title: string;
  children: ReactNode;
}) {
  return (
    <div data-appearance-row className="flex min-h-[52px] flex-wrap items-center justify-between gap-x-4 gap-y-2 py-2">
      <span className="text-sm font-medium text-text-base">{title}</span>
      <div className="ml-auto flex max-w-full flex-wrap items-center justify-end gap-2">{children}</div>
    </div>
  );
}

export function AppearanceThemeSection() {
  const { t, i18n } = useTranslation();
  const zh = i18n.language.startsWith("zh");
  const processMode = useProcessViewMode();
  const { config, activeIsDark, updateThemeDetails } = useTheme();
  const {
    isCustom,
    saveWorkingPalette,
    activeVariant,
    exportTheme,
    importTheme,
    activePalette,
    setMode,
    resetAdvanced,
    state,
    updatePreferences,
  } = useThemeContext();
  const selectTheme = useThemeSweep(config.mode, setMode);

  const [previewPage, setPreviewPage] = useState(1);
  const [copyFeedback, setCopyFeedback] = useState<string | null>(null);
  const interaction = useInteractionPreferences();
  const [expanded, setExpanded] = useState(true);
  const advancedId = useId();
  const prefs = state.preferences;

  const isEditingDark = activeIsDark;
  const activeDetails = isEditingDark ? config.dark : config.light;

  const fgBgRatio = contrastRatio(activePalette.foreground, activePalette.background);
  const contrastLow = fgBgRatio < 4.5;

  const handleSavePreset = () => {
    const name = window.prompt(t("settings.appearance.savePresetPrompt", "输入方案名称"));
    if (name && name.trim()) {
      saveWorkingPalette(activeVariant, name.trim());
    }
  };

  const handleCopyTheme = async () => {
    const share = exportTheme(activeVariant);
    try {
      await navigator.clipboard.writeText(share);
      setCopyFeedback(t("settings.appearance.copied", "已复制"));
    } catch {
      window.prompt(t("settings.appearance.copyManual", "复制以下文本："), share);
    }
    window.setTimeout(() => setCopyFeedback(null), 1500);
  };

  const handleImportTheme = () => {
    const value = window.prompt(t("settings.appearance.importPrompt", "粘贴主题分享字符串"));
    if (!value) return;
    const result = importTheme(value);
    if (!result.ok) {
      window.alert(t("settings.appearance.importFailed", "导入失败：") + (result.error ?? ""));
      return;
    }
    if (result.variant && result.variant !== activeVariant) {
      window.alert(
        t(
          "settings.appearance.importVariantMismatch",
          "该主题属于另一种明暗模式，已保存到自定义方案列表。",
        ),
      );
    }
  };

  return (
    <>
      {/* Section: 主题 */}
      <div data-appearance-part className="mb-5">
        <div data-appearance-part="frame" data-appearance-card className="border border-border-theme rounded-xl shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">

          {/* Header & Preview */}
          <div className="p-5 pb-3">
            <div className="flex flex-wrap gap-3 items-center justify-between mb-3">
              <div>
                <div className="preference-heading">{t("settings.appearance.theme")}</div>
                <div className="sr-only">{t("settings.appearance.themeDesc")}</div>
              </div>
              <SegmentedControl
                options={[
                  {label: t("settings.appearance.light"), value: 'light'},
                  {label: t("settings.appearance.dark"), value: 'dark'},
                  {label: t("settings.appearance.system"), value: 'system'},
                ]}
                value={config.mode}
                onChange={selectTheme}
                indicatorLayoutId="appearance-theme-mode"
              />
            </div>

            {/* Theme Preview Box */}
            <div className="theme-preview" style={{ color: activeDetails.fg, backgroundColor: activeDetails.bg }}>
              <div className="theme-preview-sidebar" aria-hidden>
                <strong><img src="/logo.png" className="size-[18px]" alt="" />DeepAgent</strong>
                <span className="bg-hover-bg"><MessageSquare size={14} />{zh ? "添加主题切换" : "Add theme switch"}</span>
                <span className="text-text-secondary">{zh ? "检查构建结果" : "Check build"}</span>
              </div>
              <div key={previewPage} className="theme-preview-editor">
                {previewPage === 0 ? (
                  <div className="grid gap-3 text-sm">
                    <span className="justify-self-end rounded-xl px-3 py-2" style={{ backgroundColor: `color-mix(in srgb, ${activeDetails.accent} 14%, transparent)` }}>
                      {zh ? "添加主题切换" : "Add theme switch"}
                    </span>
                    <span>{t("settings.appearance.themeDesc")}</span>
                  </div>
                ) : (
                  <div className="flex gap-4 whitespace-pre font-mono text-[13px] leading-6" style={{ color: activeDetails.fg }}>
                    <div className="select-none text-text-secondary" aria-hidden>1<br/>2<br/>3<br/>4</div>
                    <code>{'const theme = {'}<br/><span style={{ color: activeDetails.accent }}>{`  accent: "${activeDetails.accent}",`}</span><br/>{`  contrast: ${activeDetails.contrast}`}<br/>{'}'}</code>
                  </div>
                )}
              </div>
            </div>
            <div className="mt-2 flex h-8 items-center justify-between">
              <Button variant="ghost" size="icon" aria-label="上一张主题预览"
                onClick={() => setPreviewPage(previous => 1 - previous)}><ChevronLeft size={16} /></Button>
              <div className="flex gap-1.5">
                {[0, 1].map(index => <span key={index} className={`size-1.5 rounded-full ${previewPage === index ? "bg-[var(--theme-accent)]" : "bg-text-secondary opacity-30"}`} />)}
              </div>
              <Button variant="ghost" size="icon" aria-label="下一张主题预览"
                onClick={() => setPreviewPage(previous => 1 - previous)}><ChevronRight size={16} /></Button>
            </div>
          </div>

          <div data-appearance-part className="px-5 pb-5">
            <div data-appearance-part>
              <div data-appearance-part className="flex flex-wrap items-center gap-3 pb-3">
                <div className="text-[14px] font-medium text-text-base flex items-center">
                  {isEditingDark ? t("settings.appearance.darkTheme") : t("settings.appearance.lightTheme")}
                </div>
                <ThemePresetMenu variant={activeVariant} />
                <div className="ml-auto flex flex-wrap items-center gap-3">
                  {isCustom && (
                    <button
                      onClick={handleSavePreset}
                      className="preference-action"
                    >
                      {t("settings.appearance.saveAsPreset", "保存为方案")}
                    </button>
                  )}
                  <button
                    onClick={handleImportTheme}
                    className="preference-action"
                  >
                    {t("settings.appearance.import")}
                  </button>
                  <button
                    onClick={handleCopyTheme}
                    className="preference-action"
                  >
                    {copyFeedback ?? t("settings.appearance.copyTheme")}
                  </button>
                </div>
              </div>

              {contrastLow && (
                <div className="px-4 py-2 border-b border-border-theme bg-yellow-50 text-yellow-800 text-[12px] flex items-center">
                  <FontAwesomeIcon icon={["fas", "triangle-exclamation"]} className="mr-2" />
                  {t(
                    "settings.appearance.lowContrastWarning",
                    "前景与背景对比度过低（{{ratio}}:1，建议至少 4.5:1），可能导致文字不可读。",
                    { ratio: fgBgRatio.toFixed(2) },
                  )}
                </div>
              )}

              <div className="theme-preview-colors">
                <ColorPicker key={`${activeVariant}-accent`} label={t("settings.appearance.accentColor")} value={activeDetails.accent}
                  background={activeDetails.bg} onValueChange={accent => updateThemeDetails(isEditingDark, { accent })} />
                <ColorPicker key={`${activeVariant}-bg`} label={t("settings.appearance.background")} value={activeDetails.bg}
                  background={activeDetails.fg} against="foreground" onValueChange={bg => updateThemeDetails(isEditingDark, { bg })} />
                <ColorPicker key={`${activeVariant}-fg`} label={t("settings.appearance.foreground")} value={activeDetails.fg}
                  background={activeDetails.bg} onValueChange={fg => updateThemeDetails(isEditingDark, { fg })} />
              </div>

            </div>
          </div>
        </div>
      </div>

      {/* 其他 UI 选项 */}
      <h2 className="preference-heading mb-3">字体与显示</h2>
      <div data-appearance-part data-appearance-card className="preference-card">
        <div className="flex items-center justify-between gap-3 py-3.5">
          <div className="text-sm font-medium text-text-base">{t("settings.appearance.uiFont")}</div>
          <FontSelect kind="ui" label={t("settings.appearance.uiFont")} value={activeDetails.uiFont}
            onChange={uiFont => updateThemeDetails(isEditingDark, { uiFont })} />
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
          <div className="text-[14px] font-medium text-text-base">{t("settings.appearance.reasoning.title")}</div>
          <SegmentedControl
            options={processModes.map(value => ({ value, label: t(`settings.appearance.reasoning.${value}`) }))}
            value={processMode}
            onChange={setProcessViewMode}
          />
        </div>
      </div>

      <section data-appearance-advanced data-appearance-part>
        <div data-appearance-heading className="flex items-center justify-between gap-2 py-3 text-text-secondary">
          <h2>
            <button type="button" aria-expanded={expanded} aria-controls={advancedId}
              className="flex items-center gap-1.5 py-1 text-sm font-semibold hover:text-text-base"
              onClick={() => setExpanded(value => !value)}>
              {t("settings.appearance.advanced")}
              <ChevronDown className={`size-4 transition-transform ${expanded ? "" : "-rotate-90"}`} aria-hidden="true" />
            </button>
          </h2>
          <button type="button" className="py-1 text-[0.8125rem] hover:text-text-base"
            onClick={() => { resetAdvanced(); setInteractionPreferences(defaultInteractions); }}>
            {t("settings.appearance.reset")}
          </button>
        </div>
        <div id={advancedId} hidden={!expanded} className="space-y-3">
          <div className="divide-y divide-border-theme border-t border-border-theme">
            {(["uiFontSize", "codeFontSize"] as const).map(key => (
              <AppearanceRow key={key} title={t(`settings.appearance.${key}`)}>
                <FontSizeField label={t(`settings.appearance.${key}`)} value={prefs[key]} limits={FONT_SIZE_LIMITS[key]}
                  onChange={size => updatePreferences({ [key]: size })} />
              </AppearanceRow>
            ))}
          </div>
          <div className="divide-y divide-border-theme">
            <AppearanceRow title={t("settings.appearance.reduceMotion")}>
              <SegmentedControl options={[
                { label: t("settings.appearance.system"), value: "system" },
                { label: t("settings.appearance.on"), value: "on" },
                { label: t("settings.appearance.off"), value: "off" },
              ]} value={interaction.reduceMotion} onChange={reduceMotion => setInteractionPreferences({ reduceMotion })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.separateThemeModes")}>
              <Switch aria-label={t("settings.appearance.separateThemeModes")} checked={prefs.separateThemeModes}
                onCheckedChange={separateThemeModes => updatePreferences({ separateThemeModes })} />
            </AppearanceRow>
          </div>
          <div className="divide-y divide-border-theme">
            <AppearanceRow title={t("settings.appearance.uiFontStyle")}>
              <FontStyleSelect value={prefs.uiFontStyle} label={t("settings.appearance.uiFontStyle")}
                onChange={uiFontStyle => updatePreferences({ uiFontStyle })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.contentFont")}>
              <FontSelect kind="ui" label={t("settings.appearance.contentFont")} value={prefs.contentFont}
                inherit={{ active: prefs.contentFontSameAsUi, select: () => updatePreferences({ contentFontSameAsUi: true }) }}
                onChange={contentFont => updatePreferences({ contentFont, contentFontSameAsUi: false })} />
              <FontStyleSelect value={prefs.contentFontSameAsUi ? prefs.uiFontStyle : prefs.contentFontStyle}
                disabled={prefs.contentFontSameAsUi} label={t("settings.appearance.contentFontStyle")}
                onChange={contentFontStyle => updatePreferences({ contentFontStyle })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.codeFont")}>
              <FontSelect kind="code" label={t("settings.appearance.codeFont")} value={activeDetails.codeFont}
                onChange={codeFont => updateThemeDetails(isEditingDark, { codeFont })} />
              <FontStyleSelect value={prefs.codeFontStyle} label={t("settings.appearance.codeFontStyle")}
                onChange={codeFontStyle => updatePreferences({ codeFontStyle })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.translucentSidebar")}>
              <Switch aria-label={t("settings.appearance.translucentSidebar")} checked={activeDetails.translucentSidebar}
                onCheckedChange={translucentSidebar => updateThemeDetails(isEditingDark, { translucentSidebar })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.contrast")}>
              <Slider min={0} max={100} value={[activeDetails.contrast]} className="w-40 appearance-contrast-slider"
                thumbProps={{ "aria-label": t("settings.appearance.contrast") }}
                onValueChange={([contrast]) => updateThemeDetails(isEditingDark, { contrast })} />
              <span className="w-7 text-right text-[13px] tabular-nums">{activeDetails.contrast}</span>
            </AppearanceRow>
          </div>
          <div className="divide-y divide-border-theme">
            <AppearanceRow title={t("settings.appearance.streamerMode")}>
              <Switch aria-label={t("settings.appearance.streamerMode")} checked={interaction.streamerMode}
                onCheckedChange={streamerMode => setInteractionPreferences({ streamerMode })} />
            </AppearanceRow>
            <AppearanceRow title={t("settings.appearance.diffMarkers")}>
              <SegmentedControl options={[{ label: t("settings.appearance.color"), value: "color" }, { label: "+/-", value: "symbols" }]}
                value={interaction.diffMarker} onChange={diffMarker => setInteractionPreferences({ diffMarker })} />
            </AppearanceRow>
            {(["usePointerCursor", "spellCheck"] as const).map(key => {
              const setting = key === "usePointerCursor" ? "pointerCursor" : key;
              return (
                <AppearanceRow key={key} title={t(`settings.appearance.${key}`)}>
                  <Switch aria-label={t(`settings.appearance.${key}`)} checked={interaction[setting]}
                    onCheckedChange={checked => setInteractionPreferences({ [setting]: checked })} />
                </AppearanceRow>
              );
            })}
          </div>
        </div>
      </section>
    </>
  );
}
