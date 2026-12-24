import { useState, type ReactNode } from "react";
import {
  Check,
  ChevronDown,
  Copy,
  Monitor,
  Moon,
  Palette,
  Save,
  Sun,
  Upload,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useTheme } from "../../hooks/useTheme";
import { useThemeContext } from "../../theme/ThemeProvider";
import { contrastRatio } from "../../theme/colorUtils";
import { FONT_OPTIONS, resolveFont, type FontId, type FontKind } from "../../theme/themeFonts";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { ColorPicker } from "../shadcn/arc/color-picker";
import { useThemeSweep } from "../liquid-glass/use-theme-sweep";
import { ThemePresetMenu } from "./ThemePresetMenu";
import { processModes, setProcessViewMode, useProcessViewMode } from "../chat-timeline/processViewMode";

function ToggleSwitch({ checked, onChange, label }: { checked: boolean; onChange: () => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      onClick={onChange}
      className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${
        checked ? "bg-blue-500" : "bg-ui-tint-strong"
      }`}
    >
      <span className={`absolute top-0.5 size-4 rounded-full bg-white shadow-sm transition-transform ${
        checked ? "translate-x-4" : "translate-x-0.5"
      }`} />
    </button>
  );
}

function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  indicatorLayoutId,
}: {
  options: { label: ReactNode; value: T }[];
  value: T;
  onChange: (value: T, control: HTMLButtonElement) => void;
  indicatorLayoutId?: string;
}) {
  return (
    <div
      className="inline-flex items-center rounded-xl bg-ui-tint p-1"
      data-sweep-keep={indicatorLayoutId ? "" : undefined}
    >
      {options.map(option => {
        const selected = value === option.value;
        return (
          <button
            type="button"
            key={option.value}
            aria-pressed={selected}
            onClick={event => onChange(option.value, event.currentTarget)}
            className={`relative inline-flex h-7 items-center justify-center gap-1.5 rounded-lg px-3 text-xs font-medium transition-colors ${
              selected
                ? "bg-elevated-bg text-text-base shadow-[0_1px_2px_rgba(0,0,0,0.12)]"
                : "text-text-secondary hover:text-text-base"
            }`}
          >
            {option.label}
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
}: {
  kind: K;
  value: FontId<K>;
  label: string;
  onChange: (value: FontId<K>) => void;
}) {
  const { t } = useTranslation();
  const systemLabel = t("settings.appearance.system");
  return (
    <Select value={value} onValueChange={id => onChange(resolveFont(kind, id).id)}>
      <SelectTrigger aria-label={label} className="h-8 w-[190px] max-w-[48%] rounded-lg text-xs">
        <SelectValue placeholder={resolveFont(kind, value).label || systemLabel} />
      </SelectTrigger>
      <SelectContent align="end">
        {FONT_OPTIONS[kind].map(option => (
          <SelectItem key={option.id} value={option.id}>{option.label || systemLabel}</SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function AppearanceRow({
  title,
  description,
  children,
  last = false,
}: {
  title: string;
  description?: string;
  children: ReactNode;
  last?: boolean;
}) {
  return (
    <div className={`flex min-h-[68px] items-center justify-between gap-8 px-5 py-3.5 ${
      last ? "" : "border-b border-border-theme"
    }`}>
      <div className="min-w-0">
        <div className="text-sm font-medium text-text-base">{title}</div>
        {description && <div className="mt-1 text-xs leading-5 text-text-secondary">{description}</div>}
      </div>
      <div className="flex shrink-0 items-center justify-end">{children}</div>
    </div>
  );
}

function ThemePreview({
  background,
  foreground,
  accent,
  selected,
  label,
  onClick,
}: {
  background: string;
  foreground: string;
  accent: string;
  selected: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={selected}
      onClick={onClick}
      className={`group relative overflow-hidden rounded-xl border text-left transition ${
        selected ? "border-blue-500 ring-2 ring-blue-500/20" : "border-border-theme hover:border-text-secondary"
      }`}
      style={{ backgroundColor: background, color: foreground }}
    >
      <div className="flex h-[92px]">
        <div className="w-1/4 border-r border-black/10 p-2">
          <div className="mb-2 h-1.5 w-8 rounded-full opacity-50" style={{ backgroundColor: accent }} />
          <div className="space-y-1.5 opacity-60">
            <div className="h-1 w-full rounded-full bg-current" />
            <div className="h-1 w-3/4 rounded-full bg-current" />
            <div className="h-1 w-5/6 rounded-full bg-current" />
          </div>
        </div>
        <div className="flex-1 p-2.5">
          <div className="mb-2 h-1.5 w-10 rounded-full opacity-40" style={{ backgroundColor: accent }} />
          <div className="space-y-2">
            <div className="h-1.5 w-4/5 rounded-full bg-current opacity-60" />
            <div className="h-1.5 w-2/3 rounded-full bg-current opacity-30" />
            <div className="h-5 rounded-md border border-current opacity-20" />
          </div>
        </div>
      </div>
      {selected && (
        <span className="absolute right-2 top-2 flex size-5 items-center justify-center rounded-full bg-blue-500 text-white">
          <Check className="size-3.5" aria-hidden="true" />
        </span>
      )}
    </button>
  );
}

export function AppearanceThemeSection() {
  const { t } = useTranslation();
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
  } = useThemeContext();
  const selectTheme = useThemeSweep(config.mode, setMode);

  const [reduceMotion, setReduceMotion] = useState("system");
  const [diffMarker, setDiffMarker] = useState("color");
  const [pointerCursor, setPointerCursor] = useState(false);
  const [copyFeedback, setCopyFeedback] = useState<string | null>(null);

  const isEditingDark = activeIsDark;
  const activeDetails = isEditingDark ? config.dark : config.light;
  const fgBgRatio = contrastRatio(activePalette.foreground, activePalette.background);
  const contrastLow = fgBgRatio < 4.5;

  const handleSavePreset = () => {
    const name = window.prompt(t("settings.appearance.savePresetPrompt", "输入方案名称"));
    if (name && name.trim()) saveWorkingPalette(activeVariant, name.trim());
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
      window.alert(t(
        "settings.appearance.importVariantMismatch",
        "该主题属于另一种明暗模式，已保存到自定义方案列表。",
      ));
    }
  };

  const applyThemeMode = (mode: "light" | "dark" | "system") => {
    setMode(mode);
  };

  return (
    <div className="space-y-5">
      <section data-appearance-part data-appearance-card className="overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-[0_1px_2px_rgba(0,0,0,0.03)]">
        <div className="border-b border-border-theme p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div>
              <h2 className="text-base font-semibold text-text-base">
                {t("settings.appearance.visualStyle", "视觉风格")}
              </h2>
              <p className="mt-1 text-sm text-text-secondary">
                {t("settings.appearance.visualStyleDesc", "选择应用中显示的颜色和字体")}
              </p>
            </div>
            <SegmentedControl
              options={[
                { label: <><Sun className="size-3.5" aria-hidden="true" />{t("settings.appearance.light")}</>, value: "light" },
                { label: <><Moon className="size-3.5" aria-hidden="true" />{t("settings.appearance.dark")}</>, value: "dark" },
                { label: <><Monitor className="size-3.5" aria-hidden="true" />{t("settings.appearance.system")}</>, value: "system" },
              ]}
              value={config.mode}
              onChange={(value, control) => void selectTheme(value, control)}
              indicatorLayoutId="appearance-theme-mode"
            />
          </div>
          <div className="mt-5 grid grid-cols-3 gap-3">
            <ThemePreview
              background={config.light.bg}
              foreground={config.light.fg}
              accent={config.light.accent}
              selected={config.mode === "light"}
              label={t("settings.appearance.light")}
              onClick={() => applyThemeMode("light")}
            />
            <ThemePreview
              background={config.dark.bg}
              foreground={config.dark.fg}
              accent={config.dark.accent}
              selected={config.mode === "dark"}
              label={t("settings.appearance.dark")}
              onClick={() => applyThemeMode("dark")}
            />
            <ThemePreview
              background={activeDetails.bg}
              foreground={activeDetails.fg}
              accent={activeDetails.accent}
              selected={config.mode === "system"}
              label={t("settings.appearance.system")}
              onClick={() => applyThemeMode("system")}
            />
          </div>
        </div>

        <div className="divide-y divide-border-theme">
          <AppearanceRow
            title={t("settings.appearance.theme", "主题")}
            description={t("settings.appearance.themeDesc", "使用浅色、深色，或匹配系统设置")}
          >
            <div className="flex items-center gap-1.5">
              {isCustom && (
                <button type="button" onClick={handleSavePreset} className="rounded-lg p-2 text-text-secondary hover:bg-ui-tint hover:text-text-base" aria-label={t("settings.appearance.saveAsPreset", "保存为方案")}>
                  <Save className="size-4" aria-hidden="true" />
                </button>
              )}
              <button type="button" onClick={handleImportTheme} className="rounded-lg p-2 text-text-secondary hover:bg-ui-tint hover:text-text-base" aria-label={t("settings.appearance.import", "导入")}>
                <Upload className="size-4" aria-hidden="true" />
              </button>
              <button type="button" onClick={() => void handleCopyTheme()} className="rounded-lg p-2 text-text-secondary hover:bg-ui-tint hover:text-text-base" aria-label={copyFeedback ?? t("settings.appearance.copyTheme", "复制主题")}>
                {copyFeedback ? <Check className="size-4 text-emerald-500" aria-hidden="true" /> : <Copy className="size-4" aria-hidden="true" />}
              </button>
              <ThemePresetMenu variant={activeVariant} />
            </div>
          </AppearanceRow>
          {contrastLow && (
            <div className="flex items-center gap-2 bg-amber-50 px-5 py-3 text-xs text-amber-800 dark:bg-amber-950/20 dark:text-amber-200" role="alert">
              <Palette className="size-4 shrink-0" aria-hidden="true" />
              {t(
                "settings.appearance.lowContrastWarning",
                "前景与背景对比度过低（{{ratio}}:1，建议至少 4.5:1），可能导致文字不可读。",
                { ratio: fgBgRatio.toFixed(2) },
              )}
            </div>
          )}
          <AppearanceRow title={t("settings.appearance.accentColor")} description={t("settings.appearance.accentColorDesc", "设置高亮和选中控件的颜色")}>
            <ColorPicker key={`${activeVariant}-accent`} label={t("settings.appearance.accentColor")} value={activeDetails.accent}
              background={activeDetails.bg} onValueChange={accent => updateThemeDetails(isEditingDark, { accent })} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.background")} description={t("settings.appearance.backgroundDesc", "设置应用内容的背景颜色")}>
            <ColorPicker key={`${activeVariant}-bg`} label={t("settings.appearance.background")} value={activeDetails.bg}
              background={activeDetails.bg} onValueChange={bg => updateThemeDetails(isEditingDark, { bg })} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.foreground")} description={t("settings.appearance.foregroundDesc", "设置主要文本的颜色")}>
            <ColorPicker key={`${activeVariant}-fg`} label={t("settings.appearance.foreground")} value={activeDetails.fg}
              background={activeDetails.bg} onValueChange={fg => updateThemeDetails(isEditingDark, { fg })} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.uiFont")} description={t("settings.appearance.uiFontDesc", "设置菜单和控件使用的字体")}>
            <FontSelect kind="ui" label={t("settings.appearance.uiFont")} value={activeDetails.uiFont}
              onChange={uiFont => updateThemeDetails(isEditingDark, { uiFont })} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.codeFont")} description={t("settings.appearance.codeFontDesc", "设置代码和差异视图使用的字体")} last>
            <FontSelect kind="code" label={t("settings.appearance.codeFont")} value={activeDetails.codeFont}
              onChange={codeFont => updateThemeDetails(isEditingDark, { codeFont })} />
          </AppearanceRow>
        </div>
      </section>

      <section data-appearance-part data-appearance-card className="overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-[0_1px_2px_rgba(0,0,0,0.03)]">
        <div className="flex items-center justify-between border-b border-border-theme px-5 py-4">
          <div>
            <h2 className="text-base font-semibold text-text-base">{t("settings.appearance.interface", "界面")}</h2>
            <p className="mt-1 text-sm text-text-secondary">{t("settings.appearance.interfaceDesc", "调整工作区中的交互和信息显示方式")}</p>
          </div>
        </div>
        <div className="divide-y divide-border-theme">
          <AppearanceRow title={t("settings.appearance.reasoning.title")} description={t("settings.appearance.reasoningDesc", "控制思考过程在对话中的显示密度")}>
            <SegmentedControl
              options={processModes.map(value => ({ value, label: t(`settings.appearance.reasoning.${value}`) }))}
              value={processMode}
              onChange={setProcessViewMode}
            />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.translucentSidebar")} description={t("settings.appearance.translucentSidebarDesc", "让背景透过侧边栏显示")}>
            <ToggleSwitch label={t("settings.appearance.translucentSidebar")} checked={activeDetails.translucentSidebar}
              onChange={() => updateThemeDetails(isEditingDark, { translucentSidebar: !activeDetails.translucentSidebar })} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.usePointerCursor")} description={t("settings.appearance.usePointerCursorDesc")}>
            <ToggleSwitch label={t("settings.appearance.usePointerCursor")} checked={pointerCursor} onChange={() => setPointerCursor(!pointerCursor)} />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.reduceMotion")} description={t("settings.appearance.reduceMotionDesc")}>
            <SegmentedControl
              options={[
                { label: t("settings.appearance.system"), value: "system" },
                { label: t("settings.appearance.on"), value: "on" },
                { label: t("settings.appearance.off"), value: "off" },
              ]}
              value={reduceMotion}
              onChange={value => setReduceMotion(value)}
            />
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.diffMarkers")} description={t("settings.appearance.diffMarkersDesc")} last>
            <SegmentedControl
              options={[
                { label: t("settings.appearance.color"), value: "color" },
                { label: "+/-", value: "symbols" },
              ]}
              value={diffMarker}
              onChange={value => setDiffMarker(value)}
            />
          </AppearanceRow>
        </div>
      </section>

      <details className="group overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-[0_1px_2px_rgba(0,0,0,0.03)]">
        <summary className="flex cursor-pointer list-none items-center justify-between px-5 py-4 text-sm font-semibold text-text-base [&::-webkit-details-marker]:hidden">
          <span>{t("settings.appearance.advanced", "高级")}</span>
          <ChevronDown className="size-4 text-text-secondary transition-transform group-open:rotate-180" aria-hidden="true" />
        </summary>
        <div className="divide-y divide-border-theme border-t border-border-theme">
          <AppearanceRow title={t("settings.appearance.uiFontSize")} description={t("settings.appearance.uiFontSizeDesc")}>
            <div className="flex items-center gap-2 text-xs text-text-secondary"><span className="rounded-lg border border-border-theme bg-ui-tint px-3 py-1.5 text-text-base">14</span>px</div>
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.codeFontSize")} description={t("settings.appearance.codeFontSizeDesc")}>
            <div className="flex items-center gap-2 text-xs text-text-secondary"><span className="rounded-lg border border-border-theme bg-ui-tint px-3 py-1.5 text-text-base">12</span>px</div>
          </AppearanceRow>
          <AppearanceRow title={t("settings.appearance.contrast")} description={t("settings.appearance.contrastDesc", "调整文字和控件与背景的对比度")} last>
            <div className="flex items-center gap-3">
              <input type="range" min="0" max="100" value={activeDetails.contrast}
                onChange={event => updateThemeDetails(isEditingDark, { contrast: Number(event.target.value) })}
                className="w-32 accent-text-base" aria-label={t("settings.appearance.contrast")} />
              <span className="w-7 text-right text-xs tabular-nums text-text-secondary">{activeDetails.contrast}</span>
            </div>
          </AppearanceRow>
        </div>
      </details>
    </div>
  );
}
