import { useTranslation } from "react-i18next";
import {
  MousePointer2,
  Square,
  Maximize2,
  Copy,
  Clipboard,
  Hand,
  Undo2,
  Redo2,
  Trash2,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import styles from "./ShortcutsSettingsTab.module.css";
import { TEXT_PRIMARY, TEXT_SECONDARY, TEXT_MUTED, BORDER_COLOR, CARD_BG } from "../CanvasSettingsDialog";

interface CanvasShortcut {
  name: string;
  desc: string;
  keys: string[];
  Icon: LucideIcon;
  group: "navigation" | "edit";
}

function KeyCap({ children }: { children: string }) {
  return (
    <span
      className={`${styles.keyCap} inline-flex items-center justify-center rounded-md px-1.5 py-0.5 text-xs font-mono font-medium`}
      style={{ color: TEXT_PRIMARY }}
    >
      {children}
    </span>
  );
}

function ShortcutCard({ shortcut }: { shortcut: CanvasShortcut }) {
  const { name, desc, keys, Icon } = shortcut;
  return (
    <div
      className="min-h-[82px] rounded-2xl p-4 transition-colors"
      style={{
        background: CARD_BG,
        border: `1px solid ${BORDER_COLOR}`,
      }}
    >
      <div className="flex items-start justify-between gap-2 mb-2">
        <div className="flex items-center gap-2">
          <Icon size={16} strokeWidth={1.8} style={{ color: TEXT_SECONDARY }} />
          <span className="text-sm font-medium" style={{ color: TEXT_PRIMARY }}>
            {name}
          </span>
        </div>
        <div className="flex items-center gap-1">
          {keys.map((k, i) => (
            <span key={i} className="flex items-center gap-1">
              {i > 0 && <span style={{ color: TEXT_MUTED }}>+</span>}
              <KeyCap>{k}</KeyCap>
            </span>
          ))}
        </div>
      </div>
      <div className="text-xs" style={{ color: TEXT_MUTED }}>
        {desc}
      </div>
    </div>
  );
}

export function ShortcutsSettingsTab() {
  const { t } = useTranslation();
  const shortcuts: CanvasShortcut[] = [
    { name: t("canvas.shortcutSettings.deselect"), desc: t("canvas.shortcutSettings.deselectHint"), keys: ["Esc"], Icon: MousePointer2, group: "navigation" },
    { name: t("canvas.creativeLibrary.selectAll"), desc: t("canvas.shortcutSettings.selectHint"), keys: ["Ctrl", "A"], Icon: Square, group: "navigation" },
    { name: t("canvas.fit"), desc: t("canvas.shortcutSettings.fitHint"), keys: ["F"], Icon: Maximize2, group: "navigation" },
    { name: t("canvas.shortcutSettings.pan"), desc: t("canvas.shortcutSettings.panHint"), keys: ["Space", t("canvas.shortcutSettings.drag")], Icon: Hand, group: "navigation" },
    { name: t("canvas.nodeToolbar.tooltips.duplicate"), desc: t("canvas.shortcutSettings.copyHint"), keys: ["Ctrl", "C"], Icon: Copy, group: "edit" },
    { name: t("canvas.shortcutSettings.paste"), desc: t("canvas.shortcutSettings.pasteHint"), keys: ["Ctrl", "V"], Icon: Clipboard, group: "edit" },
    { name: t("chatTimeline.undo"), desc: t("canvas.shortcutSettings.undoHint"), keys: ["Ctrl", "Z"], Icon: Undo2, group: "edit" },
    {
      name: t("canvas.redo"),
      desc: t("canvas.shortcutSettings.redoHint"),
      keys: ["Ctrl", "Shift", "Z"],
      Icon: Redo2,
      group: "edit",
    },
    {
      name: t("canvas.shortcutSettings.delete"),
      desc: t("canvas.shortcutSettings.deleteHint"),
      keys: ["Delete / Backspace"],
      Icon: Trash2,
      group: "edit",
    },
  ];
  const navShortcuts = shortcuts.filter((s) => s.group === "navigation");
  const editShortcuts = shortcuts.filter((s) => s.group === "edit");

  return (
    <>
      <h2 className="text-xl font-semibold mb-1.5" style={{ color: TEXT_PRIMARY }}>
        {t("canvas.shortcuts")}
      </h2>
      <p className="text-xs mb-[18px]" style={{ color: TEXT_MUTED }}>
        {t("canvas.shortcutSettings.hint")}
      </p>

      <div className="space-y-4">
        <div>
          <div className="text-xs font-medium mb-2.5" style={{ color: TEXT_MUTED }}>
            {t("canvas.shortcutSettings.navigation")}
          </div>
          <div className="grid gap-x-3 gap-y-2.5 min-[990px]:grid-cols-2">
            {navShortcuts.map((s) => (
              <ShortcutCard key={s.name} shortcut={s} />
            ))}
          </div>
        </div>

        <div>
          <div className="text-xs font-medium mb-2.5" style={{ color: TEXT_MUTED }}>
            {t("canvas.shortcutSettings.editing")}
          </div>
          <div className="grid gap-x-3 gap-y-2.5 min-[990px]:grid-cols-2">
            {editShortcuts.map((s) => (
              <ShortcutCard key={s.name} shortcut={s} />
            ))}
          </div>
        </div>
      </div>
    </>
  );
}
