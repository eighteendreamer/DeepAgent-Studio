import { PanelBottom, PanelRight } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";
import { HoverInfo, HoverInfoGroup } from "./ui/HoverInfo";
import { cn } from "./shadcn/utils";
import { useKeyboardBindings } from "../keyboardShortcuts";

interface Props {
  isRightSidebarOpen: boolean;
  onToggleRightSidebar: () => void;
  isBottomPanelOpen: boolean;
  onToggleBottomPanel: () => void;
  className?: string;
}

/** Keep window actions on the same row as the workbench tabs. */
export function WorkbenchWindowActions({
  isRightSidebarOpen,
  onToggleRightSidebar,
  isBottomPanelOpen,
  onToggleBottomPanel,
  className,
}: Props) {
  const { t } = useTranslation();
  const { hint } = useKeyboardBindings();
  const sidebarLabel = t(isRightSidebarOpen ? "workbench.closeRightSidebar" : "workbench.openRightSidebar");
  const bottomLabel = t(isBottomPanelOpen ? "workbench.closeBottomPanel" : "workbench.openBottomPanel");
  return (
    <HoverInfoGroup><div className={cn("studio-workbench-actions pointer-events-auto absolute right-4 top-0 z-50 flex items-center gap-1 text-text-secondary", className)}>
      <HoverInfo content={hint(sidebarLabel, "toggleSidePanel")}>
        <Button
          variant="ghost"
          size="icon"
          onClick={onToggleRightSidebar}
          aria-label={sidebarLabel}
          data-workbench-sidebar-toggle
          className={isRightSidebarOpen ? "text-text-base" : "text-text-secondary"}
        >
          <PanelRight size={16} strokeWidth={1.8} />
        </Button>
      </HoverInfo>
      <HoverInfo content={hint(bottomLabel, "toggleTerminal")}>
        <Button
          variant="ghost"
          size="icon"
          onClick={onToggleBottomPanel}
          aria-label={bottomLabel}
          aria-expanded={isBottomPanelOpen}
          data-workbench-bottom-toggle
          className={isBottomPanelOpen ? "text-text-base" : "text-text-secondary"}
        >
          <PanelBottom size={16} strokeWidth={1.8} />
        </Button>
      </HoverInfo>
    </div></HoverInfoGroup>
  );
}
