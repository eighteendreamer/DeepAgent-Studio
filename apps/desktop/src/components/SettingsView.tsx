import { memo, Suspense, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { preloadSettingsCategory, settingsCategories, settingsCategory, type SettingsCategoryProps } from "./settings/settingsCategories";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";
import { PluginSettingsSchemaView } from "./settings/PluginSettingsSchemaView";

interface Props extends SettingsCategoryProps {
  activeCategoryId: string;
  visible?: boolean;
}

export const SettingsView = memo(function SettingsView({ activeCategoryId, visible = true, onCreatePet, openSshCreateRequest, onConnectSsh, projects, onAddProject }: Props) {
  const { t } = useTranslation();
  const plugins = usePluginContributions();
  const pluginPages = pluginSettingsPages(plugins);
  const pluginPage = pluginPages.find(page => page.id === activeCategoryId)
    ?? pluginPages.find(page => page.category === activeCategoryId);
  const active = pluginPage
    ? pluginPage.id
    : settingsCategory(activeCategoryId);
  const activeCategory = pluginPage?.category ?? active;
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
    const remaining = Object.keys(settingsCategories).filter(id => !warmed.current.has(id));
    const next = () => {
      const id = remaining.shift();
      if (cancelled || !id) return;
      void preloadSettingsCategory(id).then(() => { warmed.current.add(id); }, () => {}).finally(() => {
        if (!cancelled && remaining.length) timer = setTimeout(next, 100);
      });
    };
    if (remaining.length) timer = setTimeout(next, 500);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [visible]);

  const viewport = activeCategory === "env" ? "overflow-hidden"
    : activeCategory === "models" ? "overflow-hidden px-[clamp(1.5rem,5%,2.5rem)] py-6"
    : "stable-scrollbar-gutter overflow-y-auto px-[clamp(1.5rem,5%,2.5rem)] pb-16 pt-10";
  const widths: Record<string, string> = {
    env: "h-full", models: "h-full min-h-0 max-w-[1040px]", usage: "max-w-[1120px]",
    resources: "max-w-[900px]", subagents: "max-w-[900px]",
  };
  return (
    <div data-settings-viewport data-app-surface="workspace" className={`h-full min-h-0 w-full bg-bg-base text-text-base ${viewport}`}>
      <div className={`mx-auto w-full ${widths[activeCategory] ?? "max-w-[700px]"}`}>
        {categories.filter(id => (!id.startsWith("plugin:") || pluginPages.some(page => page.id === id))).map(id => {
          const page = pluginPages.find(candidate => candidate.id === id);
          const category = page?.category ?? id;
          const Category = settingsCategories[category];
          return <section key={id} hidden={id !== active} className={`settings-section w-full ${category === "models" || category === "env" ? "h-full min-h-0" : ""}`} data-settings-category={id}>
            <SurfaceVisibility.Provider value={visible && id === active}>
              <Suspense fallback={<h1 data-category-pending className="text-2xl font-semibold">{page?.title ?? t(`settings.tabs.${id}`)}</h1>}>
                {page?.category === "plugin-settings-schema" ? (
                  <PluginSettingsSchemaView page={page} />
                ) : Category ? (
                  <Category
                    projects={category === "env" ? projects : undefined}
                    onAddProject={category === "env" ? onAddProject : undefined}
                    onCreatePet={category === "pet" ? onCreatePet : undefined}
                    onConnectSsh={category === "connections" ? onConnectSsh : undefined}
                    openSshCreateRequest={category === "connections" ? openSshCreateRequest : undefined}
                  />
                ) : null}
              </Suspense>
            </SurfaceVisibility.Provider>
          </section>;
        })}
      </div>
    </div>
  );
});
