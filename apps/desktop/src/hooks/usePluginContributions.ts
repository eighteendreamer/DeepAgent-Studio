import { useEffect, useState } from "react";
import { listPlugins, PLUGINS_CHANGED_EVENT } from "../api";
import type { PluginSummary } from "../types";

export function usePluginContributions() {
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);

  useEffect(() => {
    let active = true;
    const refresh = () => {
      void listPlugins().then((next) => {
        if (active) setPlugins(next);
      }).catch((error) => console.warn("plugin contribution list failed:", error));
    };
    refresh();
    window.addEventListener(PLUGINS_CHANGED_EVENT, refresh);
    return () => {
      active = false;
      window.removeEventListener(PLUGINS_CHANGED_EVENT, refresh);
    };
  }, []);

  return plugins;
}
