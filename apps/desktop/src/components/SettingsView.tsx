import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { settingsCategories, settingsCategory, type SettingsCategoryProps } from "./settings/settingsCategories";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";
import { PluginSettingsSchemaView } from "./settings/PluginSettingsSchemaView";
import "./settings/SettingsSurface.css";

interface Props extends SettingsCategoryProps {
  activeCategoryId: string;
  visible?: boolean;
}

export const SettingsView = memo(function SettingsView({ activeCategoryId, visible = true, onCreatePet, openSshCreateRequest, projects, onAddProject, onOpenResources }: Props) {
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

  const viewport = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    viewport.current?.scrollTo(0, 0);
  }, [active]);
  const split = activeCategory === "models" || activeCategory === "env";
  return (
    <div ref={viewport} data-settings-viewport data-app-surface="workspace"
      className={`settings-viewport h-full min-h-0 w-full bg-bg-base text-text-base ${split ? "overflow-hidden" : "overflow-y-auto"}`}>
      <div className={`mx-auto w-full max-w-[840px] ${split ? "h-full min-h-0" : ""}`}>
        {categories.filter(id => (!id.startsWith("plugin:") || pluginPages.some(page => page.id === id))).map(id => {
          const page = pluginPages.find(candidate => candidate.id === id);
          const category = page?.category ?? id;
          const Category = settingsCategories[category];
          return <section key={id} hidden={id !== active} className={`settings-section w-full ${category === "models" || category === "env" ? "h-full min-h-0" : ""}`} data-settings-category={id}>
            <SurfaceVisibility.Provider value={visible && id === active}>
                {page?.category === "plugin-settings-schema" ? (
                  <PluginSettingsSchemaView page={page} />
                ) : Category ? (
                  <Category
                    categoryTitle={page?.title ?? t(`settings.tabs.${id}`)}
                    onOpenResources={category === "config" || category === "system" ? onOpenResources : undefined}
                    projects={category === "env" ? projects : undefined}
                    onAddProject={category === "env" ? onAddProject : undefined}
                    onCreatePet={category === "pet" ? onCreatePet : undefined}
                    openSshCreateRequest={category === "connections" ? openSshCreateRequest : undefined}
                  />
                ) : null}
            </SurfaceVisibility.Provider>
          </section>;
        })}
      </div>
    </div>
  );
});
