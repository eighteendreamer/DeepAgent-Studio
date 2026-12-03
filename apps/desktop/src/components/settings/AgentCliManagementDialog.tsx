import {useEffect,useRef,useState} from "react";
import type {AgentCliEntry,AgentCliManagementOutcome,AgentCliManagementPreview,AgentCliManagementRequest} from "../../agentCliTypes";
import {agentCliManagement} from "../../agentCliManagement";
import {agentCliController} from "../../hooks/useAgentCliCatalog";
import {Button} from "../shadcn/button";
import {Checkbox} from "../shadcn/checkbox";
import {Dialog,DialogContent,DialogHeader,DialogTitle,DialogFooter} from "../shadcn/dialog";
import {Select,SelectContent,SelectItem,SelectTrigger,SelectValue} from "../shadcn/select";
import {Tabs,TabsList,TabsTrigger} from "../shadcn/arc/tabs";
import {message} from "../message";

const names={install:"安装",update:"更新",uninstall:"卸载"};
export function AgentCliManagementDialog({entry,operation,onClose}:{entry:AgentCliEntry;operation:AgentCliManagementRequest["operation"];onClose:()=>void}) {
  const [scope,setScope]=useState<"keep_data"|"full">("keep_data");
  const [shared,setShared]=useState(false);
  const [instance,setInstance]=useState(entry.installations.find(row=>row.source==="managed")?.path??entry.installations[0]?.path??"");
  const [preview,setPreview]=useState<AgentCliManagementPreview|null>(null);
  const [loading,setLoading]=useState(false);
  const [applying,setApplying]=useState(false);
  const [error,setError]=useState<string|null>(null);
  const [outcome,setOutcome]=useState<AgentCliManagementOutcome|null>(null);
  const [revision,setRevision]=useState(0);
  const serial=useRef(0);
  useEffect(()=>{
    const token=++serial.current;
    setPreview(null);setError(null);setLoading(true);
    const request:AgentCliManagementRequest={cli_id:entry.id,operation};
    if(operation==="uninstall") Object.assign(request,{installation_id:instance,remove_scope:scope,include_shared_data:scope==="full"&&shared});
    void agentCliManagement.preview(request).then(plan=>{if(token===serial.current)setPreview(plan);}).catch(error=>{if(token===serial.current)setError(String(error));}).finally(()=>{if(token===serial.current)setLoading(false);});
    return ()=>{serial.current++;};
  },[entry.id,operation,scope,shared,instance,revision]);
  const apply=async()=>{
    if(!preview)return;
    setApplying(true);setError(null);
    try{
      const result=await agentCliManagement.apply(preview.id);
      setOutcome(result);
      if(result.failed.length)message.error("操作未完全完成，请查看残留路径");
      else message.success(`${entry.name} ${names[operation]}完成`);
    }catch(error){setError(String(error));setPreview(null);}
    finally{setApplying(false);await agentCliController.reload().catch(()=>{});}
  };
  return <Dialog open onOpenChange={open=>{if(!open&&!applying)onClose();}}><DialogContent className="max-w-2xl" closeOnBackdrop={!applying} closeOnEscape={!applying}>
    <DialogHeader><DialogTitle>{names[operation]} {entry.name}</DialogTitle></DialogHeader>
    <div className="max-h-[60vh] space-y-4 overflow-y-auto px-6 py-2 text-sm text-text-base">
      {operation==="uninstall"&&<>
        {entry.installations.length>1&&<Select value={instance} onValueChange={value=>{if(!applying)setInstance(value);}}><SelectTrigger disabled={applying} aria-label="选择卸载实例"><SelectValue/></SelectTrigger><SelectContent>{entry.installations.map(row=><SelectItem key={row.path} value={row.path}>{row.source==="managed"?"受管":"外部"} · {row.path}</SelectItem>)}</SelectContent></Select>}
        <Tabs value={scope} onValueChange={value=>{if(!applying)setScope(value as typeof scope);}}><TabsList><TabsTrigger value="keep_data">仅卸载 CLI，保留数据</TabsTrigger><TabsTrigger value="full">完全卸载</TabsTrigger></TabsList></Tabs>
        {scope==="full"&&<label className="flex items-center gap-2"><Checkbox checked={shared} onCheckedChange={value=>setShared(value===true)} disabled={applying}/>同时删除已识别的共享配置、登录和历史</label>}
      </>}
      {loading&&<div role="status">正在生成操作预览…</div>}
      {preview&&<>
        {preview.version&&<div>版本：{preview.version}</div>}
        {preview.source&&<div className="break-all">来源：{preview.source}</div>}
        {!!preview.items.length&&<div className="space-y-2">{preview.items.map(item=><div key={item.path} className="rounded-lg border border-border-theme p-3"><div>{item.selected?operation==="uninstall"?"将删除":"安装位置":"保留"}{item.shared?" · 共享数据":""}</div><div className="mt-1 select-text break-all font-mono text-xs">{item.path}</div></div>)}</div>}
        {preview.warnings.map(warning=><p key={warning}>{warning}</p>)}
        {preview.blockers.map(blocker=><p key={blocker} role="alert">{blocker}</p>)}
      </>}
      {error&&<div role="alert" className="select-text break-all">{error}</div>}
      {outcome&&<div className="space-y-2" data-cli-management-result>{outcome.installed.map(row=><p key={row.path}>已安装 {row.version} · {row.path}</p>)}{outcome.removed.map(path=><p key={path} className="break-all">已删除：{path}</p>)}{outcome.preserved.map(path=><p key={path} className="break-all">已保留：{path}</p>)}{outcome.failed.map(path=><p key={path} role="alert" className="break-all">未完成：{path}</p>)}{outcome.notes.map(note=><p key={note} className="break-all">{note}</p>)}</div>}
    </div>
    <DialogFooter>
      {applying?<Button variant="outline" onClick={()=>void agentCliManagement.cancel(entry.id).then(()=>message.success("正在取消，等待清理完成")).catch(error=>message.error(String(error)))}>取消操作</Button>:<Button variant="outline" onClick={onClose}>关闭</Button>}
      {!outcome&&<Button disabled={loading||applying||!preview||!!preview.blockers.length} onClick={()=>void apply()}>{applying?"处理中…":`确认${names[operation]}`}</Button>}
      {!outcome&&error&&!preview&&!loading&&<Button variant="outline" onClick={()=>setRevision(value=>value+1)}>重新预览</Button>}
    </DialogFooter>
  </DialogContent></Dialog>;
}
