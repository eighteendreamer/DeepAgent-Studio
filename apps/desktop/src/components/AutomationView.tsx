import { HoverInfo } from "./ui/HoverInfo";
import { startTransition, useEffect, useEffectEvent, useState, useRef, useMemo } from "react";
import { createPortal } from "react-dom";
import { Archive, CalendarCheck, Check, CirclePause, CirclePlay, Clock, Copy, Ellipsis, FolderInput,
  GitFork, Link, ListFilter, Pencil, Pin, Plus, RefreshCw, RotateCw, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { cancelRun, manageScheduledTask, runScheduledTaskNow, setScheduledTaskEnabled, updateScheduledTask } from "../api";
import { runLabel } from "./automation/task";
import type { ScheduledRun } from "../api";
import { automationLink, createAutomationViaChat, createScheduledTask, deleteScheduledTask, getInvoke, scheduledTaskPage, getScheduledTask, openAutomationWindow, type ScheduledPage } from "../api";
import { getHarnessModelSelection, listActiveHarnessModels, type HarnessActiveModelView } from "../harnessModelsApi";
import type { ChatMessage, Project } from "../types";
import { writeClipboardText } from "../clipboard";
import { sessionCopyItems } from "./ChatSessionMenu";
import { message } from "./message";
import { LoadMore } from "./ui/ListBatch";
import { Button } from "./shadcn/arc/button";
import Toast from "./shadcn/arc/toast";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "./shadcn/dialog";
import { Editor, Menu } from "./automation/Editor";
import { TaskThread } from "./automation/TaskThread";
import { describe, fromSchedule, previewDeadline, subtitle, type Task } from "./automation/task";
import "./automation/automation.css";

export interface TaskChatOptions {
  header: React.ReactNode;
  intro: ChatMessage[];
  draft: {value: string; onChange: (value: string) => void};
}

export interface AutomationProps {
  active: boolean;
  sidebar: HTMLElement | null;
  projects: Project[];
  selectedId: string;
  requestedRun?: ScheduledRun;
  copyActions?: Parameters<typeof sessionCopyItems>[0];
  messages: ChatMessage[];
  chatReady: boolean;
  showRun: (taskId:string,run:ScheduledRun | null) => void;
  renderChat: (options: TaskChatOptions) => React.ReactNode;
  onRecent: (rows: {id: string; title: string}[]) => void;
  onSelect: (id: string) => void;
}

const filterKeys = ["all", "enabled", "paused", "archived", "exhausted"] as const;
const group = (task: Task) => task.archived ? 3 : task.exhausted ? 4 : task.paused ? 2 : 1;
const desktop = !!getInvoke();
const newId = () => "preview-" + crypto.randomUUID();

export function AutomationView({ active, sidebar, projects, selectedId: id, requestedRun, onRecent, onSelect, copyActions, chatReady, showRun, renderChat, messages }: AutomationProps) {
  const { t, i18n } = useTranslation();
  const filters = filterKeys.map(key => t(`automationView.filters.${key}`));
  const [tasks,setTasks] = useState<Task[]>([]);
  const [query,setQuery] = useState("");
  const [searching,setSearching] = useState(false);
  const [filter,filterBy] = useState(0);
  const [editor,setEditor] = useState<Task | null>(null);
  const [confirm,setConfirm] = useState<{task:Task; action:"delete"|"rename"} | null>(null);
  const [models,setModels] = useState<HarnessActiveModelView[]>([]);
  const [saving,setSaving] = useState(false);
  const [loading,setLoading] = useState(desktop);
  const [error,setError] = useState(false);
  const [toast,notify] = useState("");
  const seq = useRef(0);
  const refreshing = useRef(false);
  const [hasMore,setHasMore] = useState(false);
  const [recentRows,setRecentRows] = useState<ScheduledPage["recent"]>([]);
  const [detail,setDetail] = useState<Task|null>(null);
  const [pending,setPending] = useState<Task|null>(null);
  const [detailError,setDetailError] = useState<{id:string;missing:boolean}>();
  const [refreshKey,reload] = useState(0);
  const loaded = useRef(0);
  const criteria = useRef({query,filter});
  const drafts = useRef(new Map<string,string>());
  const row = tasks.find(t=>t.id===id);
  const selected = row?.preview ? row : detail?.id===id ? detail : undefined;
  const status = row ?? selected;
  const heading = pending ?? row;
  useEffect(()=>{setPending(null);},[id]);
  useEffect(()=>{
    if(!desktop || !active || !id || row?.preview) return;
    let stale=false;
    getScheduledTask(id).then(task=>{
      if(stale) return;
      if (!task) {setDetail(null);setDetailError({id,missing:true});return;}
      setDetailError(undefined);
      startTransition(()=>setDetail(old=>{
        if(old?.id===id && old.revision===task.revision && old.lastRun?.runId===task.lastRun?.runId &&
          old.lastRun?.state===task.lastRun?.state && old.nextRunAt===task.nextRunAt) return old;
        return {...fromSchedule(task),draft:drafts.current.get(id)??""};
      }));
    }).catch(()=>{if(!stale)setDetailError({id,missing:false});});
    return ()=>{stale=true;};
  },[active,id,status?.preview,status?.revision,status?.lastRun?.runId,status?.lastRun?.state,status?.exhausted,refreshKey]);
  const [pinnedRun, setPinnedRun] = useState<{id:string; run:ScheduledRun | null}>();
  const [runDrafts, setRunDrafts] = useState<Record<string,string>>({});
  const currentRun = pinnedRun?.id === id ? pinnedRun.run : selected?.lastRun;
  useEffect(()=>{
    if (requestedRun) setPinnedRun({id,run:requestedRun});
    else setPinnedRun(undefined);
  },[id,requestedRun]);
  useEffect(() => {
    if (active && id && selected && !selected.preview) showRun(id, currentRun ?? null);
  }, [active,id,selected?.preview,currentRun?.runId,currentRun?.finished,showRun]);
  const shouldLoadModels = active && !!editor;

  async function refresh(mode: "foreground" | "background" | "append" = "foreground") {
    if (!desktop || !active) return;
    const silent = mode === "background";
    if (silent && refreshing.current) return;
    refreshing.current = true;
    const append = mode === "append";
    const current = ++seq.current;
    const offset = append ? loaded.current : 0;
    const {query,filter}=criteria.current;
    if (!silent) setLoading(true);
    try {
      const page = await scheduledTaskPage(query,filter,offset);
      if (seq.current !== current) return;
      while(!append && page.more && page.rows.length<loaded.current){
        const next=await scheduledTaskPage(query,filter,page.rows.length);
        if(seq.current!==current)return;
        page.rows.push(...next.rows);
        page.more=next.more;
      }
      loaded.current=offset+page.rows.length;
      setTasks(old => {
        const unique=new Map(old.filter(task=>append || task.preview).map(task=>[task.id,task]));
        for(const s of page.rows) unique.set(s.id,{...s,preview:false,summary:true,prompt:"",draft:""});
        return Array.from(unique.values());
      });
      if(!append)setRecentRows(page.recent);
      setHasMore(page.more);
      setError(false);
    } catch {
      if (seq.current === current && !silent) setError(true);
    } finally {
      if (seq.current === current) {
        refreshing.current = false;
        if (!silent) setLoading(false);
      }
    }
  }
  const backgroundRefresh=useEffectEvent(async()=>{
    if(document.hidden || !active)return;
    if(id && !row)reload(k=>k+1);
    await refresh("background");
  });
  function search(value:string) {
    setQuery(value);
    if(criteria.current.query===value)return;
    criteria.current={query:value,filter};
    loaded.current=0;
    void refresh();
  }
  useEffect(()=>{
    loaded.current=0;
    criteria.current={query,filter};
    void refresh();
    return ()=>{seq.current++;};
  },[active,filter]);
  useEffect(() => {
    if (!active || !desktop) return;
    let stale = false;
    let timer: number;
    async function poll() {
      await backgroundRefresh();
      if (!stale) timer = window.setTimeout(poll, 3000);
    }
    timer=window.setTimeout(poll,3000);
    const visible = ()=>{if(!stale)void backgroundRefresh();};
    document.addEventListener("visibilitychange",visible);
    const unlisten = import("@tauri-apps/api/event").then(({listen}) =>
      listen("deepagent:scheduled-run-changed", () => { if (!stale) visible(); }));
    return () => {
      stale = true;
      document.removeEventListener("visibilitychange",visible);
      window.clearTimeout(timer);
      void unlisten.then(stop => stop()).catch(()=>{});
    };
  }, [active]);
  const titles = useRef(new Map<string,string>());
  titles.current = new Map(tasks.map(task=>[task.id, task.title]));
  if(selected)titles.current.set(selected.id,selected.title);
  useEffect(() => {
    if (!active || !desktop) return;
    const unlisten = import("@tauri-apps/api/event").then(({listen}) =>
      listen<[string,string,string]>("deepagent:scheduled-notice", ({payload:[taskId,,status]}) => {
        const title = titles.current.get(taskId);
        if (title && !document.hidden && document.hasFocus()) notify(title + (status==="completed" ? " · " + t("automationView.runtime.completed") : status==="interrupted" ? " · " + t("automationView.runtime.interrupted") : " · " + t("automationView.runtime.failed")));
      }));
    return ()=>{ void unlisten.then(stop=>stop()).catch(()=>{}); };
  },[active]);
  useEffect(() => {
    if (!shouldLoadModels || !desktop) return;
    let stale = false;
    Promise.all([listActiveHarnessModels(), getHarnessModelSelection().catch(()=>null)]).then(([rows,selection]) => {
      const current = rows.find(m=>m.providerId===selection?.providerId && m.modelName===selection?.modelName);
      if (!stale) setModels(current ? [current,...rows.filter(m=>m!==current)] : rows);
    }).catch(() => { if (!stale) { setModels([]); message.error(t("automationView.runtime.modelsLoadFailed")); } });
    return () => { stale = true; };
  }, [shouldLoadModels]);
  const recent = useMemo(() => [...tasks.filter(task => task.preview && !task.archived),...recentRows].sort((a,b)=>b.createdAt-a.createdAt)
    .slice(0,5).map(({id,title})=>({id,title})), [tasks,recentRows]);
  const lastRecent = useRef("");
  useEffect(() => {
    const signature = JSON.stringify(recent);
    if (lastRecent.current !== signature) {
      lastRecent.current = signature;
      onRecent(recent);
    }
  }, [recent,onRecent]);
  useEffect(() => {
    if(active && selected?.archived)filterBy(3);
    else if(active && selected && filter===3)filterBy(0);
  }, [active,id,selected?.archived,requestedRun]);
  const filtered = useMemo(()=>tasks.filter(task => (filter ? group(task)===filter : !task.archived)
    && (!task.preview || (task.title+" "+task.prompt).toLowerCase().includes(query.trim().toLowerCase())))
    .sort((a,b)=>group(a)-group(b)||Number(!!b.pinned)-Number(!!a.pinned)||b.createdAt-a.createdAt),[tasks,filter,query]);
  const rows=filtered;
  const more=hasMore && <LoadMore disabled={loading} onClick={()=>void refresh("append")}/>;

  function patch(task: Task, changes: Partial<Task>) {
    if(!task.preview){
      if(changes.draft!==undefined)drafts.current.set(task.id,changes.draft);
      setDetail(old=>old?.id===task.id ? {...old,...changes}:old);
      if(changes.draft!==undefined)return;
    }
    setTasks(old => old.map(row=>row.id===task.id ? {...row,...changes} : row));
  }
  function open(task:Task) {
    setPinnedRun(undefined);
    setPending(task.id!==id && !task.preview ? task : null);
    if(task.preview)onSelect(task.id);
    else startTransition(()=>onSelect(task.id));
  }
  function add(task:Task) {
    if(!task.preview)setDetail(task);
    setTasks(old=>[task,...old.filter(row=>row.id!==task.id)]);
    search(""); filterBy(0); open(task);
  }
  function create(prompt="",cron="0 9 * * *") {
    setEditor(fromSchedule({id:"",cron,prompt,recurring:true,createdAt:Date.now(),nextRunAt:null},true));
  }
  function edit(task:Task) {
    if(!task.summary){setEditor(task);return;}
    void getScheduledTask(task.id).then(full=>{
      if(full)setEditor(fromSchedule(full));
      else message.error(t("automationView.runtime.taskRemoved"));
    }).catch(e=>message.error(String(e)));
  }
  async function save(task:Task) {
    if (saving) return;
    setSaving(true);
    try {
      if (!task.preview) {
        const saved = task.id ? await updateScheduledTask(task) : await createScheduledTask(task.cron,task.prompt,task.recurring,task.execution);
        if (task.id) patch(task,{...saved,title:saved.title || task.title,lastRun:task.lastRun});
        else add(fromSchedule(saved));
        void refresh();
        notify(t(task.id ? "automationView.runtime.taskSaved" : "automationView.runtime.taskEnabled", { next: saved.nextRunAt ? new Date(saved.nextRunAt).toLocaleString() : t("automationView.runtime.noNextRun") }));
        setConfirm(null);
      } else {
        const nextRunAt = previewDeadline(task.cron);
        if (task.id) patch(task,{...task,nextRunAt});
        else add({...task,id:newId(),title:task.prompt.split("\n")[0].slice(0,48),createdAt:Date.now(),nextRunAt});
        notify(t(task.id ? "automationView.runtime.previewSaved" : "automationView.runtime.previewCreated"));
      }
      setEditor(null);
    } catch (e) { message.error(String(e)); }
    finally { setSaving(false); }
  }
  async function remove(task:Task) {
    setSaving(true);
    try {
      if (!task.preview) await deleteScheduledTask(task.id,task.revision);
      drafts.current.delete(task.id);
      if(!task.preview)void refresh();
      setTasks(old=>old.filter(row=>row.id!==task.id));
      if (task.id === id) onSelect("");
      setConfirm(null);
      notify(t("automationView.runtime.taskDeleted"));
    } catch (e) { message.error(String(e)); }
    finally { setSaving(false); }
  }
  async function copy(text:string) {
    try { await writeClipboardText(text); notify(t("automationView.runtime.copied")); }
    catch { message.error(t("automationView.runtime.clipboardFailed")); }
  }
  async function operate(task:Task, action:"toggle"|"run"|"stop") {
    if (saving) return;
    setSaving(true);
    try {
      if (action==="toggle") {
        const paused = !task.paused;
        const updated = task.preview ? task : await setScheduledTaskEnabled(task,!paused);
        patch(task,{paused, revision:updated.revision,nextRunAt:updated.nextRunAt});
        notify(!paused ? t("automationView.runtime.taskResumed", { next: updated.nextRunAt ? new Date(updated.nextRunAt).toLocaleString() : t("automationView.runtime.noNextRun") }) :
          task.lastRun && !task.lastRun.finished ? t("automationView.runtime.pausedFutureRuns") : t("automationView.runtime.taskPaused"));
      } else if (action==="run") {
        const lastRun = await runScheduledTaskNow(task.id);
        open(task);
        patch(task,{lastRun});
        notify(t("automationView.runtime.runSubmitted"));
      } else if (task.lastRun) {
        const ack = await cancelRun(task.lastRun.runId);
        notify(ack.accepted ? t("automationView.runtime.stoppingTask") : t("automationView.runtime.runEnded"));
      }
    } catch(e) { message.error(String(e)); }
    finally { setSaving(false); if (!task.preview) void refresh(); }
  }
  async function manage(task:Task,action:"pin"|"archive"|"fork") {
    if(saving) return;
    setSaving(true);
    try {
      const saved=task.preview ? null : await manageScheduledTask(task,action);
      if(action==="fork") {
        const fork=saved ? fromSchedule(saved) : {...task,id:newId(),draft:"",lastRun:null,
          exhausted:false,title:task.title+" · "+t("automationView.runtime.forkSuffix"),paused:true,pinned:false,archived:false,createdAt:Date.now()};
        add(fork);
        notify(t("automationView.runtime.forkCreated"));
      } else if(action==="archive") {
        const archived=!task.archived;
        patch(task,{archived,paused:true,revision:saved?.revision,nextRunAt:null});
        filterBy(archived ? 3 : 0);
        notify(archived ? (task.lastRun && !task.lastRun.finished ? t("automationView.runtime.archivedRunningContinues") : t("automationView.runtime.archived")) : t("automationView.runtime.unarchivedPaused"));
      } else {
        patch(task,{pinned:!task.pinned,revision:saved?.revision});
        notify(task.pinned ? t("automationView.runtime.unpinned") : t("automationView.runtime.pinned"));
      }
    } catch(e) { message.error(String(e)); }
    finally { setSaving(false); if(!task.preview) void refresh(); }
  }
  function managementItems(task:Task) {
    return [
      {label:task.pinned?t("automationView.actions.unpin"):t("automationView.actions.pin"),icon:<Pin/>,disabled:saving,onSelect:()=>void manage(task,"pin")},
      {label:t("automationView.actions.fork"),icon:<GitFork/>,disabled:saving,onSelect:()=>void manage(task,"fork")},
      {label:task.archived?t("automationView.actions.unarchive"):t("automationView.actions.archive"),icon:<Archive/>,disabled:saving,onSelect:()=>void manage(task,"archive")},
    ];
  }
  function itemMenu(task:Task) {
    const running = task.lastRun && !task.lastRun.finished;
    return [
      {label:task.paused?t("automationView.actions.resume"):t("automationView.actions.pause"),icon:task.paused?<CirclePlay/>:<CirclePause/>,disabled:saving || task.exhausted || task.archived,
        onSelect:()=>void operate(task,"toggle")},
      !task.preview ? {label:running?t("automationView.actions.stopRun"):t("automationView.actions.runNow"),icon:running?<CirclePause/>:<CirclePlay/>,disabled:saving || (!!task.archived && !running),
        onSelect:()=>void operate(task,running?"stop":"run")} : {label:t("automationView.actions.fillChat"),icon:<RotateCw/>,disabled:task.archived,onSelect:()=>{
        open(task); patch(task,{draft:[task.draft,task.prompt].filter(Boolean).join("\n")});
      }},
      {label:t("automationView.actions.edit"),icon:<Pencil/>,onSelect:()=>edit(task)},
      {label:t("automationView.actions.copyLink"),icon:<Link/>,disabled:task.preview,onSelect:()=>copy(automationLink(task.id))},
      {label:t("automationView.actions.delete"),icon:<Trash2/>,destructive:true,onSelect:()=>setConfirm({task,action:"delete"})},
      ...managementItems(task),
    ];
  }
  function titleMenu(task:Task) {
    const move = (project: string | null) => void save({...task, execution:{...task.execution, project}});
    return [
      {label:t("automationView.actions.rename"),icon:<Pencil/>,onSelect:()=>setConfirm({task,action:"rename"})},
      ...managementItems(task),
      {label:t("automationView.actions.copy"),icon:<Copy/>,children:sessionCopyItems({ ...(copyActions ?? {
        onCopyDeepLink: task.preview ? undefined : () => copy(automationLink(task.id)),
        onCopy: () => copy(`# ${task.title}\n\n${task.prompt}\n\n${t("automationView.runtime.scheduleLabel")}${describe(task).schedule}`),
      }), t })},
      {label:t("automationView.actions.editSchedule"),icon:<Clock/>,onSelect:()=>edit(task)},
      itemMenu(task)[4],
      {label:t("automationView.actions.moveProject"),icon:<FolderInput/>,children:[{label:t("automationView.thread.followSystem"),onSelect:()=>move(null)},
        ...projects.map(p=>({label:p.name,onSelect:()=>move(p.path)}))]},
      {label:t("automationView.actions.openWindow"),disabled:task.preview,separatorBefore:true,
        onSelect:()=>void openAutomationWindow(task.id).catch(e=>message.error(String(e)))},
    ];
  }

  // Sidebar queries and pagination should not reconcile the chat composer.
  const thread = useMemo(()=>active && selected ? <TaskThread key={selected.id} task={selected} runId={currentRun?.runId} titleItems={titleMenu(selected)}
      patch={changes=>patch(selected,changes)} edit={()=>edit(selected)} messages={messages}
      saving={saving} configure={changes=>{
        if (selected.preview) patch(selected,{execution:{...selected.execution,...changes}});
        else void save({...selected,execution:{...selected.execution,...changes}});
      }}
      renderChat={options=>{
        if (!chatReady) return null;
        const session = currentRun?.sessionId;
        if (!session) return renderChat(options);
        return renderChat({...options, draft:{
          value:runDrafts[session] ?? "",
          onChange:value=>setRunDrafts(old=>({...old,[session]:value})),
        }});
      }}
      onRun={run=>setPinnedRun(run?.runId===selected.lastRun?.runId && run ? undefined : {id,run})}/> : null,
    [active,selected,currentRun?.runId,currentRun?.sessionId,copyActions,projects,saving,messages,renderChat,chatReady,runDrafts]);

  const tools = [
    {label:t("automationView.dailyBriefing"),onSelect:()=>create(t("automationView.prompts.dailyBriefing"))},
    {label:t("automationView.weeklyReview"),onSelect:()=>create(t("automationView.prompts.weeklyReview"),"0 9 * * 1")},
    {label:t("automationView.projectMonitoring"),onSelect:()=>create(t("automationView.prompts.projectMonitoring"),"0 18 * * 1-5")},
    {label:t("automationView.createViaChat"),separatorBefore:true,onSelect:()=>createAutomationViaChat(t("automationView.chatPrompt"))},
    {label:t("automationView.runtime.refreshTasks"),icon:<RefreshCw/>,disabled:loading || !desktop,onSelect:()=>void refresh()},
  ];
  return <div className="au-workspace" data-app-surface="workspace">
    {active && sidebar && createPortal(<aside className="app-conversation-sidebar au-directory">
      <div className="app-conversation-sidebar-header gap-1">
        <h1 className="flex-1 text-lg font-semibold leading-[26px]">{t("automationView.title")}</h1>
        <Menu label="" ariaLabel={t("automationView.runtime.filterTasks")} icon={<ListFilter className="sidebar-main-icon"/>} items={filters.map((label,i)=>({
          label, icon:filter===i?<Check/>:null,onSelect:()=>filterBy(i),
        }))}/>
        <HoverInfo content={t("automationView.runtime.searchTasks")}>
          <Button variant="ghost" className="ui-icon-button" aria-label={t("automationView.runtime.searchTasks")} aria-pressed={searching} onClick={()=>{setSearching(!searching);search("");}}><Search className="sidebar-main-icon"/></Button>
        </HoverInfo>
      </div>
      {searching && <input autoFocus className="mx-2 mb-2" type="search" placeholder={t("automationView.runtime.searchTasks")} value={query} onChange={e=>search(e.target.value)}
        onKeyDown={e=>{ if (e.key==="Escape") { setSearching(false);search(""); }}}/>}
      <div className="au-row au-new sidebar-primary-action px-3">
        <Button variant="ghost" className="sidebar-create-button hover:bg-sidebar-highlight" onClick={()=>create()}><Plus className="sidebar-main-icon"/>{t("automationView.runtime.newTask")}</Button>
        <Menu liquid label="" ariaLabel={t("automationView.runtime.moreActions")} icon={<Ellipsis className="sidebar-main-icon"/>} items={tools}/>
      </div>
      <div className="au-scroll flex-1 space-y-5 px-2 pb-3">
        {error && <Button variant="ghost" onClick={()=>void refresh()}>{t("automationView.thread.loadFailed")}</Button>}
        {!rows.length && !error && <p>{loading?t("automationView.thread.loading"):query || filter?t("automationView.runtime.noMatchingTasks"):t("automationView.runtime.noTasks")}</p>}
        {[1,2,4,3].map(i=>{
          const groupRows = rows.filter(task=>group(task)===i);
          return groupRows.length ? <section key={i}>
            <h2 className="sidebar-section-heading mb-1 flex items-center px-2">{filters[i]}</h2>
            {groupRows.map(task=><div key={task.id} className="au-task" data-active={task.id===id}>
              <HoverInfo content={task.title} side="right"><button type="button" onClick={()=>open(task)}>
                <span className="block truncate">{task.pinned && <Pin className="inline"/>} {task.title}</span>
                <small>{subtitle(task, t, i18n.language)}{task.preview ? " · " + t("automationView.thread.preview") : task.lastRun && " · "+runLabel(task, t)}</small>
              </button></HoverInfo>
              <Menu liquid label="" ariaLabel={t("automationView.runtime.taskActions", {title: task.title})} icon={<Ellipsis/>} items={itemMenu(task)}/>
            </div>)}
          </section> : null;
        })}
        {more}
      </div>
    </aside>,sidebar)}
    {pending || (id && !selected && desktop && detailError?.id!==id) ?
      <div className="au-thread" aria-busy="true"><div className="au-bar"><span className="truncate">{heading?.title ?? t("automationView.thread.loading")}</span></div></div> :
    !selected && detailError?.id===id ?
      <div className="au-empty">
        <h2>{detailError.missing ? t("automationView.runtime.taskMissing") : t("automationView.runtime.taskLoadFailed")}</h2>
        <Button variant="secondary" onClick={()=>{setDetailError(undefined);reload(k=>k+1);}}>{t("automationView.retry")}</Button>
      </div> :
    selected ? thread :
      <div className="au-empty">
        <CalendarCheck size={38} strokeWidth={1.8}/>
        <h2>{id && !loading ? t("automationView.runtime.taskMissing") : t("automationView.runtime.scheduleTask")}</h2>
        <p>{t("automationView.runtime.scheduleDescription")}</p>
        <Button onClick={()=>create()}>{t("automationView.runtime.newTask")}</Button>
      </div>}
    {active && editor && <Editor initial={editor} editing={!!editor.id} models={models} projects={projects} desktop={desktop}
      saving={saving} close={()=>setEditor(null)} save={save}/>}
    {active && confirm && <Dialog open onOpenChange={open=>{ if (!open && !saving) setConfirm(null); }}>
      <DialogContent className="max-w-sm">
        <DialogHeader><DialogTitle>{confirm.action==="delete"?t("automationView.runtime.deleteTaskTitle"):t("automationView.actions.rename")}</DialogTitle></DialogHeader>
        <form className="space-y-4 px-6 pb-6" onSubmit={event=>{
          event.preventDefault();
          if (confirm.action==="delete") return void remove(confirm.task);
          const title = String(new FormData(event.currentTarget).get("title")).trim();
          if (title && !confirm.task.preview) return void save({...confirm.task,title});
          if (title) {patch(confirm.task,{title});setConfirm(null);}
        }}>
          {confirm.action==="delete"?<p className="break-words">{t("automationView.runtime.confirmDelete", {title: confirm.task.title})}{!confirm.task.preview && " " + t("automationView.runtime.stopScheduledTask")}</p>:
            <input autoFocus required name="title" maxLength={100} className="w-full rounded-lg border p-2" defaultValue={confirm.task.title}/>}
          <div className="flex justify-end gap-2">
            <Button variant="secondary" disabled={saving} onClick={()=>setConfirm(null)}>{t("automationView.cancel")}</Button>
            <Button loading={saving} type="submit" variant={confirm.action==="delete"?"danger":"primary"}>{confirm.action==="delete"?t("automationView.delete"):t("automationView.save")}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>}
    {active && createPortal(<div className="au-toast"><Toast title={toast} open={!!toast} duration={2500}
      onOpenChange={open=>{ if (!open) notify(""); }}/></div>,document.body)}
  </div>;
}
