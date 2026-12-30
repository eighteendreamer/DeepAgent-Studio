import { useTranslation } from "react-i18next";
import { useTheme, type ThemeMode } from "../../../../hooks/useTheme";
import { Sun, Moon, Monitor } from "lucide-react";
import { TEXT_PRIMARY, TEXT_SECONDARY, TEXT_MUTED, BORDER_COLOR, CARD_BG, ACCENT } from "../CanvasSettingsDialog";

interface ThemeOption {
  mode: ThemeMode;
  labelKey: string;
  Icon: typeof Sun;
}

const THEME_OPTIONS: ThemeOption[] = [
  { mode: "light", labelKey: "settings.appearance.light", Icon: Sun },
  { mode: "dark", labelKey: "settings.appearance.dark", Icon: Moon },
  { mode: "system", labelKey: "canvas.theme.followSystem", Icon: Monitor },
];

export function ThemeSettingsTab() {
  const { t } = useTranslation();
  const { config, switchTheme } = useTheme();

  return (
    <>
      <h2 className="text-xl font-semibold mb-1.5" style={{ color: TEXT_PRIMARY }}>
        {t("settings.appearance.theme")}
      </h2>
      <p className="text-xs mb-[18px]" style={{ color: TEXT_MUTED }}>
        {t("canvas.theme.description")}
      </p>

      <div className="space-y-3">
        {THEME_OPTIONS.map(({ mode, labelKey, Icon }) => {
          const active = config.mode === mode;
          return (
            <button
              key={mode}
              onClick={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                switchTheme(mode, { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
              }}
              aria-pressed={active}
              className="w-full min-h-[68px] flex items-center gap-3 rounded-2xl border px-4 py-3 text-left transition-colors"
              style={{
                borderColor: active ? ACCENT : BORDER_COLOR,
                background: active ? "var(--wf-accent-soft)" : CARD_BG,
              }}
            >
              <Icon
                size={18}
                strokeWidth={1.8}
                style={{ color: active ? ACCENT : TEXT_SECONDARY }}
              />
              <div className="flex-1">
                <div className="text-sm font-medium" style={{ color: TEXT_PRIMARY }}>
                  {t(labelKey)}
                </div>
                <div className="text-xs" style={{ color: TEXT_MUTED }}>
                  {t(`canvas.theme.${mode}`)}
                </div>
              </div>
              {active && (
                <div
                  className="rounded-full px-2.5 py-1 text-xs font-medium"
                  style={{ background: "var(--wf-accent-soft)", color: "var(--wf-accent-text)" }}
                >
                  {t("canvas.theme.current")}
                </div>
              )}
            </button>
          );
        })}
      </div>
    </>
  );
}
