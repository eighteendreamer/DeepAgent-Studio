import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { loadNotificationSettings, saveNotificationSettings, type NotificationSettings } from "../../desktopSettingsApi";
import { message } from "../message";
import { NotificationSwitch } from "./NotificationSwitch";
import { popupEase, prefersReducedMotion } from "../ui/springMotion";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";

const completionOptions = ["always", "unfocused", "never"] as const;

export function NotificationSettingsSection() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<NotificationSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const completion = settings?.completion;
  const previous = useRef(completion);
  useLayoutEffect(() => {
    const changed = previous.current !== undefined && previous.current !== completion;
    previous.current = completion;
    if (!changed || prefersReducedMotion()) return;
    const motion = trigger.current?.querySelector("span")?.animate([
      { opacity: .78, transform: "translateY(9px)" }, { opacity: 1, transform: "none" },
    ], { duration: 256, easing: popupEase });
    return () => motion?.cancel();
  }, [completion]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    loadNotificationSettings().then(value => { if (live) setSettings(value); })
      .catch(e => { if (live) setError(String(e)); });
    return () => { live = false; };
  }, []);
  const update = async (patch: Partial<NotificationSettings>) => {
    if (!settings || saving) return;
    setSaving(true);
    try { setSettings(await saveNotificationSettings({ ...settings, ...patch })); setError(null); }
    catch (e) { message.error(`${t("settings.general.notifications.saveFailed")}: ${String(e)}`); }
    finally { setSaving(false); }
  };
  return <section className="mb-12 max-w-[700px]" aria-label={t("settings.general.notifications.title")}>
    <h2 className="mb-4 text-[15px] font-medium text-text-base">{t("settings.general.notifications.title")}</h2>
    {error && <p className="mb-3 text-[12px] text-red-600" role="status">{error}</p>}
    <div className="preference-card preference-control-list" aria-busy={saving}>
      <div className="preference-row justify-between">
        <div><div className="mb-1 text-[14px] font-medium">{t("settings.general.notifications.turnDone")}</div><div className="text-[12px] text-text-secondary">{t("settings.general.notifications.turnDoneDesc")}</div></div>
        <Select value={settings?.completion ?? "unfocused"} onValueChange={value => void update({ completion: value as NotificationSettings["completion"] })}>
          <SelectTrigger ref={trigger} disabled={!settings || saving} aria-label={t("settings.general.notifications.turnDone")} className="notification-trigger preference-field"><SelectValue placeholder={t("settings.general.notifications." + (settings?.completion ?? "unfocused"))} /></SelectTrigger>
          <SelectContent reveal="notification">
            {completionOptions.map(value =>
              <SelectItem key={value} value={value}>{t("settings.general.notifications." + value)}</SelectItem>)}
          </SelectContent>
        </Select>
      </div>
      {(["permission", "issue"] as const).map(key => <div key={key} className="preference-row justify-between">
        <div><div className="mb-1 text-[14px] font-medium">{t("settings.general.notifications." + key)}</div><div className="text-[12px] text-text-secondary">{t("settings.general.notifications." + key + "Desc")}</div></div>
        <NotificationSwitch aria-label={t("settings.general.notifications." + key)} disabled={!settings || saving} checked={settings?.[key] ?? false} onCheckedChange={value => update({ [key]: value })} />
      </div>)}
    </div>
  </section>;
}
