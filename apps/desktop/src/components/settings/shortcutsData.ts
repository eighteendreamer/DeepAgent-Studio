import type { TFunction } from "i18next";
import { SHORTCUT_DEFINITIONS } from "../../keyboardShortcutDefaults";

export const getShortcutsData = (t: TFunction) => SHORTCUT_DEFINITIONS.map(item => ({
  ...item,
  // Reuse the workbench label so every canvas entry has one name source.
  name: item.id === "openCanvas" ? t("chatView.tools.canvas") : t(`settings.shortcuts.${item.id}`),
  desc: t(`settings.shortcuts.${item.id}Desc`),
}));
