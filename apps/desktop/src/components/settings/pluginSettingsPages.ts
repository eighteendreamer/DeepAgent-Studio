import type { PluginSummary } from "../../types";
import hostPluginRegistry from "../../../src-tauri/host-plugin-registry.json";

const settingsComponents = hostPluginRegistry.settingsComponents as Record<
  string,
  { pluginId: string; category: string }
>;

export interface PluginSettingsPage {
  id: string;
  title: string;
  category: string;
  pluginId: string;
  contributionId: string;
  icon: string;
}

export function pluginSettingsPages(plugins: PluginSummary[]): PluginSettingsPage[] {
  return plugins.flatMap((plugin) => {
    if (!plugin.enabled || !plugin.available) return [];
    return (plugin.contributions ?? []).flatMap((contribution) => {
      if (contribution.kind !== "page" || contribution.placement !== "settings" || contribution.entry.kind !== "host_component") return [];
      const binding = settingsComponents[contribution.entry.binding];
      if (!binding || binding.pluginId !== plugin.id) return [];
      return [{
        id: `plugin:${plugin.id}:${contribution.id}`,
        title: contribution.title,
        category: binding.category,
        pluginId: plugin.id,
        contributionId: contribution.id,
        icon: contribution.icon ?? "puzzle",
      }];
    });
  });
}
