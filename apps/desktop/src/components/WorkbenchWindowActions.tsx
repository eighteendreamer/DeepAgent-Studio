import { BottomPanelIcon, SidebarRightIcon } from "./icons";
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

/** Keep window actions on the same 32px row as the workbench tabs. */
export function WorkbenchWindowActions({
  isRightSidebarOpen,
  onToggleRightSidebar,
  isBottomPanelOpen,
  onToggleBottomPanel,
  className,
}: Props) {
  const { hint } = useKeyboardBindings();
  const sidebarLabel = isRightSidebarOpen ? "收起侧栏" : "打开右侧栏";
  const bottomLabel = isBottomPanelOpen ? "收起底部终端" : "打开底部终端";
  return (
    <HoverInfoGroup><div className={cn("pointer-events-auto absolute right-6 top-0 z-50 flex h-8 items-center gap-3 text-text-secondary", className)}>
      <HoverInfo content={hint(sidebarLabel, "toggleSidePanel")}>
        <Button
          variant="ghost"
          size="icon"
          onClick={onToggleRightSidebar}
          aria-label={sidebarLabel}
          data-workbench-sidebar-toggle
          className={`h-7 w-7 rounded-md hover:bg-hover-bg ${isRightSidebarOpen ? "text-text-base" : "text-text-secondary"}`}
        >
          <SidebarRightIcon className="text-[15px]" />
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
          className={`h-7 w-7 rounded-md hover:bg-hover-bg ${isBottomPanelOpen ? "text-text-base" : "text-text-secondary"}`}
        >
          <BottomPanelIcon className="text-[15px]" />
        </Button>
      </HoverInfo>
    </div></HoverInfoGroup>
  );
}
