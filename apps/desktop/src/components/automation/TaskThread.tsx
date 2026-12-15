import { useEffect, useRef, useState } from "react";
import { ArrowUp, Clock3, Copy, Ellipsis, FileText, Folder, LayoutDashboard, List, PanelRight,
  Paperclip, Pencil, Plus, Presentation, Puzzle, ShieldCheck, Table2, X } from "lucide-react";
import { listPlugins } from "../../api";
import type { HarnessActiveModelView } from "../../harnessModelsApi";
import type { DropdownItem } from "../arc/dropdown-menu/dropdown-menu";
import { Button } from "../shadcn/arc/button";
import { Menu, ModelFields } from "./Editor";
import { describe, type Task } from "./task";

export function TaskThread({task, models, patch, titleItems, edit, copy, send}: {
  task: Task; models: HarnessActiveModelView[]; patch: (changes: Partial<Task>) => void;
  titleItems: DropdownItem[]; edit: () => void; copy: (text: string) => void; send: (value: string) => void;
}) {
  const [panel, setPanel] = useState<"info" | "history" | null>(null);
  const [plugins, setPlugins] = useState<string[]>();
  const [context, setContext] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const { schedule } = describe(task);
  useEffect(() => {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
  }, [task.turns.length]);
  useEffect(() => {
    if (panel !== "info" && !context) return;
    let stale = false;
    listPlugins().then(rows => {
      if (!stale) setPlugins(rows.filter(p => p.installed && p.enabled && p.available).map(p => p.display_name || p.name));
    }).catch(() => { if (!stale) setPlugins([]); });
    return () => { stale = true; };
  }, [panel, context]);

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
  const turns = [{input: task.prompt + "\n\n执行时间：" + schedule,
    response: task.preview ? "已设置为" + schedule + "执行（预览）。" : "已设置为" + schedule + "执行。"}, ...task.turns];
  const submit = () => { if (task.draft.trim()) send(task.draft.trim()); };
  return <div className="au-thread">
    <div className="au-bar">
      <Menu label={task.title} ariaLabel="任务菜单" align="start" items={titleItems}/>
      <small>{task.preview ? "预览" : "实际调度"}{task.project && " · " + task.project}</small>
      <div className="flex-1"/>
      <Button variant="ghost" title="任务信息" aria-pressed={panel==="info"} onClick={() => setPanel(panel==="info"?null:"info")}><List/></Button>
      <Button variant="ghost" title="会话记录" aria-pressed={panel==="history"} onClick={() => setPanel(panel==="history"?null:"history")}><PanelRight/></Button>
    </div>
    <div className="au-body">
      <div className="au-center">
        <div ref={log} role="log" aria-label="任务会话" className="au-log">
          {turns.map(({input,response}, index) => <article key={index}>
            <div className="au-bubble">{input}</div>
            <div className="au-tools">
              <Button variant="ghost" title="复制消息" onClick={() => copy(input)}><Copy/></Button>
              <Button variant="ghost" title="编辑消息" onClick={() => index ? patch({draft:input}) : edit()}><Pencil/></Button>
            </div>
            <p>{response}</p>
            <div className="au-row">
              <Button variant="ghost" title="复制回复" onClick={() => copy(response)}><Copy/></Button>
              <Menu label="" ariaLabel="回复操作" align="start" icon={<Ellipsis/>} items={[
                {label:"引用回复",onSelect:()=>patch({draft:"> "+response+"\n"})},
                {label:"复制对话",onSelect:()=>copy(input+"\n\n"+response)},
              ]}/>
            </div>
          </article>)}
        </div>
        <div className="au-composer">
          <textarea aria-label="任务输入框" rows={2} value={task.draft} placeholder="预览后续消息，不会发送给模型"
            onChange={e => patch({draft:e.target.value})} onKeyDown={e => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); submit(); }
            }}/>
          <div className="au-row">
            <Menu label="" ariaLabel="添加附件" icon={<Plus/>} align="start" items={local}/>
            <Menu label={task.permission || "默认权限"} ariaLabel="权限" icon={<ShieldCheck/>} align="start"
              items={["默认权限","自动审核","完全访问权限"].map(label=>({label,onSelect:()=>patch({permission:label})}))}/>
            <div className="flex-1"/>
            <Button variant="ghost" title="上下文" aria-pressed={context} onClick={()=>setContext(!context)}>
              <span className="au-meter"/>{task.sources.length || null}
            </Button>
            <ModelFields models={models} task={task} patch={patch} compact/>
            <Button className="au-send" title="发送预览" disabled={!task.draft.trim()} onClick={submit}><ArrowUp/></Button>
          </div>
          {context && <div className="au-context">{section("sources","上下文","附加文件或连接应用",sources)}</div>}
        </div>
      </div>
      {panel && <aside className="au-panel">
        <div className="au-row">{panel==="info"?"定时任务":"会话记录"}
          <Button variant="ghost" title="关闭侧栏" onClick={()=>setPanel(null)}><X/></Button></div>
        {panel==="info" ? <>
          <button className="au-row w-full" onClick={edit}><Clock3/><span className="truncate">{task.title}</span><small>{schedule}</small></button>
          {section("outputs","输出内容","创建输出内容",outputs)}
          {section("sources","来源","附加文件或连接应用",sources)}
        </> : turns.map((turn,i)=><Button key={i} variant="ghost" onClick={() => log.current?.children[i]?.scrollIntoView({block:"start"})}>
          <span className="truncate">{turn.input.slice(0,24)}</span></Button>)}
      </aside>}
    </div>
    <input hidden multiple type="file" ref={file} onChange={e=>{
      add("sources",Array.from(e.target.files || [], f => f.name)); e.target.value=""; setContext(!panel);
    }}/>
    <input hidden multiple type="file" ref={folder} {...{webkitdirectory:""}} onChange={e=>{
      const name = e.target.files?.[0]?.webkitRelativePath.split("/")[0];
      if (name) add("sources",[name+"/"]);
      e.target.value=""; setContext(!panel);
    }}/>
  </div>;
}
