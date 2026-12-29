import { Box, PanelLeftClose, Puzzle } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";
import { HoverInfo } from "./ui/HoverInfo";
import { SlidingPill, useSlidingIndicator } from "./ui/SlidingPill";

/** Reserved navigation for feature workspaces; follows the conversation header layout. */
export function WorkspaceSidebar({ title, onCollapse, children }: { title: string; onCollapse: () => void; children?: ReactNode }) {
  const { t } = useTranslation();
  const collapseLabel = t("sidebar.collapsePanel");
  return <aside className="app-conversation-sidebar no-select" aria-label={t("sidebar.panelLabel", { title })}>
    <div className="app-conversation-sidebar-header">
      <strong>{title}</strong>
      <HoverInfo content={collapseLabel} side="right"><Button variant="ghost" size="icon"
        onClick={onCollapse} aria-label={collapseLabel}><PanelLeftClose className="sidebar-main-icon" aria-hidden="true" /></Button></HoverInfo>
    </div>
    {children}
  </aside>;
}

const customizeRoutes = [
  { id: "plugins", icon: Puzzle },
  { id: "skills", icon: Box },
] as const;
type CustomizeRoute = typeof customizeRoutes[number]["id"];

export function CustomizeSidebar({ active, onSelect, onPrepare, onCollapse }: {
  active: CustomizeRoute;
  onSelect: (id: CustomizeRoute) => void;
  onPrepare: (id: CustomizeRoute) => void;
  onCollapse: () => void;
}) {
  const { t } = useTranslation();
  const { containerRef, containerProps, indicatorStyle } = useSlidingIndicator({
    hoverSelector: "[data-nav]", activeSelector: `[data-nav="${active}"]`, followFocus: true,
  });
  return <WorkspaceSidebar title={t("sidebar.customize")} onCollapse={onCollapse}>
    <nav aria-label={t("sidebar.customize")} className="mx-3">
      <div ref={containerRef} {...containerProps} className="relative grid auto-rows-[var(--app-nav-button-size)] items-center gap-[var(--app-nav-gap)]">
        {customizeRoutes.map(({ id, icon: Icon }) => (
          <Button key={id} variant="ghost" data-nav={id} aria-current={id === active ? "page" : undefined}
            className="relative z-[1] h-9 max-h-full w-full justify-start gap-2 rounded-xl pl-2 pr-2.5 text-sm font-medium text-text-secondary hover:bg-transparent hover:text-text-base aria-[current=page]:text-text-base"
            onPointerEnter={() => onPrepare(id)} onFocus={() => onPrepare(id)} onClick={() => onSelect(id)}>
            <Icon className="sidebar-main-icon" aria-hidden="true" />
            <span className="truncate">{t(`sidebar.${id}`)}</span>
          </Button>
        ))}
        <SlidingPill style={indicatorStyle} className="left-0 right-0 rounded-xl bg-sidebar-highlight" />
      </div>
    </nav>
  </WorkspaceSidebar>;
}
