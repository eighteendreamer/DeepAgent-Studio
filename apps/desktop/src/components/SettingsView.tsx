import { memo, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { settingsCategories, settingsCategory, type SettingsCategoryProps } from "./settings/settingsCategories";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { usePluginContributions } from "../hooks/usePluginContributions";
import { pluginSettingsPages } from "./settings/pluginSettingsPages";
import { PluginSettingsSchemaView } from "./settings/PluginSettingsSchemaView";

interface Props extends SettingsCategoryProps {
  activeCategoryId: string;
  visible?: boolean;
}

export const SettingsView = memo(function SettingsView({ activeCategoryId, visible = true, onCreatePet, openSshCreateRequest, projects, onAddProject, onOpenResources, onOpenOnboarding }: Props) {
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

  const viewport = activeCategory === "env" ? "overflow-hidden"
    : activeCategory === "models" ? "overflow-hidden px-[clamp(1.5rem,5%,2.5rem)] py-6"
    : `stable-scrollbar-gutter overflow-y-auto px-[clamp(1.5rem,5%,2.5rem)] pt-10 ${activeCategory === "system" ? "pb-6" : "pb-16"}`;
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
                {page?.category === "plugin-settings-schema" ? (
                  <PluginSettingsSchemaView page={page} />
                ) : Category ? (
                  <Category
                    categoryTitle={page?.title ?? t(`settings.tabs.${id}`)}
                    onOpenResources={category === "config" || category === "system" ? onOpenResources : undefined}
                    onOpenOnboarding={category === "system" ? onOpenOnboarding : undefined}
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
