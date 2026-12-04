import { PanelLeft } from "lucide-react";
import { Button } from "./shadcn/button";
import { HoverInfo } from "./ui/HoverInfo";

/** Reserved navigation for feature workspaces; follows the conversation header layout. */
export function WorkspaceSidebar({ title, onCollapse }: { title: string; onCollapse: () => void }) {
  return <aside className="app-conversation-sidebar no-select" aria-label={`${title}侧边栏`}>
    <div className="app-conversation-sidebar-header">
      <strong>{title}</strong>
      <HoverInfo content="收起侧边栏" side="right"><Button variant="ghost" size="icon" className="h-7 w-7 rounded-md"
        onClick={onCollapse} aria-label="收起侧边栏"><PanelLeft className="h-4 w-4" /></Button></HoverInfo>
    </div>
  </aside>;
}
