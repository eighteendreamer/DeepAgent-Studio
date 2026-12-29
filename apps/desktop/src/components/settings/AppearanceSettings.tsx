import { useTranslation } from "react-i18next";
import { AppearanceThemeSection } from "./AppearanceThemeSection";
import { AppearanceBackgroundSection } from "./AppearanceBackgroundSection";
import type { SettingsCategoryProps } from "./settingsCategories";

export function AppearanceSettings({ contextUsage }: SettingsCategoryProps) {
  const { t } = useTranslation();

  return (
    <div data-appearance-group className="space-y-5">
      <h1 className="text-2xl font-semibold tracking-tight text-text-base">{t("settings.appearance.title")}</h1>
      <div className="space-y-5">
        <AppearanceBackgroundSection />
        <AppearanceThemeSection contextUsage={contextUsage} />
      </div>
    </div>
  );
}
