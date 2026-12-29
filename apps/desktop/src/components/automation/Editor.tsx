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

const notifications = {important:"重要更新",always:"每次运行后",failures:"仅失败",never:"不通知"} as const;

export function Menu(props: DropdownMenuProps) {
  const trigger = ["au-trigger", props.icon && !props.label && "ui-icon-button", props.className].filter(Boolean).join(" ");
  return <DropdownMenu align="end" liquid={!!props.icon && !props.label} {...props} className={trigger} popupClassName="au-menu ui-menu-surface" />;
}

function ModelFields({ models, model, patch }: {
  models: Model[]; model: AutomationExecution["model"]; patch: (changes: AutomationExecution) => void;
}) {
  const selected = models.find(m => m.providerId === model?.providerId && m.modelName === model.modelName);
  const providers = Array.from(new Set(models.map(m => m.providerId)));
  const label = selected?.displayName || selected?.modelName || (model ? model.modelName + "（不可用）" : "跟随系统");
  const picker = <Menu liquid side="top" label={label} ariaLabel="选择模型" items={[
    {label:"跟随系统", icon:!model ? <Check/> : null, onSelect:()=>patch({model:null})},
    ...providers.map(id => {
    const group = models.filter(m => m.providerId === id);
    return { label: group[0].providerChannel || id, children: group.map(m => ({
      label: m.displayName || m.modelName, icon: selected === m ? <Check/> : null,
      onSelect: () => patch({model:{providerId:id, modelName:m.modelName}}),
    })) };
  })]} />;
  const levels = selected?.thinkingDistinct?.length ? selected.thinkingDistinct : selected?.thinkingLevels || [];
  const effort = <Menu liquid side="top" label={model ? effortLabel(model.reasoningEffort ?? undefined) : "跟随系统"} ariaLabel="推理强度"
    disabled={!model || !levels.length} items={model ? [null,...levels].map(value => ({
      label: effortLabel(value ?? undefined), onSelect: () => patch({model:{...model,reasoningEffort:value}}),
    })) : []} />;
  return <><div className="au-field">模型{picker}</div><div className="au-field">强度{effort}</div></>;
}

export function Editor({initial, editing, models, projects, desktop, saving, close, save}: {
  projects: Project[];
  initial: Task; editing: boolean; models: Model[]; desktop: boolean; saving: boolean;
  close: () => void; save: (task: Task) => void;
}) {
  const [task, setTask] = useState(initial);
  const { t } = useTranslation();
  const initialSchedule = describe(initial);
  const [period, setPeriod] = useState(initialSchedule.time && initial.recurring ? initialSchedule.frequency : "自定义");
  const [time, setTime] = useState(initialSchedule.time || "09:00");
  const patch = (changes: Partial<Task>) => setTask(old => ({...old, ...changes}));
  const execution = task.execution ?? {};
  const configure = (changes: AutomationExecution) => setTask(old => ({...old,execution:{...old.execution,...changes}}));
  const [h,m] = time.split(":");
  const custom = period === "自定义";
  const cron = custom ? task.cron.trim() : time && [+m, +h, periods.find(([name]) => name === period)?.[1]].join(" ");
  const ready = !!task.prompt.trim() && !!cron && !saving;
  return <Dialog open onOpenChange={open => { if (!open && !saving) close(); }}>
    <DialogContent className="au-dialog" closeOnBackdrop={!saving} closeOnEscape={!saving}>
      <DialogHeader className="au-editor-heading flex-row items-center justify-between border-0 px-[22px] pt-[22px] pb-0"><DialogTitle>{editing ? "编辑定时任务" : "设置定时任务"}</DialogTitle>
        <DialogCloseIcon aria-label="关闭" disabled={saving}><X size={16} strokeWidth={1.8} aria-hidden="true" /></DialogCloseIcon>
      </DialogHeader>
      <form onSubmit={event => {
        event.preventDefault();
        if (ready) save({...task, prompt: task.prompt.trim(), cron, recurring: !custom || task.recurring});
      }}>
        <div className="au-scroll">
          <textarea autoFocus aria-label="任务说明" maxLength={4000} placeholder="说明…" value={task.prompt}
            onChange={e => patch({prompt: e.target.value})} />
          <div className="au-fields">
            <div className="au-field">重复<Menu label={period} ariaLabel="重复周期" side="top"
              items={[...periods.map(([name]) => name), "自定义"].map(label => ({
                label, trailing: label === period ? <Check className="ml-auto" aria-hidden="true" /> : undefined, onSelect: () => setPeriod(label),
              }))} /></div>
            {custom ? <>
              <label className="au-field">Cron<input required aria-label="Cron" value={task.cron} onChange={e => patch({cron:e.target.value})}/></label>
              <div className="au-field">重复运行<Switch aria-label="重复运行" checked={task.recurring} onCheckedChange={recurring => patch({recurring})}/></div>
            </> : <div className="au-field">{t("automationView.time.label")}
              <div className="au-row">{t("automationView.time.local")}<TimePicker value={time} onChange={setTime}/></div>
            </div>}
          </div>
          <details>
            <summary>高级 <ChevronDown size={16} strokeWidth={1.8} aria-hidden="true" /></summary>
            <div className="au-field">通知<Menu side="top" label={notifications[execution.notification ?? "important"]} ariaLabel="通知"
              items={(Object.keys(notifications) as (keyof typeof notifications)[]).map(notification =>
                ({label:notifications[notification], onSelect:()=>configure({notification})}))}/></div>
            <ModelFields models={models} model={execution.model} patch={configure}/>
            <div className="au-field">项目<Menu side="top" ariaLabel="执行项目" label={projectLabel(execution.project)}
              items={[{label:"跟随当前项目",onSelect:()=>configure({project:null})},
                ...projects.map(p=>({label:p.name,icon:p.path===execution.project ? <Check/> : null,onSelect:()=>configure({project:p.path})}))]}/></div>
            <div className="au-field">权限<Menu side="top" ariaLabel="执行权限" label={execution.readOnly ? "只读" : "跟随系统"}
              items={[{label:"跟随系统",onSelect:()=>configure({readOnly:false})},{label:"只读",onSelect:()=>configure({readOnly:true})}]}/></div>
            <div className="au-field">每次运行时都开启新聊天<Switch aria-label="每次运行时都开启新聊天"
              checked={!execution.reuseSession} onCheckedChange={fresh => configure({reuseSession:!fresh})}/></div>
          </details>
        </div>
        <footer>
          {desktop && !editing && <Menu side="top" align="start" ariaLabel="任务模式" label={task.preview ? "仅预览" : "实际调度"}
            items={[{label:"仅预览",onSelect:()=>patch({preview:true})},{label:"实际调度",onSelect:()=>patch({preview:false})}]}/>}
          <div className="flex-1"/>
          <Button variant="secondary" disabled={saving} onClick={close}>取消</Button>
          <Button type="submit" disabled={!ready} loading={saving}>{editing ? "保存" : task.preview ? "创建预览" : "创建并启用"}</Button>
        </footer>
      </form>
    </DialogContent>
  </Dialog>;
}
