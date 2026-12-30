import { Bug } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Switch } from "../shadcn/arc/switch";
import {
  readProjectMapDebugButtonVisible,
  writeProjectMapDebugButtonVisible,
  writeProjectMapDebugEnabled,
} from "../project-map/ProjectMapDebugView";

export function ProjectMapDebugSettings() {
  const { t } = useTranslation();
  const [buttonVisible, setButtonVisible] = useState(() => readProjectMapDebugButtonVisible());

  const updateButtonVisible = (next: boolean) => {
    setButtonVisible(next);
    writeProjectMapDebugButtonVisible(next);
    if (!next) {
      writeProjectMapDebugEnabled(false);
    }
  };

  useEffect(() => {
    const onDebugButtonVisibleChanged = (event: Event) => {
      setButtonVisible(Boolean((event as CustomEvent<boolean>).detail));
    };
    window.addEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
    return () => window.removeEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
  }, []);

  return (
    <section className="preference-block">
      <header className="space-y-1">
        <h1 className="text-2xl font-semibold text-text-base">{t("settings.projectMapDebug.title")}</h1>
      </header>

      <div>
        <h2 className="preference-heading mb-3">{t("settings.projectMapDebug.section")}</h2>
        <div className="preference-card">
          <div className="flex items-center gap-3.5 py-3.5">
            <span className="grid size-10 shrink-0 place-items-center rounded-[14px] bg-hover-bg text-text-secondary">
              <Bug size={18} aria-hidden />
            </span>
            <div className="min-w-0 flex-1">
              <label htmlFor="project-map-debug" className="text-[15px] leading-[22px] font-medium text-text-base">{t("settings.projectMapDebug.showButton")}</label>
              <p className="mt-1 text-[13px] leading-[18px] text-text-secondary">{t("settings.projectMapDebug.showButtonDesc")}</p>
            </div>
            <Switch id="project-map-debug" checked={buttonVisible} onCheckedChange={updateButtonVisible} aria-label={t("settings.projectMapDebug.showButtonAria")} />
          </div>
        </div>
      </div>
    </section>
  );
}
