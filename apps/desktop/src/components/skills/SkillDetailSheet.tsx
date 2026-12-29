import { useEffect, useRef, type RefObject } from "react";
import { LoaderCircle, Trash2, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Skill } from "../../types";
import { MarkdownText } from "../MarkdownText";
import { Button } from "../shadcn/button";
import { SheetClose, SheetContent, SheetDescription, SheetTitle } from "../shadcn/sheet";
import { HoverInfo } from "../ui/HoverInfo";
import { useSkillActivation } from "./useSkillActivation";
import { visualFor } from "./skillVisual";
import styles from "./SkillsView.module.css";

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
    <SheetContent container={container} showOverlay={false} className={styles.detail}
      finalFocus={visible} initialFocus={type => type === "keyboard"}>
      <header className="flex shrink-0 items-center gap-3 border-b border-border-theme p-[22px]">
        <div className={`flex size-[38px] shrink-0 items-center justify-center rounded-xl ${visual.bg}`}>
          <Icon className="h-5 w-5" aria-hidden="true" />
        </div>
        <div className="min-w-0 flex-1">
          <SheetTitle className="break-words text-[17px] font-semibold leading-6">{skill.name}</SheetTitle>
          <SheetDescription className="mt-1 break-all text-[13px] leading-[18px] text-text-secondary">
            {originLabel(skill.origin)}<span>{skill.version ? ` · v${skill.version}` : ""} · {skill.id}</span>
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
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-[22px]" aria-busy={state.status === "loading"}>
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
