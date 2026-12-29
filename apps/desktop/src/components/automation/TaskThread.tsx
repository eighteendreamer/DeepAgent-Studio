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
    <Button variant="ghost" className="w-full justify-start" onClick={()=>onRun(null)}>任务对话</Button>
    {files===null ? <small>无法查询输出文件</small> : files.map(path=>
      <HoverInfo key={path} content={"复制路径 · "+path}>
        <Button variant="ghost" className="w-full justify-start" aria-label={"复制路径 · "+path}
          onClick={()=>void writeClipboardText(path).then(()=>message.success("已复制路径")).catch(()=>message.error("复制失败"))}>
          <FileText/><span className="truncate">{outputLabels[path.split(".").pop() ?? ""] ?? "输出文件"}</span>
        </Button>
      </HoverInfo>)}
    {runs.map(run=><button type="button" className="au-run" key={run.runId}
      aria-current={runId===run.runId} onClick={()=>onRun(run)}>
      <span>{new Date(run.acceptedAt).toLocaleString()}<small>{run.manual?"手动运行":"定时运行"}</small></span>
      <small>{runLabel({lastRun:run})}</small>
    </button>)}
    {status==="loading" && <small role="status">正在加载…</small>}
    {status==="ready" && !runs.length && <small>暂无执行记录</small>}
    {status==="error" ? <Button variant="ghost" onClick={()=>void load()}>加载失败，点击重试</Button> :
      more && <Button variant="ghost" disabled={status==="loading"} onClick={()=>void load(runs[runs.length-1]?.runId)}>加载更早记录</Button>}
  </>;
}

const outputLabels: Record<string,string> = {docx:"文档 · DOCX",pptx:"演示文稿 · PPTX",xlsx:"电子表格 · XLSX",html:"站点 · HTML"};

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
  const { schedule, frequency, time } = describe(task);
  const preset = time && task.recurring;
  const displaySchedule = i18n.language !== "en" ? schedule : preset
    ? t("automationView.receipt.periods." + periods.findIndex(([name]) => name === frequency)) + " " + time
    : task.cron + (task.recurring ? "" : " · " + t("automationView.once"));
  const {model, project, readOnly, reuseSession} = task.execution ?? {};
  const historyLabel = task.preview ? "会话记录" : "执行记录";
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
    if (!task.preview && !project) return message.error("请先在高级设置中选择固定项目");
    try {
      const dialog=await import("@tauri-apps/plugin-dialog");
      const paths=await dialog.open({directory,multiple:true,defaultPath:project ?? undefined});
      if (paths?.length) add(...paths.map((path):AutomationSource=>({kind:directory?"folder":"file",path})));
    } catch(e) { message.error(String(e)); }
  }
  const local = [
    { label: "添加文件", icon: <Paperclip/>, onSelect: () => void pick(false) },
    { label: "添加文件夹", icon: <Folder/>, onSelect: () => void pick(true) },
  ];
  const sources = [
    {label: "使用插件", icon: <Puzzle/>, children: plugins?.length ?
      plugins.map(p => ({label:p.display_name || p.name, onSelect: () => add({kind:"plugin",id:p.id})})) :
      [{label: plugins ? "暂无可用插件" : "加载中…", disabled:true}]},
    {label: "添加文件或文件夹", icon: <Paperclip/>, children: local},
  ];
  const names={document:"文档",slides:"演示文稿",spreadsheet:"电子表格",site:"站点"};
  const outputs = (Object.keys(names) as AutomationOutput[]).map((kind,i) => ({
    label:"创建" + names[kind], icon:[<FileText/>,<Presentation/>,<Table2/>,<LayoutDashboard/>][i],
    disabled:requested.includes(kind),
    onSelect: () => configure({outputs:[...requested,kind]}),
  }));
  function section(field: "outputs" | "sources", title: string, empty: string, items: DropdownItem[]) {
    const rows = field==="outputs" ? requested.map(kind=>names[kind]) : bound.map(s=>s.kind==="plugin" ?
      "插件 · "+(plugins?.find(p=>p.id===s.id)?.display_name || s.id) : s.path);
    return <section>
      <div className="au-row">{title}<Menu disabled={saving} label="" ariaLabel={"添加" + title} icon={<Plus/>} items={items}/></div>
      {!rows.length && <Menu disabled={saving} label={empty} align="start" className="au-hint" items={items}/>}
      {rows.map((name,index) => <div className="au-row" key={index}><HoverInfo content={name}><span className="truncate">{name.split(/[\\/]/).pop() || name}</span></HoverInfo>
        <HoverInfo content={"移除" + name}>
          <Button disabled={saving} variant="ghost" className="ui-icon-button" aria-label={"移除" + name} onClick={() => configure(field==="outputs" ?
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
              <HoverInfo content="关闭菜单">
                <Popover.Close asChild><Button variant="ghost" className="ui-icon-button" aria-label="关闭菜单"><X/></Button></Popover.Close>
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
      <Menu liquid label={task.title} ariaLabel="任务菜单" align="start" items={titleItems}/>
      <HoverInfo content={project}><small className="truncate">{task.preview ? "预览" : "实际调度"}{project && " · " + projectLabel(project)}</small></HoverInfo>
      <div className="flex-1"/>
      {popup("info", "任务信息", <List/>, <>
        <button type="button" className="au-row au-edit" onClick={()=>{setPanel(null); edit();}}>
          <Clock3/><span className="truncate">{task.title}</span><small>{schedule}</small>
        </button>
        <div className="au-row">模型<span className="truncate">{model ? model.modelName + " · " + effortLabel(model.reasoningEffort ?? undefined) : "跟随系统"}</span></div>
        <div className="au-row">项目<HoverInfo content={project}><span className="truncate">{projectLabel(project)}</span></HoverInfo></div>
        <div className="au-row">权限<span>{readOnly ? "只读" : "跟随系统"}</span></div>
        <div className="au-row">聊天<span>{reuseSession ? "复用上次聊天" : "每次新建"}</span></div>
        {section("outputs","输出内容","创建输出内容",outputs)}
        {section("sources","来源","附加文件或连接应用",sources)}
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
