import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ListChecks, PanelRightOpen, Pause, Pencil, Play, Trash2, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { MarkdownText } from "./MarkdownText";
import { GoalTarget } from "./GoalTarget";
import { goalElapsedMs } from "./conversationModePreview";
import type { SessionGoal } from "../api";
import { Button } from "./shadcn/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "./shadcn/dialog";
import { Textarea } from "./shadcn/textarea";
import { HoverInfo } from "./ui/HoverInfo";

function elapsedLabel(ms: number) {
  const seconds = Math.floor(ms / 1000);
  const units = [[86400, "d"], [3600, "h"], [60, "m"], [1, "s"]] as const;
  return units.flatMap(([divisor, unit]) => {
    const value = divisor === 86400 ? Math.floor(seconds / divisor) : Math.floor(seconds / divisor) % (unit === "h" ? 24 : 60);
    return value ? [`${value}${unit}`] : [];
  }).join(" ") || "0s";
}

export function ComposerGoalBar({ goal, onToggle, onEdit, onRemove }: {
  goal: SessionGoal;
  onToggle: () => void;
  onEdit: (text: string) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const [now, setNow] = useState(Date.now);
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState(false);
  const editButton = useRef<HTMLButtonElement>(null);
  const canResume = goal.status === "paused" || goal.status === "blocked";
  useEffect(() => {
    if (goal.resumedAt === null) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [goal.resumedAt]);
  const actions = [{ label: t("composer.goal.remove"), icon: Trash2, run: onRemove }];
  if (goal.status !== "complete") {
    actions.push(
      { label: t(canResume ? "composer.goal.resume" : "composer.goal.pause"), icon: canResume ? Play : Pause, run: onToggle },
      { label: t("composer.goal.edit"), icon: Pencil, run: () => { setDraft(goal.objective); setEditing(true); } },
    );
  }
  const save = () => {
    const text = draft.trim();
    if (!text) return;
    onEdit(text);
    setEditing(false);
  };
  const cycleFocus = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Tab" || event.defaultPrevented) return;
    // The Save button is disabled when the draft is blank.
    const controls = event.currentTarget.querySelectorAll<HTMLElement>("textarea:enabled,button:enabled");
    const first = controls[0], last = controls[controls.length - 1];
    if (document.activeElement === (event.shiftKey ? first : last)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
    }
  };
  return (
    <>
      <div data-composer-goal className="mx-3 -mb-3 flex min-w-0 items-center gap-2 rounded-t-2xl border border-border-theme bg-hover-bg px-3 pb-4 pt-1.5 text-xs text-text-secondary">
        <GoalTarget className="size-4 shrink-0" aria-hidden="true" />
        <span className="shrink-0 font-medium text-text-base">{t(`composer.goal.${goal.status}`)}</span>
        <HoverInfo content={<div className="break-words"><div>{goal.objective}</div>{goal.detail && <div className="mt-1 text-text-secondary">{goal.detail}</div>}</div>}>
          <span className="min-w-0 flex-1 truncate" tabIndex={0}>{goal.objective}</span>
        </HoverInfo>
        <span className="shrink-0 tabular-nums">{elapsedLabel(goalElapsedMs(goal, now))}</span>
        <div className="flex shrink-0 items-center gap-0.5">
          {actions.map(({ label, icon: Icon, run }) => (
            <HoverInfo key={label} content={label}>
              <Button ref={Icon === Pencil ? editButton : undefined} type="button" size="icon" variant="ghost" aria-label={label} onClick={run} className="size-6 rounded-md text-text-secondary hover:bg-hover-bg hover:text-text-base">
                <Icon className="size-3.5" aria-hidden="true" />
              </Button>
            </HoverInfo>
          ))}
        </div>
      </div>
      <Dialog open={editing} onOpenChange={setEditing}>
        <DialogContent motionTrigger={editButton} onKeyDown={cycleFocus} className="w-[min(420px,calc(100vw-32px))]">
          <DialogHeader className="px-4 py-3"><DialogTitle className="text-base">{t("composer.goal.edit")}</DialogTitle></DialogHeader>
          <div className="px-4">
            <Textarea aria-label={t("composer.goal.edit")} value={draft} onChange={(event) => setDraft(event.currentTarget.value)} className="bg-elevated-bg" autoFocus />
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setEditing(false)}>{t("composer.goal.cancel")}</Button>
            <Button disabled={!draft.trim()} onClick={save}>{t("composer.goal.save")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

export function PlanReviewActions({ markdown, onOpenUrl, onOpenPlanPreview, onAccept, onDismiss, onRevise }: {
  markdown?: string;
  onOpenPlanPreview?: (markdown: string) => void;
  onOpenUrl?: (url: string) => void;
  onAccept: () => void;
  onDismiss: () => void;
  onRevise: () => void;
}) {
  const { t } = useTranslation();
  return (
    <section data-plan-review aria-label={t("composer.plan.confirm")}
      className="flex min-h-0 w-full max-w-[882px] flex-col gap-4 rounded-[20px] border border-border-theme bg-elevated-bg p-5 shadow-sm">
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-base font-bold text-text-base">
          <ListChecks className="size-[18px] text-primary" aria-hidden="true" />{t("composer.plan.confirm")}
        </h3>
        {markdown && onOpenPlanPreview && (
          <Button type="button" size="icon" variant="ghost" className="ml-auto mr-1 size-6 text-text-secondary"
            aria-label={t("chatTimeline.plan.openPreview")} onClick={() => onOpenPlanPreview(markdown)}><PanelRightOpen className="size-4" /></Button>
        )}
        <HoverInfo content={t("composer.plan.closeReview")}>
          <Button type="button" size="icon" variant="ghost" className="size-6 text-text-secondary"
            aria-label={t("composer.plan.closeReview")} onClick={onDismiss}><X className="size-4" /></Button>
        </HoverInfo>
      </div>
      {markdown && (
        <div data-assistant-plan className="custom-scrollbar min-h-0 overflow-y-auto overscroll-contain text-sm text-text-base">
          <MarkdownText text={markdown} onOpenUrl={onOpenUrl} className="studio-plan-body" />
        </div>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button type="button" variant="outline" onClick={onDismiss}>{t("composer.plan.skip")}</Button>
        <Button type="button" variant="secondary" onClick={onRevise}>{t("composer.plan.revise")}</Button>
        <Button type="button" onClick={onAccept}>{t("composer.plan.accept")}</Button>
      </div>
    </section>
  );
}
