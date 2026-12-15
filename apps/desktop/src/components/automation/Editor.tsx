import { useState } from "react";
import { Check, ChevronDown, RotateCcw, X } from "lucide-react";
import { Popover } from "radix-ui";
import { useTranslation } from "react-i18next";
import type { HarnessActiveModelView as Model } from "../../harnessModelsApi";
import { Button } from "../shadcn/arc/button";
import { Switch } from "../shadcn/arc/switch";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { DropdownMenu, type DropdownMenuProps } from "../arc/dropdown-menu/dropdown-menu";
import { describe, effortLabel, modelKey, periods, type Task } from "./task";

export function Menu(props: DropdownMenuProps) {
  return <DropdownMenu align="end" {...props} className={"au-trigger " + (props.className || "")} popupClassName="au-menu" />;
}

export function ModelFields({ models, task, patch, compact = false }: {
  models: Model[]; task: Task; patch: (changes: Partial<Task>) => void; compact?: boolean;
}) {
  const selected = task.model ? models.find(m => modelKey(m) === task.model) : models[0];
  const providers = Array.from(new Set(models.map(m => m.providerId)));
  const label = selected?.displayName || selected?.modelName || (models.length ? "选择模型" : "未启用模型");
  const picker = <Menu label={label} ariaLabel="选择模型" disabled={!models.length} items={providers.map(id => {
    const group = models.filter(m => m.providerId === id);
    return { label: group[0].providerChannel || id, children: group.map(m => ({
      label: m.displayName || m.modelName, icon: selected === m ? <Check/> : null,
      onSelect: () => patch({model: modelKey(m), effort: m.reasoningEffort || m.defaultReasoningEffort || m.thinkingLevels[0]}),
    })) };
  })} />;
  const levels = selected?.thinkingDistinct?.length ? selected.thinkingDistinct : selected?.thinkingLevels || [];
  const current = [task.effort, selected?.reasoningEffort, selected?.defaultReasoningEffort].find(v => v && levels.includes(v)) || levels[0];
  const effort = <Menu label={effortLabel(current)} ariaLabel="推理强度" disabled={!levels.length}
    items={levels.map(value => ({label: effortLabel(value), onSelect: () => patch({effort: value})}))} />;
  return compact ? <div className="au-model">{picker}{levels.length > 0 && <Popover.Root>
    <Popover.Trigger asChild><Button variant="ghost" title="推理强度">{effortLabel(current)}</Button></Popover.Trigger>
    <Popover.Portal><Popover.Content className="au-panel au-effort" side="top" align="end" sideOffset={12} collisionPadding={12}>
      <div className="au-row"><strong>{effortLabel(current)}</strong>
        <Button variant="ghost" title="恢复默认强度" onClick={()=>patch({effort:undefined})}><RotateCcw/></Button>
      </div>
      <small>{label}</small>
      <input type="range" disabled={levels.length===1} aria-label="推理强度" aria-valuetext={effortLabel(current)}
        min={0} max={levels.length-1} value={levels.indexOf(current)}
        onChange={e=>patch({model:selected && modelKey(selected),effort:levels[+e.target.value]})}/>
    </Popover.Content></Popover.Portal>
  </Popover.Root>}</div> :
    <><div className="au-field">模型{picker}</div><div className="au-field">强度{effort}</div></>;
}

export function Editor({initial, editing, models, desktop, saving, close, save}: {
  initial: Task; editing: boolean; models: Model[]; desktop: boolean; saving: boolean;
  close: () => void; save: (task: Task) => void;
}) {
  const { t } = useTranslation();
  const [task, setTask] = useState(initial);
  const initialSchedule = describe(initial);
  const [period, setPeriod] = useState(initialSchedule.time && initial.recurring ? initialSchedule.frequency : "自定义");
  const [time, setTime] = useState(initialSchedule.time || "09:00");
  const patch = (changes: Partial<Task>) => setTask(old => ({...old, ...changes}));
  const [h,m] = time.split(":");
  const custom = period === "自定义";
  const cron = custom ? task.cron.trim() : time && [+m, +h, periods.find(([name]) => name === period)?.[1]].join(" ");
  const ready = !!task.prompt.trim() && !!cron && !saving;
  return <Dialog open onOpenChange={open => { if (!open && !saving) close(); }}>
    <DialogContent className="au-dialog" closeOnBackdrop={!saving} closeOnEscape={!saving}>
      <DialogHeader className="flex-row items-center justify-between"><DialogTitle>{editing ? "编辑定时任务" : "设置定时任务"}</DialogTitle>
        <Button variant="ghost" title="关闭" disabled={saving} onClick={close}><X size={16}/></Button>
      </DialogHeader>
      <form onSubmit={event => {
        event.preventDefault();
        if (ready) save({...task, prompt: task.prompt.trim(), cron, recurring: !custom || task.recurring});
      }}>
        <div className="au-scroll">
          <textarea autoFocus aria-label="任务说明" maxLength={4000} placeholder="说明…" value={task.prompt}
            onChange={e => patch({prompt: e.target.value})} />
          <div className="au-fields">
            <div className="au-field">重复<Menu label={period} ariaLabel="重复周期"
              items={[...periods.map(([name]) => name), "自定义"].map(label => ({label, onSelect: () => setPeriod(label)}))} /></div>
            {custom ? <>
              <label className="au-field">Cron<input required aria-label="Cron" value={task.cron} onChange={e => patch({cron:e.target.value})}/></label>
              <div className="au-field">重复运行<Switch aria-label="重复运行" checked={task.recurring} onCheckedChange={recurring => patch({recurring})}/></div>
            </> : <label className="au-field">时间<span>本地时间 <input aria-label="执行时间" type="time" required value={time} onChange={e => setTime(e.target.value)}/></span></label>}
          </div>
          {task.preview ? <details>
            <summary>高级 <ChevronDown size={14}/></summary>
            <div className="au-field">通知<Menu label={task.notify || "重要更新"} ariaLabel="通知"
              items={["重要更新","每次运行后","不通知"].map(label => ({label, onSelect: () => patch({notify: label})}))}/></div>
            <div className="au-field">每次运行时都开启新聊天<Switch aria-label="每次运行时都开启新聊天"
              checked={!!task.fresh} onCheckedChange={fresh => patch({fresh})}/></div>
            <ModelFields models={models} task={task} patch={patch}/>
          </details> : <p className="my-3 text-xs text-text-secondary">{t("automationView.expires")} 每次运行均开启新聊天。</p>}
        </div>
        <footer>
          {desktop && !editing && <Menu align="start" ariaLabel="任务模式" label={task.preview ? "仅预览" : "实际调度"}
            items={[{label:"仅预览",onSelect:()=>patch({preview:true})},{label:"实际调度",onSelect:()=>patch({preview:false})}]}/>}
          <div className="flex-1"/>
          <Button variant="secondary" disabled={saving} onClick={close}>取消</Button>
          <Button type="submit" disabled={!ready} loading={saving}>{editing ? "保存" : task.preview ? "创建预览" : "创建并启用"}</Button>
        </footer>
      </form>
    </DialogContent>
  </Dialog>;
}
