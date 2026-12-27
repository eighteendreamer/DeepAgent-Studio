import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BROWSER_ACCESS_CHANGED_EVENT, listPluginApps, PLUGINS_CHANGED_EVENT } from "../../api";
import { pluginAppToToolCard } from "./pluginRegistry";
import type { PluginToolCard } from "./pluginTypes";

const TOOL_ORDER = ["files", "chat", "browser", "terminal", "project_map", "recording", "utilities", "file_preview"];

/** Launcher entries come only from enabled plugins with renderable host apps. */
export function usePluginAppCards(active: boolean) {
  const [cards, setCards] = useState<PluginToolCard[]>([]);
  const [loaded, setLoaded] = useState(false);
  const generation = useRef(0);

  const refresh = useCallback(async () => {
    const request = ++generation.current;
    try {
      const apps = await listPluginApps();
      const next = apps.map(pluginAppToToolCard).filter((card): card is PluginToolCard => card !== null);
      next.sort((a, b) => TOOL_ORDER.indexOf(a.type) - TOOL_ORDER.indexOf(b.type));
      if (request !== generation.current) return [];
      setCards(next);
      setLoaded(true);
      return next;
    } catch (error) {
      console.warn("failed to load plugin apps", error);
      if (request === generation.current) { setCards([]); setLoaded(true); }
      return [];
    }
  }, []);

  useEffect(() => {
    if (!active) return;
    void refresh();
    const onPluginsChanged = () => void refresh();
    window.addEventListener(PLUGINS_CHANGED_EVENT, onPluginsChanged);
    let disposed = false;
    let stop: (() => void) | undefined;
    if ("__TAURI_INTERNALS__" in window) {
      void listen(BROWSER_ACCESS_CHANGED_EVENT, onPluginsChanged).then(unlisten => {
        if (disposed) unlisten(); else stop = unlisten;
      }).catch(error => console.warn("failed to observe browser plugin access", error));
    }
    return () => {
      disposed = true;
      ++generation.current;
      stop?.();
      window.removeEventListener(PLUGINS_CHANGED_EVENT, onPluginsChanged);
    };
  }, [active, refresh]);

  return [cards, refresh, loaded] as const;
}
