import type { PluginSummary } from "../../types";

const HOST_PAGE_BINDINGS: Record<string, { category: string; pluginId: string; origin: string }> = {
  "computer-control.settings": {
    category: "computer",
    pluginId: "computer-control@builtin",
    origin: "builtin",
  },
};

export interface PluginSettingsPage {
  id: string;
  title: string;
  category: string;
  pluginId: string;
}

export function pluginSettingsPages(plugins: PluginSummary[]): PluginSettingsPage[] {
  return plugins.flatMap((plugin) => {
    if (!plugin.enabled || !plugin.available) return [];
    return (plugin.contributions ?? []).flatMap((contribution) => {
      if (contribution.kind !== "page" || contribution.placement !== "settings" || contribution.entry.kind !== "host_component") return [];
      const binding = HOST_PAGE_BINDINGS[contribution.entry.binding];
      if (!binding || binding.pluginId !== plugin.id || binding.origin !== plugin.origin) return [];
      return [{
        id: `plugin:${plugin.id}:${contribution.id}`,
        title: contribution.title,
        category: binding.category,
        pluginId: plugin.id,
      }];
    });
  });
}
