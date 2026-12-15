import { useEffect, useRef, useState } from "react";
import { Clock3, FileText, Folder, History, LayoutDashboard, List,
  Paperclip, Plus, Presentation, Puzzle, Table2, X } from "lucide-react";
import { listPlugins } from "../../api";
import type { AutomationProps } from "../AutomationView";
import type { ChatMessage } from "../../types";
import type { DropdownItem } from "../arc/dropdown-menu/dropdown-menu";
import { Button } from "../shadcn/arc/button";
import { Menu } from "./Editor";
import { describe, type Task } from "./task";

export function TaskThread({task, messages, patch, titleItems, edit, renderChat}: Pick<AutomationProps,"messages" | "renderChat"> & {
  task: Task; patch: (changes: Partial<Task>) => void;
  titleItems: DropdownItem[]; edit: () => void;
}) {
  const [panel, setPanel] = useState<"info" | "history" | null>(null);
  const [plugins, setPlugins] = useState<string[]>();
  const file = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const chat = useRef<HTMLDivElement>(null);
  const { schedule } = describe(task);
  useEffect(() => {
    if (panel !== "info") return;
    let stale = false;
    listPlugins().then(rows => {
      if (!stale) setPlugins(rows.filter(p => p.installed && p.enabled && p.available).map(p => p.display_name || p.name));
    }).catch(() => { if (!stale) setPlugins([]); });
    return () => { stale = true; };
  }, [panel]);

  function add(field: "outputs" | "sources", names: string[]) {
    patch({[field]: [...new Set([...task[field], ...names])]});
  }
  const local = [
    { label: "添加文件", icon: <Paperclip/>, onSelect: () => file.current?.click() },
    { label: "添加文件夹", icon: <Folder/>, onSelect: () => folder.current?.click() },
  ];
  const sources = [
    {label: "使用插件", icon: <Puzzle/>, children: plugins?.length ?
      plugins.map(label => ({label, onSelect: () => add("sources", ["插件 · " + label])})) :
      [{label: plugins ? "暂无可用插件" : "加载中…", disabled:true}]},
    {label: "添加文件或文件夹", icon: <Paperclip/>, children: local},
  ];
  const outputs = ["文档","演示文稿","电子表格","站点"].map((name,i) => ({
    label:"创建" + name, icon:[<FileText/>,<Presentation/>,<Table2/>,<LayoutDashboard/>][i],
    onSelect: () => add("outputs",[name]),
  }));
  function section(field: "outputs" | "sources", title: string, empty: string, items: DropdownItem[]) {
    return <section>
      <div className="au-row">{title}<Menu label="" ariaLabel={"添加" + title} icon={<Plus/>} items={items}/></div>
      {!task[field].length && <Menu label={empty} align="start" className="au-hint" items={items}/>}
      {task[field].map(name => <div className="au-row" key={name}><span className="truncate" title={name}>{name}</span>
        <Button variant="ghost" title={"移除" + name} onClick={() => patch({[field]:task[field].filter(x => x !== name)})}><X/></Button></div>)}
    </section>;
  }
  const intro: ChatMessage[] = [{
    id: task.id, role: "user", content: task.prompt + "\n\n执行时间：" + schedule,
  }];
  const questions = (messages.length ? messages : intro).filter(row => row.role === "user");
  const header = (
    <div className="au-bar">
      <Menu label={task.title} ariaLabel="任务菜单" align="start" items={titleItems}/>
      <small>{task.preview ? "预览" : "实际调度"}{task.project && " · " + task.project}</small>
      <div className="flex-1"/>
      <Button variant="ghost" title="任务信息" aria-pressed={panel==="info"} onClick={() => setPanel(panel==="info"?null:"info")}><List/></Button>
      <Button variant="ghost" title="会话记录" aria-pressed={panel==="history"} onClick={() => setPanel(panel==="history"?null:"history")}><History/></Button>
    </div>
  );
  return <div className="au-thread">
    <div className="au-body">
      <div className="au-center" ref={chat}>
        {renderChat({header, intro, draft: {value: task.draft, onChange: draft => patch({draft})}})}
      </div>
      {panel && <aside className="au-panel">
        <div className="au-row">{panel==="info"?"定时任务":"会话记录"}
          <Button variant="ghost" title="关闭侧栏" onClick={()=>setPanel(null)}><X/></Button></div>
        {panel==="info" ? <>
          <button className="au-row w-full" onClick={edit}><Clock3/><span className="truncate">{task.title}</span><small>{schedule}</small></button>
          {section("outputs","输出内容","创建输出内容",outputs)}
          {section("sources","来源","附加文件或连接应用",sources)}
        </> : questions.map((turn,i)=><Button key={turn.id ?? i} variant="ghost" onClick={() =>
          chat.current?.querySelector(`[data-user-message-id="${CSS.escape(turn.id ?? "")}"]`)?.scrollIntoView({block:"start"})}>
          <span className="truncate">{turn.content.slice(0,24)}</span></Button>)}
      </aside>}
    </div>
    <input hidden multiple type="file" ref={file} onChange={e=>{
      add("sources",Array.from(e.target.files || [], f => f.name)); e.target.value="";
    }}/>
    <input hidden multiple type="file" ref={folder} {...{webkitdirectory:""}} onChange={e=>{
      const name = e.target.files?.[0]?.webkitRelativePath.split("/")[0];
      if (name) add("sources",[name+"/"]);
      e.target.value="";
    }}/>
  </div>;
}
