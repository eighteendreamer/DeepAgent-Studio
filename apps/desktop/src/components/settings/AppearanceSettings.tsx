import { useTranslation } from "react-i18next";
import { AppearanceThemeSection } from "./AppearanceThemeSection";
import { AppearanceBackgroundSection } from "./AppearanceBackgroundSection";

export function AppearanceSettings() {
  const { t } = useTranslation();

  return (
    <div data-appearance-group className="space-y-7">
      <header className="space-y-1">
        <h1 className="text-2xl font-semibold tracking-tight text-text-base">{t("settings.appearance.title")}</h1>
        <p className="text-sm text-text-secondary">
          {t("settings.appearance.pageDescription", "选择应用中显示的颜色、字体和界面行为")}
        </p>
      </header>
      <div className="space-y-5">
        <AppearanceBackgroundSection />
        <AppearanceThemeSection />
      </div>
    </div>
  );
}
