import { Archive, ArrowUpRightFromSquare, Check, Clock, Copy, Ellipsis, Eye, EyeOff, Folder, GitBranch, Pencil, Share, SquareArrowOutUpRight } from "lucide-react";
import { PinThumbtackIcon } from "./ui/PinThumbtackIcon";
import type { Project, SidebarSection } from "../types";
import { availableOpenTargetOptions, OpenTargetIcon } from "./openTargets";
import {
  DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem,
  DropdownMenuSeparator, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger,
} from "./shadcn/dropdown-menu";
import { Button } from "./shadcn/button";
import { useTranslation } from "react-i18next";

export interface SessionMenuOptions {
  projects?: Project[];
  sections?: SidebarSection[];
  sectionId?: string;
  unread?: boolean;
  defaultOpenTarget?: string;
  onSetUnread?: (unread: boolean) => void;
  onOpenProject?: (path: string) => void;
  onSetSection?: (id: string | null) => void;
  onCreateSection?: () => void;
  onCopyDeepLink?: () => void;
  onCopyDirectory?: () => void;
  onOpenTarget?: (target: string) => void;
}

export function sessionCopyItems({ onCopyDeepLink, onCopy, onCopyDirectory, t = (key: string) => key }:
  Pick<SessionMenuOptions, "onCopyDeepLink" | "onCopyDirectory"> & { onCopy?: () => void; t?: (key: string) => string }) {
  return [
    { label: t("chatSession.copyDeepLink"), disabled: !onCopyDeepLink, onSelect: onCopyDeepLink },
    { label: t("chatSession.copyMarkdown"), disabled: !onCopy, onSelect: onCopy },
    { label: t("chatSession.copyDirectory"), disabled: !onCopyDirectory, onSelect: onCopyDirectory },
  ];
}

type Props = SessionMenuOptions & {
  title?: string | null; pinned?: boolean; open: boolean;
  onOpenChange: (open: boolean) => void;
  contextMenuPosition?: { left: number; top: number };
  onPin?: () => void; onRename?: () => void; onArchive?: () => void;
  onCopy?: () => void; onFork?: () => void;
  onOpenAutomation?: () => void; onOpenInNewWindow?: () => void;
};

export function ChatSessionMenu({ title, pinned, open, onOpenChange, contextMenuPosition,
  onPin, onRename, onArchive, onCopy, onFork, onOpenAutomation, onOpenInNewWindow,
  projects = [], unread, defaultOpenTarget,
  onSetUnread, onOpenProject, onCopyDeepLink, onCopyDirectory, onOpenTarget,
}: Props) {
  const { t } = useTranslation();
  const item = "gap-2 text-[13px]";
  const icon = "size-4 stroke-[1.8] text-text-secondary";
  const menuShadow = { boxShadow: "var(--studio-menu-shadow)" };
  const subMenuStyle = (width: string) => ({
    ...menuShadow,
    minWidth: `min(${width}, var(--radix-dropdown-menu-content-available-width))`,
    maxWidth: "var(--radix-dropdown-menu-content-available-width)",
  });
  return <DropdownMenu open={open} onOpenChange={onOpenChange} modal={false}>
    <DropdownMenuTrigger asChild>
      {contextMenuPosition ? <span aria-hidden className="pointer-events-none fixed h-px w-px"
        style={{ left: contextMenuPosition.left, top: contextMenuPosition.top }}/>
        : <Button variant="ghost" size="sm" className="app-chat-session-trigger h-9 max-w-full min-w-0 pl-[13px]">
          <span className="truncate">{title?.trim() || t("chatSession.chat")}</span><Ellipsis strokeWidth={1.8} className="session-menu-icon h-4 w-4 shrink-0 text-text-secondary"/>
        </Button>}
    </DropdownMenuTrigger>
    <DropdownMenuContent reveal={contextMenuPosition ? "session" : "liquid"} align="start" sideOffset={contextMenuPosition ? 0 : 6}
      className="w-48" style={menuShadow} data-custom-contextmenu="1" onContextMenu={(event) => event.preventDefault()}>
      <DropdownMenuItem className={item} onSelect={onRename}><Pencil className={icon}/>{t("chatSession.rename")}</DropdownMenuItem>
      <DropdownMenuItem className={item} onSelect={onPin}><PinThumbtackIcon pinned={!!pinned} className={icon}/>{pinned ? t("chatSession.unpin") : t("chatSession.pin")}</DropdownMenuItem>
      <DropdownMenuItem className={item} disabled={!onSetUnread} onSelect={() => onSetUnread?.(!unread)}>
        {unread ? <Eye className={icon}/> : <EyeOff className={icon}/>} {unread ? t("chatSession.markRead") : t("chatSession.markUnread")}
      </DropdownMenuItem>
      <DropdownMenuSub><DropdownMenuSubTrigger className={item}><Folder className={icon}/>{t("chatSession.project")}</DropdownMenuSubTrigger>
        <DropdownMenuSubContent collisionPadding={8} className="max-h-80 overflow-y-auto" style={subMenuStyle("14rem")} data-custom-contextmenu="1">
          {projects.length === 0 && <DropdownMenuItem disabled>{t("chatSession.noProjects")}</DropdownMenuItem>}
          {projects.map((project) => <DropdownMenuItem key={project.path} className={item} onSelect={() => onOpenProject?.(project.path)}>
            <Folder className={icon}/><span className="max-w-64 truncate">{project.name}</span>
          </DropdownMenuItem>)}
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSeparator/>
      <DropdownMenuItem className={item} onSelect={onFork}><GitBranch className={icon}/>{t("chatSession.branch")}</DropdownMenuItem>
      <DropdownMenuSeparator/>
      <DropdownMenuItem className={item} disabled><Share className={icon}/>{t("chatSession.share")}</DropdownMenuItem>
      <DropdownMenuSub><DropdownMenuSubTrigger className={item}><Copy className={icon}/>{t("chatSession.copy")}</DropdownMenuSubTrigger>
        <DropdownMenuSubContent collisionPadding={8} style={subMenuStyle("12rem")} data-custom-contextmenu="1">
          {sessionCopyItems({ onCopyDeepLink, onCopy, onCopyDirectory, t }).map(action =>
            <DropdownMenuItem key={action.label} disabled={action.disabled} onSelect={action.onSelect}>{action.label}</DropdownMenuItem>)}
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuSeparator/>
      <DropdownMenuItem className={item} onSelect={onOpenInNewWindow}><ArrowUpRightFromSquare className={icon}/>{t("chatSession.openNewWindow")}</DropdownMenuItem>
      <DropdownMenuSub><DropdownMenuSubTrigger className={item}><SquareArrowOutUpRight className={icon}/>{t("chatSession.openWith")}</DropdownMenuSubTrigger>
        <DropdownMenuSubContent collisionPadding={8} style={subMenuStyle("12rem")} data-custom-contextmenu="1">
          {availableOpenTargetOptions().map(({ title, logoUrl }) => {
            const current = title === defaultOpenTarget;
            return <DropdownMenuItem key={title} className={item} aria-current={current || undefined}
              disabled={!onOpenTarget} onSelect={() => onOpenTarget?.(title)}>
              <OpenTargetIcon src={logoUrl} />{title}
              {current && <Check size={16} strokeWidth={1.8} className="ml-auto shrink-0" aria-hidden />}
            </DropdownMenuItem>;
          })}
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuItem className={item} onSelect={onOpenAutomation}><Clock className={icon}/>{t("chatSession.addAutomation")}</DropdownMenuItem>
      <DropdownMenuSeparator/>
      <DropdownMenuItem className={item} onSelect={onArchive}><Archive className={icon}/>{t("chatSession.archive")}</DropdownMenuItem>
    </DropdownMenuContent>
  </DropdownMenu>;
}
