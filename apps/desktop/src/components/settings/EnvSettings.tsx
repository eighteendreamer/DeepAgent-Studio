import { useTranslation } from "react-i18next";

export function EnvSettings() {
  const { t } = useTranslation();

  return (
    <div className="mb-10 w-full">
      <h1 className="mb-1 text-2xl font-semibold text-text-base">
        {t("settings.env.title")}
      </h1>
      <div className="text-[13px] text-text-secondary">
        {t("settings.env.desc1")}
      </div>
    </div>
  );
}
