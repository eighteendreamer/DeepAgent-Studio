import { memo, Suspense, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { preloadSettingsCategory, settingsCategories, settingsCategory } from "./settings/settingsCategories";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { useAgentCliCatalog } from "../hooks/useAgentCliCatalog";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";

interface Props {
  activeCategoryId: string;
  visible?: boolean;
  onCreatePet?: () => void;
  onConfigureComputer?: () => void;
  openSshCreateRequest?: number;
}

export const SettingsView = memo(function SettingsView({ activeCategoryId, visible = true, onCreatePet, onConfigureComputer, openSshCreateRequest }: Props) {
  const { t } = useTranslation();
  const { status } = useAgentCliCatalog();
  const plugins = usePluginContributions();
  const pluginPages = pluginSettingsPages(plugins);
  const enabled = status?.plugin_enabled === true;
  const pluginPage = pluginPages.find(page => page.id === activeCategoryId);
  const active = pluginPage
    ? pluginPage.id
    : settingsCategory(
        (activeCategoryId === "subagents" && !enabled)
          || (activeCategoryId === "computer" && !pluginPages.some(page => page.category === "computer"))
          ? "general"
          : activeCategoryId,
      );
  const [visited, setVisited] = useState([active]);
  const categories = visited.includes(active) ? visited : [...visited, active];
  useEffect(() => {
    setVisited(current => current.includes(active) ? current : [...current, active]);
  }, [active]);
  const warmed = useRef(new Set<string>());
  useEffect(() => {
    if (!visible) return;
    // Pause the queue when the retained settings view is hidden. An import
    // already in flight can finish and remains cached by the category loader.
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    const remaining = Object.keys(settingsCategories).filter(id => !warmed.current.has(id) && (id !== "subagents" || enabled));
    const next = () => {
      const id = remaining.shift();
      if (cancelled || !id) return;
      void preloadSettingsCategory(id).then(() => { warmed.current.add(id); }, () => {}).finally(() => {
        if (!cancelled && remaining.length) timer = setTimeout(next, 100);
      });
    };
    if (remaining.length) timer = setTimeout(next, 500);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [visible, enabled]);

  return (
    <div data-settings-viewport data-app-surface="workspace" className={`h-full min-h-0 w-full bg-bg-base text-text-base max-[900px]:px-6 ${active === "models" ? "overflow-hidden px-10 py-6" : "stable-scrollbar-gutter overflow-y-auto px-10 pb-16 pt-10"}`}>
      <div className={`mx-auto w-full ${active === "models" ? "h-full min-h-0 max-w-[1040px]" : active === "usage" ? "max-w-[1120px]" : active === "resources" || active === "subagents" ? "max-w-[900px]" : "max-w-[700px]"}`}>
        {categories.filter(id => id !== "computer" && (id !== "subagents" || enabled) && (!id.startsWith("plugin:") || pluginPages.some(page => page.id === id))).map(id => {
          const page = pluginPages.find(candidate => candidate.id === id);
          const category = page?.category ?? id;
          const Category = settingsCategories[category];
          return <section key={id} hidden={id !== active} className={`settings-section w-full ${category === "models" ? "h-full min-h-0" : ""}`} data-settings-category={id}>
            <SurfaceVisibility.Provider value={visible && id === active}>
              <Suspense fallback={<h1 data-category-pending className="text-2xl font-semibold">{page?.title ?? t(`settings.tabs.${id}`)}</h1>}>
                <Category
                  onCreatePet={category === "pet" ? onCreatePet : undefined}
                  onConfigureComputer={onConfigureComputer}
                  openSshCreateRequest={category === "connections" ? openSshCreateRequest : undefined}
                />
              </Suspense>
            </SurfaceVisibility.Provider>
          </section>;
        })}
      </div>
    </div>
  );
});
