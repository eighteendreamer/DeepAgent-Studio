import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { loadNotificationSettings, saveNotificationSettings, type NotificationSettings } from "../../desktopSettingsApi";
import { message } from "../message";
import { Switch } from "../shadcn/switch";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";

export function NotificationSettingsSection() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<NotificationSettings | null>(null);
  const [saving, setSaving] = useState(false);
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
    catch (e) { message.error("通知设置保存失败：" + String(e)); }
    finally { setSaving(false); }
  };
  return <section className="mb-12 max-w-[700px]" aria-label={t("settings.general.notifications.title")}>
    <h2 className="mb-4 text-[15px] font-medium text-text-base">{t("settings.general.notifications.title")}</h2>
    {error && <p className="mb-3 text-[12px] text-red-600" role="status">{error}</p>}
    <div className="overflow-hidden rounded-xl border border-border-theme bg-white">
      <div className="flex items-center justify-between gap-4 border-b border-border-theme p-4">
        <div><div className="mb-1 text-[14px] font-medium">{t("settings.general.notifications.turnDone")}</div><div className="text-[12px] text-text-secondary">设置 DeepAgent 完成任务时的提醒</div></div>
        <Select value={settings?.completion ?? "unfocused"} onValueChange={value => void update({ completion: value as NotificationSettings["completion"] })}>
          <SelectTrigger disabled={!settings || saving} aria-label={t("settings.general.notifications.turnDone")} className="w-[200px]"><SelectValue placeholder={t("settings.general.notifications." + (settings?.completion ?? "unfocused"))} /></SelectTrigger>
          <SelectContent>{(["always", "unfocused", "never"] as const).map(value => <SelectItem key={value} value={value}>{t("settings.general.notifications." + value)}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      {(["permission", "issue"] as const).map((key, index) => <div key={key} className={`flex items-center justify-between gap-4 p-4 ${index === 0 ? "border-b border-border-theme" : ""}`}>
        <div><div className="mb-1 text-[14px] font-medium">{t("settings.general.notifications." + key)}</div><div className="text-[12px] text-text-secondary">{t("settings.general.notifications." + key + "Desc")}</div></div>
        <Switch aria-label={t("settings.general.notifications." + key)} disabled={!settings || saving} checked={settings?.[key] ?? false} onCheckedChange={value => void update({ [key]: value })} />
      </div>)}
    </div>
  </section>;
}
