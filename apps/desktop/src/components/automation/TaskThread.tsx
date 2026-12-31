import { HoverInfo } from "../ui/HoverInfo";
import { SpringSurface } from "../ui/SpringSurface";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Popover } from "radix-ui";
import { Clock3, FileText, Folder, History, LayoutDashboard, List,
  Paperclip, Plus, Presentation, Puzzle, Table2, X } from "lucide-react";
import { getInvoke, listPlugins, listScheduledTaskRuns, scheduledOutputFiles, type AutomationExecution, type AutomationOutput, type AutomationSource, type ScheduledRun, type ScheduledRunEntry } from "../../api";
import { writeClipboardText } from "../../clipboard";
import { message } from "../message";
import type { AutomationProps } from "../AutomationView";
import type { ChatMessage } from "../../types";
import type { DropdownItem } from "../arc/dropdown-menu/dropdown-menu";
import { Button } from "../shadcn/arc/button";
import { Menu } from "./Editor";
import { describe, effortLabel, periods, projectLabel, receiptState, runLabel, type Task } from "./task";

type RunProps = {
  task: Task;
  runId?: string;
  onRun: (run: ScheduledRun | null) => void;
};

function RunHistory({task,runId,onRun}: RunProps) {
  const { t, i18n } = useTranslation();
  const [files,setFiles] = useState<string[] | null>([]);
  useEffect(()=>{
    let stale=false;
    setFiles([]);
    if (runId) scheduledOutputFiles(task.id,runId).then(paths=>{
      if (!stale) setFiles(paths);
    }).catch(()=>{if (!stale) setFiles(null);});
    return ()=>{stale=true;};
  },[task.id,runId,task.lastRun?.finished]);
  const [runs,setRuns] = useState<ScheduledRunEntry[]>([]);
  const [more,setMore] = useState(false);
  const [status,setStatus] = useState<"loading" | "ready" | "error">("loading");
  const request = useRef(0);
  async function load(before?:string) {
    const current = ++request.current;
    setStatus("loading");
    try {
      const page = await listScheduledTaskRuns(task.id,before);
      if (current !== request.current) return;
      const rows = page.slice(0,20);
      setRuns(old=>before ? [...old,...rows] : rows);
      setMore(page.length>20);
      setStatus("ready");
    } catch {
      if (current===request.current) setStatus("error");
    }
  }
  useEffect(()=>{
    void load();
    return ()=>{ request.current++; };
  },[task.id,task.lastRun?.runId,task.lastRun?.finished]);
  return <>
    <Button variant="ghost" className="w-full justify-start" onClick={()=>onRun(null)}>{t("automationView.thread.taskChat")}</Button>
    {files===null ? <small>{t("automationView.thread.outputFilesUnavailable")}</small> : files.map(path=>
      <HoverInfo key={path} content={t("automationView.thread.copyPath", {path})}>
        <Button variant="ghost" className="w-full justify-start" aria-label={t("automationView.thread.copyPath", {path})}
          onClick={()=>void writeClipboardText(path).then(()=>message.success(t("automationView.thread.copiedPath"))).catch(()=>message.error(t("automationView.thread.copyFailed")))}>
          <FileText/><span className="truncate">{t(outputLabels[path.split(".").pop() ?? ""] ?? "automationView.thread.outputFile")}</span>
        </Button>
      </HoverInfo>)}
    {runs.map(run=><button type="button" className="au-run" key={run.runId}
      aria-current={runId===run.runId} onClick={()=>onRun(run)}>
      <span>{new Date(run.acceptedAt).toLocaleString(i18n.language)}<small>{run.manual?t("automationView.thread.manualRun"):t("automationView.thread.scheduledRun")}</small></span>
      <small>{runLabel({lastRun:run}, t)}</small>
    </button>)}
    {status==="loading" && <small role="status">{t("automationView.thread.loading")}</small>}
    {status==="ready" && !runs.length && <small>{t("automationView.thread.noRuns")}</small>}
    {status==="error" ? <Button variant="ghost" onClick={()=>void load()}>{t("automationView.thread.loadFailed")}</Button> :
      more && <Button variant="ghost" disabled={status==="loading"} onClick={()=>void load(runs[runs.length-1]?.runId)}>{t("automationView.thread.loadEarlier")}</Button>}
  </>;
}

const outputLabels: Record<string,string> = {
  docx: "automationView.thread.document",
  pptx: "automationView.thread.presentation",
  xlsx: "automationView.thread.spreadsheet",
  html: "automationView.thread.site",
};

export function TaskThread({task, messages, patch, titleItems, edit, renderChat, runId, onRun, configure, saving}: RunProps & Pick<AutomationProps,"messages" | "renderChat"> & {
  configure: (changes:AutomationExecution)=>void; saving:boolean;
  patch: (changes: Partial<Task>) => void;
  titleItems: DropdownItem[]; edit: () => void;
}) {
  const [panel, setPanel] = useState<"info" | "history" | null>(null);
  const [presentPanel, setPresentPanel] = useState<typeof panel>(null);
  const infoButton = useRef<HTMLButtonElement>(null);
  const historyButton = useRef<HTMLButtonElement>(null);
  const [plugins, setPlugins] = useState<Awaited<ReturnType<typeof listPlugins>>>();
  const file = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const chat = useRef<HTMLDivElement>(null);
  const { t, i18n } = useTranslation();
  const { frequency, time } = describe(task);
  const preset = time && task.recurring;
  const frequencyLabel = frequency === "once" ? t("automationView.once") : frequency === "custom"
    ? t("automationView.custom") : t("automationView.receipt.periods." + periods.findIndex(([name]) => name === frequency));
  const displaySchedule = preset ? frequencyLabel + " " + time : task.cron + (task.recurring ? "" : " · " + t("automationView.once"));
  const {model, project, readOnly, reuseSession} = task.execution ?? {};
  const historyLabel = task.preview ? t("automationView.thread.sessionHistory") : t("automationView.thread.runHistory");
  useEffect(() => {
    if (panel !== "info") return;
    let stale = false;
    listPlugins().then(rows => {
      if (!stale) setPlugins(rows.filter(p => p.installed && p.enabled && p.available));
    }).catch(() => { if (!stale) setPlugins([]); });
    return () => { stale = true; };
  }, [panel]);

  const bound = task.execution?.sources ?? [];
  const requested = task.execution?.outputs ?? [];
  function add(...sources:AutomationSource[]) {
    const unique = new Map([...bound,...sources].map(s=>[s.kind==="plugin" ? "plugin:"+s.id : s.kind+":"+s.path,s]));
    configure({sources:[...unique.values()]});
  }
  async function pick(directory:boolean) {
    if (!getInvoke()) return (directory ? folder : file).current?.click();
    if (!task.preview && !project) return message.error(t("automationView.thread.selectProjectFirst"));
    try {
      const dialog=await import("@tauri-apps/plugin-dialog");
      const paths=await dialog.open({directory,multiple:true,defaultPath:project ?? undefined});
      if (paths?.length) add(...paths.map((path):AutomationSource=>({kind:directory?"folder":"file",path})));
    } catch(e) { message.error(String(e)); }
  }
  const local = [
    { label: t("automationView.thread.addFile"), icon: <Paperclip/>, onSelect: () => void pick(false) },
    { label: t("automationView.thread.addFolder"), icon: <Folder/>, onSelect: () => void pick(true) },
  ];
  const sources = [
    {label: t("automationView.thread.usePlugin"), icon: <Puzzle/>, children: plugins?.length ?
      plugins.map(p => ({label:p.display_name || p.name, onSelect: () => add({kind:"plugin",id:p.id})})) :
      [{label: plugins ? t("automationView.thread.noPlugins") : t("automationView.thread.loading"), disabled:true}]},
    {label: t("automationView.thread.addFileOrFolder"), icon: <Paperclip/>, children: local},
  ];
  const names={document:t("automationView.thread.document"),slides:t("automationView.thread.presentation"),spreadsheet:t("automationView.thread.spreadsheet"),site:t("automationView.thread.site")};
  const outputs = (Object.keys(names) as AutomationOutput[]).map((kind,i) => ({
    label:t("automationView.thread.createOutputType", {name:names[kind]}), icon:[<FileText/>,<Presentation/>,<Table2/>,<LayoutDashboard/>][i],
    disabled:requested.includes(kind),
    onSelect: () => configure({outputs:[...requested,kind]}),
  }));
  function section(field: "outputs" | "sources", title: string, empty: string, items: DropdownItem[]) {
    const rows = field==="outputs" ? requested.map(kind=>names[kind]) : bound.map(s=>s.kind==="plugin" ?
      t("automationView.thread.pluginSource", {name: plugins?.find(p=>p.id===s.id)?.display_name || s.id}) : s.path);
    return <section>
      <div className="au-row">{title}<Menu disabled={saving} label="" ariaLabel={t("automationView.thread.addItem", {title})} icon={<Plus/>} items={items}/></div>
      {!rows.length && <Menu disabled={saving} label={empty} align="start" className="au-hint" items={items}/>}
      {rows.map((name,index) => <div className="au-row" key={index}><HoverInfo content={name}><span className="truncate">{name.split(/[\\/]/).pop() || name}</span></HoverInfo>
        <HoverInfo content={t("automationView.thread.removeItem", {name})}>
          <Button disabled={saving} variant="ghost" className="ui-icon-button" aria-label={t("automationView.thread.removeItem", {name})} onClick={() => configure(field==="outputs" ?
            {outputs:requested.filter((_,i)=>i!==index)} : {sources:bound.filter((_,i)=>i!==index)})}><X/></Button>
        </HoverInfo>
      </div>)}
    </section>;
  }
  const intro: ChatMessage[] = [{
    id: task.id, role: "user", content: task.prompt + "\n\n" + t("automationView.receipt.schedule", {schedule: displaySchedule}),
  }, {
    id: task.id + "-receipt", role: "assistant",
    content: t("automationView.receipt." + receiptState(task), {
      schedule: preset ? displaySchedule : "`" + displaySchedule + "`",
      next: task.nextRunAt ? new Date(task.nextRunAt).toLocaleString(i18n.language) : "",
    }),
  }];
  const questions = [intro[0], ...messages.filter(row => row.role === "user")];
  function popup(id: "info" | "history", label: string, icon: ReactNode, content: ReactNode) {
    const trigger = id === "info" ? infoButton : historyButton;
    return <Popover.Root open={panel === id} onOpenChange={open => {
      if (open) setPresentPanel(id);
      setPanel(current => open ? id : current === id ? null : current);
    }}>
      <HoverInfo content={label} suspended={panel === id}>
        <Popover.Trigger asChild ref={trigger}>
          <Button variant="ghost" className="ui-icon-button" aria-label={label}>{icon}</Button>
        </Popover.Trigger>
      </HoverInfo>
      <Popover.Portal forceMount={presentPanel === id || undefined}>
        <Popover.Content asChild className="au-panel" data-panel={id} aria-label={label} align="end" sideOffset={6} collisionPadding={10}>
          <SpringSurface reveal="liquid" anchor={trigger}
            onMotionExit={() => setPresentPanel(current => current === id ? null : current)}>
            <div className="au-row au-panel-heading">{label}
              <HoverInfo content={t("automationView.thread.closeMenu")}>
                <Popover.Close asChild><Button variant="ghost" className="ui-icon-button" aria-label={t("automationView.thread.closeMenu")}><X/></Button></Popover.Close>
              </HoverInfo>
            </div>
            {content}
          </SpringSurface>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>;
  }
  const header = (
    <div className="au-bar">
      <Menu liquid label={task.title} ariaLabel={t("automationView.thread.taskMenu")} align="start" items={titleItems}/>
      <HoverInfo content={project}><small className="truncate">{task.preview ? t("automationView.thread.preview") : t("automationView.thread.scheduled")}{project && " · " + projectLabel(project)}</small></HoverInfo>
      <div className="flex-1"/>
      {popup("info", t("automationView.thread.taskInfo"), <List/>, <>
        <button type="button" className="au-row au-edit" onClick={()=>{setPanel(null); edit();}}>
          <Clock3/><span className="truncate">{task.title}</span><small>{displaySchedule}</small>
        </button>
        <div className="au-row">{t("automationView.thread.model")}<span className="truncate">{model ? model.modelName + " · " + effortLabel(model.reasoningEffort ?? undefined, t) : t("automationView.thread.followSystem")}</span></div>
        <div className="au-row">{t("automationView.thread.project")}<HoverInfo content={project}><span className="truncate">{projectLabel(project) || t("automationView.thread.followSystem")}</span></HoverInfo></div>
        <div className="au-row">{t("automationView.thread.permission")}<span>{readOnly ? t("automationView.thread.readOnly") : t("automationView.thread.followSystem")}</span></div>
        <div className="au-row">{t("automationView.thread.chat")}<span>{reuseSession ? t("automationView.thread.reuseChat") : t("automationView.thread.newChat")}</span></div>
        {section("outputs",t("automationView.thread.outputs"),t("automationView.thread.createOutput"),outputs)}
        {section("sources",t("automationView.thread.sources"),t("automationView.thread.attachSource"),sources)}
      </>)}
      {popup("history", historyLabel, <History/>, task.preview ? questions.map((turn,i)=>
        <button key={turn.id ?? i} type="button" className="au-run" onClick={() => {
          setPanel(null);
          chat.current?.querySelector(`[data-user-message-id="${CSS.escape(turn.id ?? "")}"]`)?.scrollIntoView({block:"start"});
        }}>
          <span className="truncate">{turn.content}</span>
        </button>
      ) : <RunHistory task={task} runId={runId} onRun={run=>{setPanel(null); onRun(run);}}/>)}
    </div>
  );
  return <div className="au-thread">
    <div className="au-body">
      <div className="au-center" ref={chat}>
        {renderChat({header, intro, draft: {value: task.draft, onChange: draft => patch({draft})}})}
      </div>
    </div>
    <input hidden multiple type="file" ref={file} onChange={e=>{
      add(...Array.from(e.target.files || [], (f):AutomationSource => ({kind:"file",path:f.name}))); e.target.value="";
    }}/>
    <input hidden multiple type="file" ref={folder} {...{webkitdirectory:""}} onChange={e=>{
      const name = e.target.files?.[0]?.webkitRelativePath.split("/")[0];
      if (name) add({kind:"folder",path:name+"/"});
      e.target.value="";
    }}/>
  </div>;
}
