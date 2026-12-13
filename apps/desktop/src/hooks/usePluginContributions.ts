import { useEffect, useState } from "react";
import { listPlugins, PLUGINS_CHANGED_EVENT } from "../api";
import type { PluginSummary } from "../types";

export function usePluginContributions() {
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);

  useEffect(() => {
    let generation = 0;
    const refresh = () => {
      const request = ++generation;
      void listPlugins().then((next) => {
        if (request === generation) setPlugins(next);
      }).catch((error) => console.warn("plugin contribution list failed:", error));
    };
    refresh();
    window.addEventListener(PLUGINS_CHANGED_EVENT, refresh);
    return () => {
      ++generation;
      window.removeEventListener(PLUGINS_CHANGED_EVENT, refresh);
    };
  }, []);

  return plugins;
}
