import { useCallback, useEffect, useRef, type RefObject } from "react";
import { LoaderCircle, Trash2, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Skill } from "../../types";
import layout from "../CustomizePage.module.css";
import { MarkdownText } from "../MarkdownText";
import { Button } from "../shadcn/button";
import { SheetClose, SheetContent, SheetDescription, SheetTitle } from "../shadcn/sheet";
import { HoverInfo } from "../ui/HoverInfo";
import { useSkillActivation } from "./useSkillActivation";
import { visualFor } from "./skillVisual";
import styles from "./SkillsView.module.css";

// Sheet portals mount after their owner. Measure on attachment and again on
// dismissal, since a non-modal list may have scrolled while reading a skill.
function setSheetOrigin(panel: HTMLDivElement, workspace: HTMLElement, id: string) {
  const card = workspace.querySelector<HTMLElement>(`[data-skill-trigger="${CSS.escape(id)}"]`);
  const source = card?.getBoundingClientRect();
  const bounds = workspace.getBoundingClientRect();
  if (!card || !source?.width || source.bottom <= bounds.top || source.top >= bounds.bottom) {
    panel.removeAttribute("data-from-card");
    return;
  }

  // Offset positions exclude any in-flight transforms when the user reverses.
  const heading = card.querySelector(`.${layout.itemHeading}`);
  const from = (part: string, element: Element | null | undefined, scale: number) => {
    const target = panel.querySelector<HTMLElement>(part);
    if (!target || !element) return;
    const rect = element.getBoundingClientRect();
    const x = rect.left - source.left - target.offsetLeft;
    const y = rect.top - source.top - target.offsetTop;
    target.style.setProperty("--from-card", `translate(${x}px, ${y}px) scale(${scale})`);
  };
  from(`.${styles.detailName}`, heading?.firstElementChild, 14 / 17);
  from(`.${styles.detailOrigin}`, heading?.lastElementChild, 11 / 13);
  from(`.${styles.detailIcon}`, card.firstElementChild, 40 / 38);

  panel.style.setProperty("--card-x", `${source.left - bounds.left - panel.offsetLeft}px`);
  panel.style.setProperty("--card-y", `${source.top - bounds.top - panel.offsetTop}px`);
  panel.style.setProperty("--card-width", `${source.width}px`);
  panel.style.setProperty("--card-height", `${source.height}px`);
  panel.setAttribute("data-from-card", "");
}

export function SkillDetailSheet({ skill, open, visible, container, originLabel, onUninstall }: {
  skill: Skill | null;
  open: boolean;
  visible: boolean;
  container: RefObject<HTMLDivElement | null>;
  originLabel: (origin: string) => string;
  onUninstall: (skill: Skill) => Promise<void>;
}) {
  const { t } = useTranslation();
  const { state: activation, retry } = useSkillActivation(open ? skill?.id ?? null : null);
  const skillId = skill?.id;
  const placeSheet = useCallback((panel: HTMLDivElement | null) => {
    if (!panel || !container.current || !skillId || !visible) return;
    if (open || panel.hasAttribute("data-from-card")) setSheetOrigin(panel, container.current, skillId);
  }, [container, skillId, open, visible]);
  const lastOpenContent = useRef(activation);
  useEffect(() => {
    if (open) lastOpenContent.current = activation;
  }, [open, activation]);
  // Keep the outgoing content during the closing transition; the request is
  // already invalidated, and reopening will show a fresh loading state.
  const state = open ? activation : lastOpenContent.current;
  if (!skill) return null;
  const visual = visualFor(skill);
  const Icon = visual.icon;
  return (
    <SheetContent ref={placeSheet} container={container} showOverlay={false} className={styles.detail}
      finalFocus={visible} initialFocus={type => type === "keyboard"}>
      <header className="flex shrink-0 items-center gap-3 border-b border-border-theme p-[22px]">
        <div className={`${styles.detailIcon} flex size-[38px] shrink-0 items-center justify-center rounded-xl ${visual.bg}`}>
          <Icon className="h-5 w-5" aria-hidden="true" />
        </div>
        <div className="min-w-0 flex-1">
          <SheetTitle className={`${styles.detailName} break-words text-[17px] font-semibold leading-6`}>{skill.name}</SheetTitle>
          <SheetDescription className={`${styles.detailOrigin} mt-1 break-all text-[13px] leading-[18px] text-text-secondary`}>
            {originLabel(skill.origin)}<span className={styles.detailMeta}>{skill.version ? ` · v${skill.version}` : ""} · {skill.id}</span>
          </SheetDescription>
        </div>
        {skill.origin !== "built_in" && (
          <HoverInfo content={t("skillsView.uninstall")}>
            <Button variant="ghost" size="icon" className="h-8 w-8 hover:text-red-500"
              aria-label={t("skillsView.uninstall")} onClick={() => void onUninstall(skill)}>
              <Trash2 className="h-4 w-4" aria-hidden="true" />
            </Button>
          </HoverInfo>
        )}
        <HoverInfo content={t("skillsView.close")}>
          <SheetClose render={<Button variant="ghost" size="icon" className="h-8 w-8" />}
            aria-label={t("skillsView.close")}>
            <X className="h-4 w-4" aria-hidden="true" />
          </SheetClose>
        </HoverInfo>
      </header>
      <div className={`${styles.detailBody} min-h-0 flex-1 overflow-y-auto overscroll-contain p-[22px]`} aria-busy={state.status === "loading"}>
        {skill.triggers.length > 0 && <section className="mb-6">
          <h3 className="mb-2 text-xs font-medium text-text-secondary">{t("skillsView.triggerPhrases", { count: skill.triggers.length })}</h3>
          <div className="flex flex-wrap gap-1.5">{skill.triggers.map((trigger, index) => (
            <span key={`${trigger}-${index}`} className="max-w-full break-words rounded-md border border-border-theme px-2 py-1 text-xs">{trigger}</span>
          ))}</div>
        </section>}
        <h3 className="mb-3 text-xs font-medium text-text-secondary">{t("skillsView.detailBody")}</h3>
        {state.status === "loading" ? (
          <div role="status" className="flex items-center gap-2 py-6 text-sm text-text-secondary">
            <LoaderCircle className="h-4 w-4 animate-spin motion-reduce:animate-none" aria-hidden="true" />{t("skillsView.detailLoading")}
          </div>
        ) : state.status === "error" ? (
          <div role="alert" className="space-y-3 py-4 text-sm">
            <p>{t("skillsView.detailLoadFailed")}</p>
            <p className="break-words text-xs text-text-secondary">{state.error}</p>
            <Button variant="outline" size="sm" onClick={retry}>{t("skillsView.retry")}</Button>
          </div>
        ) : state.body.trim() ? <MarkdownText text={state.body} className={`${styles.markdown} text-sm leading-relaxed`} />
          : <p className="text-sm text-text-secondary">{t("skillsView.noBody")}</p>}
      </div>
    </SheetContent>
  );
}
