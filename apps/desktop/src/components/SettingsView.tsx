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

export const SettingsView = memo(function SettingsView({ activeCategoryId, visible = true, onCreatePet, openSshCreateRequest, projects, onAddProject, onOpenResources, contextUsage }: Props) {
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
  useEffect(() => {
    const pane = viewport.current;
    if (!pane || !visible || activeCategory !== "appearance") return;
    // During a view transition WebView2 can deliver the wheel to <html> without
    // scrolling the pane. A native scroll before the next frame takes precedence.
    let frame = 0;
    let delta = 0;
    const cancel = () => {
      cancelAnimationFrame(frame);
      frame = delta = 0;
    };
    const wheel = (event: WheelEvent) => {
      if (event.target !== document.documentElement || !document.documentElement.hasAttribute("data-sweep")
        || event.deltaMode !== WheelEvent.DOM_DELTA_PIXEL || event.ctrlKey || event.shiftKey || event.defaultPrevented || !event.deltaY) return;
      const { left, right, top, bottom } = pane.getBoundingClientRect();
      if (event.clientX < left || event.clientX >= right || event.clientY < top || event.clientY >= bottom) return;
      delta += event.deltaY;
      frame ||= requestAnimationFrame(() => {
        pane.scrollTop += delta;
        frame = delta = 0;
      });
    };
    window.addEventListener("wheel", wheel, { passive: true });
    pane.addEventListener("scroll", cancel);
    return () => {
      cancel();
      pane.removeEventListener("scroll", cancel);
      window.removeEventListener("wheel", wheel);
    };
  }, [activeCategory, visible]);
  const split = activeCategory === "models" || activeCategory === "env";
  return (
    <div ref={viewport} data-settings-viewport data-app-surface="workspace"
      className={`settings-viewport h-full min-h-0 w-full bg-bg-base text-text-base ${split ? "overflow-hidden" : "overflow-y-auto"}`}>
      <div className={`mx-auto w-full max-w-[1008px] ${split ? "h-full min-h-0" : ""}`}>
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
                    contextUsage={category === "appearance" ? contextUsage : undefined}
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
