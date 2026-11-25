import { useTranslation } from "react-i18next";
import { useState } from "react";
import { getShortcutsData } from "./shortcutsData";
import { isAppShortcut } from "../../keyboardShortcutDefaults";
import { saveKeyboardBinding, useKeyboardBindings } from "../../keyboardShortcuts";
import { ShortcutRecorder, usePlatform } from "../shadcn/arc/shortcut-recorder";
import { Input } from "../shadcn/input";
import { HoverInfo } from "../ui/HoverInfo";
import { message } from "../message";

export function ShortcutsSettings() {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const { slotsFor } = useKeyboardBindings();
  const platform = usePlatform();
  const shortcuts = getShortcutsData(t);
  const query = search.trim().toLowerCase();
  const filteredShortcuts = shortcuts.filter(item =>
    [item.name, item.desc, ...slotsFor(item.id)].join(" ").toLowerCase().includes(query)
  );

  return <div className="max-w-[800px] pb-12" data-shortcut-settings>
    <h1 className="mb-5 text-2xl font-semibold text-text-base">{t("settings.shortcuts.title")}</h1>
    <Input type="search" aria-label={t("settings.shortcuts.searchPlaceholder")}
      placeholder={t("settings.shortcuts.searchPlaceholder")} className="mb-3 h-9"
      value={search} onChange={event => setSearch(event.target.value)} />
    <div className="rounded-xl border border-border-theme bg-elevated-bg" data-app-surface="card">
      <div className="grid grid-cols-[minmax(0,1fr)_minmax(220px,1fr)] items-center gap-3 border-b border-border-theme px-3 py-2 text-xs font-medium text-text-secondary">
        <span>{t("settings.shortcuts.command")}</span><span>{t("settings.shortcuts.keybinding")}</span>
      </div>
      {filteredShortcuts.map(item => {
        const enabled = isAppShortcut(item.id);
        const slots = slotsFor(item.id);
        return <div key={item.id} data-shortcut-command={item.id}
          className="grid min-h-11 grid-cols-[minmax(0,1fr)_minmax(220px,1fr)] items-center gap-3 border-b border-border-theme px-3 py-1.5 last:border-b-0">
          <span className="min-w-0 text-[13px] font-medium text-text-base">{item.name}</span>
          <HoverInfo content={enabled ? "点击录入快捷键" : "此命令尚未接入快捷键执行"}>
            <div className="flex min-w-0 flex-wrap items-start gap-1.5">
              {slots.map((key, index) => <ShortcutRecorder key={index} hideLabel label={item.name + (slots.length > 1 ? " " + (index + 1) : "")}
                value={key} resetValue={item.keys[index] ?? null} disabled={!enabled} platform={platform}
                placeholder={t("settings.shortcuts.unassigned")} className="min-w-0 max-w-full"
                bindings={shortcuts.filter(other => isAppShortcut(other.id)).flatMap(other =>
                  slotsFor(other.id).flatMap((shortcut, otherIndex) => shortcut && !(other.id === item.id && otherIndex === index)
                    ? [{ shortcut, label: other.name }] : []))}
                onValueChange={value => {
                  if (!isAppShortcut(item.id)) return;
                  try { saveKeyboardBinding(item.id, index, value, platform); }
                  catch (error) { message.error("保存快捷键失败：" + String(error)); }
                }} />)}
            </div>
          </HoverInfo>
        </div>;
      })}
      {filteredShortcuts.length === 0 && <div className="px-3 py-6 text-center text-[13px] text-text-secondary">{t("settings.shortcuts.noShortcuts")}</div>}
    </div>
  </div>;
}
