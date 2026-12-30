import { useTranslation } from "react-i18next";
import { useState } from "react";
import { getShortcutsData } from "./shortcutsData";
import { saveKeyboardBinding, useKeyboardBindings } from "../../keyboardShortcuts";
import { ShortcutRecorder, formatShortcut } from "../shadcn/arc/shortcut-recorder";
import { Input } from "../shadcn/input";
import { Search } from "lucide-react";
import { message } from "../message";

export function ShortcutsSettings() {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const { slotsFor, platform } = useKeyboardBindings();
  const shortcuts = getShortcutsData(t);
  const query = search.trim().toLowerCase();
  const filteredShortcuts = shortcuts.filter(item =>
    [item.name, item.desc, ...slotsFor(item.id).map(key => key && `${key} ${formatShortcut(key, platform).text}`)].join(" ").toLowerCase().includes(query)
  );

  return <div className="preference-block" data-shortcut-settings>
    <header className="preference-heading-row">
      <h1>{t("settings.shortcuts.title")}</h1>
      <div className="relative w-full max-w-[274px]">
        <Input type="search" aria-label={t("settings.shortcuts.searchPlaceholder")}
          placeholder={t("settings.shortcuts.searchPlaceholder")} className={search ? undefined : "pr-10"}
          value={search} onChange={event => setSearch(event.target.value)} />
        {!search && <Search size={16} strokeWidth={1.8} aria-hidden="true" className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-text-secondary" />}
      </div>
    </header>
    <div className="preference-card" data-app-surface="card">
      <div className="flex min-h-[42px] items-center justify-between gap-3 text-[13px] text-text-secondary">
        <span>{t("settings.shortcuts.command")}</span><span>{t("settings.shortcuts.keybinding")}</span>
      </div>
      {filteredShortcuts.map(item => {
        const slots = slotsFor(item.id);
        return <div key={item.id} className="py-px">
          <div data-shortcut-command={item.id} className="flex min-h-12 flex-wrap items-center justify-between gap-x-3 gap-y-1 py-1">
            <span className="min-w-0 text-sm text-text-base">{item.name}</span>
            <div className="ml-auto flex min-w-0 max-w-full flex-wrap items-center justify-end gap-x-3 gap-y-1">
              {slots.map((key, index) => <div key={index} className="inline-flex min-w-0 max-w-full items-center gap-3">
                {index > 0 && <span className="shrink-0 text-[13px] text-text-secondary">{t("settings.shortcuts.alternative")}</span>}
                <ShortcutRecorder hideLabel label={item.name + (slots.length > 1 ? " " + (index + 1) : "")}
                  value={key} resetValue={item.keys[index] ?? null} platform={platform}
                  placeholder={t("settings.shortcuts.unassigned")} className="min-w-0 max-w-full"
                  bindings={shortcuts.flatMap(other =>
                    slotsFor(other.id).flatMap((shortcut, otherIndex) => shortcut && !(other.id === item.id && otherIndex === index)
                      ? [{ shortcut, label: other.name }] : []))}
                  onValueChange={value => {
                    try { saveKeyboardBinding(item.id, index, value, platform); }
                    catch (error) { message.error(t("settings.shortcuts.saveFailed", { error: String(error) })); }
                  }} />
              </div>)}
            </div>
          </div>
        </div>;
      })}
      {filteredShortcuts.length === 0 && <div className="px-3 py-6 text-center text-[13px] text-text-secondary">{t("settings.shortcuts.noShortcuts")}</div>}
    </div>
  </div>;
}
