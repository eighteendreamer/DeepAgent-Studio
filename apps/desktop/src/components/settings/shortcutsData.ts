import type { TFunction } from "i18next";
import { SHORTCUT_DEFINITIONS } from "../../keyboardShortcutDefaults";

export const getShortcutsData = (t: TFunction) => SHORTCUT_DEFINITIONS.map(item => ({
  ...item,
  name: t(`settings.shortcuts.${item.id}`),
  desc: t(`settings.shortcuts.${item.id}Desc`),
}));
