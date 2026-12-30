import { useState } from "react";
import { useTranslation } from "react-i18next";
import { TimePicker } from "./TimePicker";
import { Check, ChevronDown, X } from "lucide-react";
import type { HarnessActiveModelView as Model } from "../../harnessModelsApi";
import { Button } from "../shadcn/arc/button";
import { Switch } from "../shadcn/arc/switch";
import { Dialog, DialogCloseIcon, DialogContent, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { DropdownMenu, type DropdownMenuProps } from "../arc/dropdown-menu/dropdown-menu";
import type { AutomationExecution } from "../../api";
import type { Project } from "../../types";
import { describe, effortLabel, projectLabel, periods, type Task } from "./task";

const notificationKeys = ["important", "always", "failures", "never"] as const;

export function Menu(props: DropdownMenuProps) {
  const trigger = ["au-trigger", props.icon && !props.label && "ui-icon-button", props.className].filter(Boolean).join(" ");
  return <DropdownMenu align="end" liquid={!!props.icon && !props.label} {...props} className={trigger} popupClassName="au-menu ui-menu-surface" />;
}

function ModelFields({ models, model, patch }: {
  models: Model[]; model: AutomationExecution["model"]; patch: (changes: AutomationExecution) => void;
}) {
  const { t } = useTranslation();
  const selected = models.find(m => m.providerId === model?.providerId && m.modelName === model.modelName);
  const providers = Array.from(new Set(models.map(m => m.providerId)));
  const label = selected?.displayName || selected?.modelName || (model ? t("automationView.editor.unavailableModel", { model: model.modelName }) : t("automationView.editor.followSystem"));
  const picker = <Menu liquid side="top" label={label} ariaLabel={t("automationView.editor.selectModel")} items={[
    {label:t("automationView.editor.followSystem"), icon:!model ? <Check/> : null, onSelect:()=>patch({model:null})},
    ...providers.map(id => {
    const group = models.filter(m => m.providerId === id);
    return { label: group[0].providerChannel || id, children: group.map(m => ({
      label: m.displayName || m.modelName, icon: selected === m ? <Check/> : null,
      onSelect: () => patch({model:{providerId:id, modelName:m.modelName}}),
    })) };
  })]} />;
  const levels = selected?.thinkingDistinct?.length ? selected.thinkingDistinct : selected?.thinkingLevels || [];
  const effort = <Menu liquid side="top" label={model ? effortLabel(model.reasoningEffort ?? undefined, t) : t("automationView.editor.followSystem")} ariaLabel={t("automationView.editor.reasoningEffort")}
    disabled={!model || !levels.length} items={model ? [null,...levels].map(value => ({
      label: effortLabel(value ?? undefined, t), onSelect: () => patch({model:{...model,reasoningEffort:value}}),
    })) : []} />;
  return <><div className="au-field">{t("automationView.editor.model")}{picker}</div><div className="au-field">{t("automationView.editor.effort")}{effort}</div></>;
}

export function Editor({initial, editing, models, projects, desktop, saving, close, save}: {
  projects: Project[];
  initial: Task; editing: boolean; models: Model[]; desktop: boolean; saving: boolean;
  close: () => void; save: (task: Task) => void;
}) {
  const [task, setTask] = useState(initial);
  const { t } = useTranslation();
  const initialSchedule = describe(initial);
  const [period, setPeriod] = useState(initialSchedule.time && initial.recurring ? initialSchedule.frequency : "custom");
  const [time, setTime] = useState(initialSchedule.time || "09:00");
  const patch = (changes: Partial<Task>) => setTask(old => ({...old, ...changes}));
  const execution = task.execution ?? {};
  const configure = (changes: AutomationExecution) => setTask(old => ({...old,execution:{...old.execution,...changes}}));
  const [h,m] = time.split(":");
  const custom = period === "custom";
  const cron = custom ? task.cron.trim() : time && [+m, +h, periods.find(([name]) => name === period)?.[1]].join(" ");
  const ready = !!task.prompt.trim() && !!cron && !saving;
  return <Dialog open onOpenChange={open => { if (!open && !saving) close(); }}>
    <DialogContent className="au-dialog" closeOnBackdrop={!saving} closeOnEscape={!saving}>
      <DialogHeader className="au-editor-heading flex-row items-center justify-between border-0 px-[22px] pt-[22px] pb-0"><DialogTitle>{editing ? t("automationView.editor.editTitle") : t("automationView.editor.createTitle")}</DialogTitle>
        <DialogCloseIcon aria-label={t("automationView.editor.close")} disabled={saving}><X size={16} strokeWidth={1.8} aria-hidden="true" /></DialogCloseIcon>
      </DialogHeader>
      <form onSubmit={event => {
        event.preventDefault();
        if (ready) save({...task, prompt: task.prompt.trim(), cron, recurring: !custom || task.recurring});
      }}>
        <div className="au-scroll">
          <textarea autoFocus aria-label={t("automationView.editor.taskDescription")} maxLength={4000} placeholder={t("automationView.editor.descriptionPlaceholder")} value={task.prompt}
            onChange={e => patch({prompt: e.target.value})} />
          <div className="au-fields">
            <div className="au-field">{t("automationView.editor.repeat")}<Menu label={period === "custom" ? t("automationView.editor.custom") : t(`automationView.editor.periods.${periods.findIndex(([name]) => name === period)}`)} ariaLabel={t("automationView.editor.repeatCycle")} side="top"
              items={[...periods.map(([name], index) => ({ value: name, label: t(`automationView.editor.periods.${index}`) })), { value: "custom", label: t("automationView.editor.custom") }].map(option => ({
                label: option.label, trailing: option.value === period ? <Check className="ml-auto" aria-hidden="true" /> : undefined, onSelect: () => setPeriod(option.value),
              }))} /></div>
            {custom ? <>
              <label className="au-field">Cron<input required aria-label="Cron" value={task.cron} onChange={e => patch({cron:e.target.value})}/></label>
              <div className="au-field">{t("automationView.editor.repeatRun")}<Switch aria-label={t("automationView.editor.repeatRun")} checked={task.recurring} onCheckedChange={recurring => patch({recurring})}/></div>
            </> : <div className="au-field">{t("automationView.time.label")}
              <div className="au-row">{t("automationView.time.local")}<TimePicker value={time} onChange={setTime}/></div>
            </div>}
          </div>
          <details>
            <summary>{t("automationView.editor.advanced")} <ChevronDown size={16} strokeWidth={1.8} aria-hidden="true" /></summary>
            <div className="au-field">{t("automationView.editor.notifications")}<Menu side="top" label={t(`automationView.editor.notification.${execution.notification ?? "important"}`)} ariaLabel={t("automationView.editor.notifications")}
              items={notificationKeys.map(notification => ({label:t(`automationView.editor.notification.${notification}`), onSelect:()=>configure({notification})}))}/></div>
            <ModelFields models={models} model={execution.model} patch={configure}/>
            <div className="au-field">{t("automationView.editor.project")}<Menu side="top" ariaLabel={t("automationView.editor.executionProject")} label={projectLabel(execution.project) || t("automationView.editor.followCurrentProject")}
              items={[{label:t("automationView.editor.followCurrentProject"),onSelect:()=>configure({project:null})},
                ...projects.map(p=>({label:p.name,icon:p.path===execution.project ? <Check/> : null,onSelect:()=>configure({project:p.path})}))]}/></div>
            <div className="au-field">{t("automationView.editor.permission")}<Menu side="top" ariaLabel={t("automationView.editor.executionPermission")} label={execution.readOnly ? t("automationView.editor.readOnly") : t("automationView.editor.followSystem")}
              items={[{label:t("automationView.editor.followSystem"),onSelect:()=>configure({readOnly:false})},{label:t("automationView.editor.readOnly"),onSelect:()=>configure({readOnly:true})}]}/></div>
            <div className="au-field">{t("automationView.editor.newChatEachRun")}<Switch aria-label={t("automationView.editor.newChatEachRun")}
              checked={!execution.reuseSession} onCheckedChange={fresh => configure({reuseSession:!fresh})}/></div>
          </details>
        </div>
        <footer>
          {desktop && !editing && <Menu side="top" align="start" ariaLabel={t("automationView.editor.taskMode")} label={task.preview ? t("automationView.editor.previewOnly") : t("automationView.editor.scheduledRun")}
            items={[{label:t("automationView.editor.previewOnly"),onSelect:()=>patch({preview:true})},{label:t("automationView.editor.scheduledRun"),onSelect:()=>patch({preview:false})}]}/>}
          <div className="flex-1"/>
          <Button variant="secondary" disabled={saving} onClick={close}>{t("automationView.editor.cancel")}</Button>
          <Button type="submit" disabled={!ready} loading={saving}>{editing ? t("automationView.editor.save") : task.preview ? t("automationView.editor.createPreview") : t("automationView.editor.createEnable")}</Button>
        </footer>
      </form>
    </DialogContent>
  </Dialog>;
}
