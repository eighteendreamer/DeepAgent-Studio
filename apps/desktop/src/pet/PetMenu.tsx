import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight, ExternalLink, LocateFixed, MessageCircle, Moon, Sparkles } from "lucide-react";
import { ContextMenuContent, ContextMenuItem, ContextMenuSeparator } from "../components/shadcn/base-context-menu";
import { openMain, resetPet, updatePet, type Character, type Rect } from "./api";
import { availableActionGroups } from "./idle-actions";

const groupLabels: Record<string, string> = {
  turn: "turnActions", click: "clickActions", move: "moveActions", 小动作: "smallActions",
  玩耍: "playActions", 吃什么: "foodActions", 时节: "seasonActions", workStatus: "workActions",
  balance: "pouchActions", whisper: "mutterActions", sleep: "sleepActions", baifan: "foodActions",
};

type View = "main" | "groups" | { group: string };

interface Props {
  character: Character;
  open: boolean;
  bounds?: Rect | null;
  onPlay: (name: string) => void;
  onError: (error: unknown) => void;
}

export function PetMenu({ character, open, bounds, onPlay, onError }: Props) {
  const { t } = useTranslation();
  const [view, setView] = useState<View>("main");
  const first = useRef<HTMLElement>(null);
  const navigating = useRef(false);
  const groups = availableActionGroups(character).filter(group => !["idle", "drag"].includes(group.id));
  const group = typeof view === "object" ? groups.find(item => item.id === view.group) : undefined;

  useEffect(() => { if (!open) setView("main"); }, [open]);
  useEffect(() => setView("main"), [character.id]);
  useLayoutEffect(() => {
    if (!navigating.current) return;
    navigating.current = false;
    const row = first.current;
    if (row) {
      if (row.parentElement) row.parentElement.scrollTop = 0;
      row.focus({ preventScroll: true });
    }
  }, [view]);
  const go = (next: View) => () => {
    navigating.current = true;
    setView(next);
  };
  const left = <ChevronLeft size={16} className="text-neutral-500" aria-hidden="true" />;
  const right = <ChevronRight size={16} className="ml-auto text-neutral-500" aria-hidden="true" />;

  return <ContextMenuContent collisionBoundary={bounds ?? undefined} className="pet-context-menu bg-white text-neutral-900 [--ui-menu-border:#e4e4e7]">
    {view === "main" ? <>
      {groups.length > 0 && <>
        <ContextMenuItem ref={first} closeOnClick={false} onClick={go("groups")}>
          <Sparkles size={16} aria-hidden="true" /><span>{t("desktopPet.actions")}</span>{right}
        </ContextMenuItem>
        <ContextMenuSeparator />
      </>}
      <ContextMenuItem onClick={() => void openMain().catch(onError)}><ExternalLink size={16} aria-hidden="true" />{t("desktopPet.openMain")}</ContextMenuItem>
      <ContextMenuItem onClick={() => void updatePet({ sleeping: true }).catch(onError)}><Moon size={16} aria-hidden="true" />{t("desktopPet.sleep")}</ContextMenuItem>
      <ContextMenuItem onClick={() => void resetPet().catch(onError)}><LocateFixed size={16} aria-hidden="true" />{t("desktopPet.reset")}</ContextMenuItem>
      <ContextMenuItem disabled><MessageCircle size={16} aria-hidden="true" />{t("desktopPet.chat")}</ContextMenuItem>
    </> : <>
      <ContextMenuItem ref={first} closeOnClick={false} onClick={go(group ? "groups" : "main")}>{left}{t("desktopPet.menuBack")}</ContextMenuItem>
      <ContextMenuSeparator />
      {group ? group.actions.map(name => (
        <ContextMenuItem key={name} onClick={() => onPlay(name)}>{name}</ContextMenuItem>
      )) : groups.map(item => (
        <ContextMenuItem key={item.id} closeOnClick={false} onClick={go({ group: item.id })}><span>{groupLabels[item.id] ? t(`desktopPet.${groupLabels[item.id]}`) : item.id}</span>{right}</ContextMenuItem>
      ))}
    </>}
  </ContextMenuContent>;
}
