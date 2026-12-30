import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Archive, ChevronDown, Ellipsis, Layers, Pencil, SquarePen, X } from "lucide-react";
import type { SidebarSection } from "../types";
import { message } from "./message";
import { changeSidebarPreferences } from "./sidebarPreferences";
import { SidebarSectionDialog } from "./SidebarSectionDialog";
import { Button } from "./shadcn/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "./shadcn/collapsible";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "./shadcn/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./shadcn/dropdown-menu";
import { PinThumbtackIcon } from "./ui/PinThumbtackIcon";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { HoverInfo } from "./ui/HoverInfo";
import { cn } from "./shadcn/utils";

interface Props {
  section: SidebarSection;
  collapsed: boolean;
  sessionCount: number;
  onToggle: () => void;
  onNewChat?: () => void;
  onAddSection: () => void;
  onArchive?: () => Promise<void>;
  children: ReactNode;
}

const actionClass = "sidebar-action-button";
const iconClass = "h-3.5 w-3.5 shrink-0 text-text-secondary";

/** Custom sections share the top-level heading style and project-row actions. */
export function SidebarSectionGroup({ section, collapsed, sessionCount, onToggle, onNewChat, onAddSection, onArchive, children }: Props) {
  const { t } = useTranslation();
  const [menuOpen, setMenuOpen] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [confirmation, setConfirmation] = useState<"archive" | "remove" | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const openingDialog = useRef(false);
  const togglePin = () => {
    void changeSidebarPreferences({ type: "set_section_pinned", section_id: section.id, pinned: !section.pinned })
      .catch((cause) => message.error(`${t("sidebar.section.pinUpdateFailed")}: ${String(cause)}`));
  };
  const confirm = (action: "archive" | "remove") => { openingDialog.current = true; setError(""); setConfirmation(action); };
  return <Collapsible className="sidebar-custom-section flex flex-col" open={!collapsed} onOpenChange={onToggle}>
    <div data-custom-contextmenu="1" className="sidebar-section-heading group mb-1 flex min-w-0 items-center justify-between px-2.5"
      onContextMenu={(event) => { event.preventDefault(); event.stopPropagation(); setMenuOpen(true); }}>
      <CollapsibleTrigger render={<Button variant="ghost" className="sidebar-section-trigger" />}>
        <span className="truncate">{section.name}</span>
        <ChevronDown className={cn("sidebar-section-chevron h-3 w-3 shrink-0", collapsed && "-rotate-90")}/>
      </CollapsibleTrigger>
      <div className={cn("ml-1 flex shrink-0 items-center space-x-0.5 transition-opacity group-focus-within:opacity-100",
        menuOpen || section.pinned ? "opacity-100" : "opacity-0 group-hover:opacity-100")}>
        <HoverInfo content={section.pinned ? t("sidebar.section.unpin") : t("sidebar.section.pin")}>
          <Button variant="ghost" size="icon" className={actionClass} aria-label={`${section.name}: ${section.pinned ? t("sidebar.section.unpin") : t("sidebar.section.pin")}`} onClick={togglePin}>
            <PinThumbtackIcon pinned={!!section.pinned}/>
          </Button>
        </HoverInfo>
        <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen} modal={false}>
          <MenuTriggerOpenContext.Provider value={menuOpen}>
            <HoverInfo content={t("sidebar.section.options")}><DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" className={actionClass} aria-label={`${section.name}: ${t("sidebar.section.options")}`}><Ellipsis className="h-4 w-4"/></Button>
            </DropdownMenuTrigger></HoverInfo>
          </MenuTriggerOpenContext.Provider>
          <DropdownMenuContent reveal="liquid" align="end" className="w-48" data-custom-contextmenu="1"
            onCloseAutoFocus={(event) => { if (openingDialog.current) { event.preventDefault(); openingDialog.current = false; } }}>
            <DropdownMenuItem className="gap-2" onSelect={togglePin}><PinThumbtackIcon pinned={!!section.pinned} className={iconClass}/>{section.pinned ? t("sidebar.section.unpin") : t("sidebar.section.pin")}</DropdownMenuItem>
            <DropdownMenuItem className="gap-2" onSelect={() => { openingDialog.current = true; setRenaming(true); }}><Pencil className={iconClass}/>{t("sidebar.section.rename")}</DropdownMenuItem>
            <DropdownMenuItem className="gap-2" onSelect={() => { openingDialog.current = true; onAddSection(); }}><Layers className={iconClass}/>{t("sidebar.section.add")}</DropdownMenuItem>
            <DropdownMenuSeparator/>
            <DropdownMenuItem className="gap-2" disabled={!onArchive || sessionCount === 0} onSelect={() => confirm("archive")}><Archive className={iconClass}/>{t("sidebar.archiveChats")}</DropdownMenuItem>
            <DropdownMenuItem className="gap-2" onSelect={() => confirm("remove")}><X className={iconClass}/>{t("sidebar.section.remove")}</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <HoverInfo content={t("sidebar.newChat")}><Button variant="ghost" size="icon" className={actionClass} disabled={!onNewChat}
          aria-label={`${section.name}: ${t("sidebar.newChat")}`} onClick={onNewChat}><SquarePen className="h-4 w-4"/></Button></HoverInfo>
      </div>
    </div>
    <CollapsibleContent className="sidebar-section-content" inert={collapsed || undefined}><div className="space-y-0.5">{children}</div></CollapsibleContent>
    <SidebarSectionDialog open={renaming} onClose={() => setRenaming(false)} title={t("sidebar.section.renameTitle")} confirmLabel={t("common.save")} initialName={section.name}
      onCreate={(name) => changeSidebarPreferences({ type: "rename_section", section_id: section.id, name })}/>
    <Dialog open={confirmation !== null} onOpenChange={(next) => { if (!next && !saving) setConfirmation(null); }}>
      <DialogContent className="max-w-sm">
        <DialogHeader><DialogTitle>{confirmation === "remove" ? t("sidebar.section.removeTitle") : t("sidebar.section.archiveTitle")}</DialogTitle></DialogHeader>
        <p className="px-6 text-[13px] leading-relaxed text-text-secondary">
          {confirmation === "remove" ? t("sidebar.section.removeDescription", { section: section.name }) : t("sidebar.section.archiveDescription", { section: section.name, count: sessionCount })}
        </p>
        {error && <p role="alert" className="mt-2 px-6 text-xs text-red-500">{error}</p>}
        <DialogFooter>
          <Button variant="ghost" disabled={saving} onClick={() => setConfirmation(null)}>{t("common.cancel")}</Button>
          <Button disabled={saving} onClick={async () => {
            setSaving(true); setError("");
            try {
              if (confirmation === "remove") await changeSidebarPreferences({ type: "remove_section", section_id: section.id });
              else await onArchive?.();
              setConfirmation(null);
            } catch (cause) { setError(String(cause)); }
            finally { setSaving(false); }
          }}>{confirmation === "remove" ? t("sidebar.section.remove") : t("sidebar.archive")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </Collapsible>;
}
