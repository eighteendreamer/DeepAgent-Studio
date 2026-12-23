import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpen, RotateCcw, Trash2 } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { pickProjectFolder, type WorkspaceBrowserSettings } from "../../api";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "../shadcn/dialog";
import { Input } from "../shadcn/input";
import { ToggleSwitch } from "../ui/ToggleSwitch";

type Policy = WorkspaceBrowserSettings["policy"];
type Entry = { id:string; time:number; status:string; url:string; path?:string };
type Records = { rows:Entry[]; directory:string|null; directoryAvailable?:boolean; clearProfile:boolean };
type Kind = "history"|"downloads"|"sites"|"cache";
export function BrowserData({policy,busy,save,historyAccess}:{policy:Policy;busy:boolean;historyAccess:ReactNode;save:(patch:Partial<Policy>)=>Promise<boolean>}) {
  const {t}=useTranslation();
  const label=(key:string)=>t("settings.browser."+key);
  const [data,setData]=useState<Records>({rows:[],directory:"",clearProfile:false});
  const [kind,setKind]=useState<Kind|null>(null);
  const [search,setSearch]=useState("");
  const [hours,setHours]=useState(0);
  const [confirm,setConfirm]=useState(false);
  const [pending,setPending]=useState(false);
  const [error,setError]=useState("");
  const refresh=()=>invoke<Records>("browser_records").then(setData);
  const native="__TAURI_INTERNALS__" in window;
  useEffect(()=>{
    if(!native)return;
    const reload=()=>void refresh().catch(e=>setError(String(e)));
    reload();
    if(kind==="downloads"){
      const timer=setInterval(reload,2500);
      return ()=>clearInterval(timer);
    }
  },[kind,native,policy.download_dir]);
  const clear=async(id?:string)=>{
    if(!kind || pending)return;
    setPending(true);
    setError("");
    try{
      await invoke("browser_clear",{kind,since:id||!hours?0:Date.now()-hours*3600000,id:id??null});
      await refresh();
      setConfirm(false);
      if(!id)setKind(null);
    }catch(e){setError(String(e))}finally{setPending(false)}
  };
  const row="flex flex-wrap gap-3 items-center justify-between min-h-[56px] py-2";
  const walk=(key:Kind)=><Button key={key} variant="secondary" disabled={!native} onClick={()=>{
    setSearch("");setHours(0);setError("");setKind(key);setConfirm(key==="sites"||key==="cache");
  }}>{label(key==="sites"?"sitesData":key)}</Button>;
  const list=data.rows.filter(r=>(r.status==="visit")===(kind==="history") && (r.url+" "+(r.path??"")).toLowerCase().includes(search.trim().toLowerCase()));
  return <section className="mt-10 text-sm">
    <h2 className="mb-2 font-semibold">{label("activity")}</h2>
    <div className="divide-y divide-border-theme border-t border-border-theme">
      <div className={row}>{label("historyAccess")}{historyAccess}</div>
      <div className={row}>{label("selectionOnly")}<ToggleSwitch aria-label={label("selectionOnly")} disabled={busy} checked={policy.selection_only} onChange={()=>void save({selection_only:!policy.selection_only})}/></div>
      <div className={row}><div className="min-w-0 flex-1">{label("directory")}<p className="break-all text-xs text-text-secondary">{policy.download_dir||data.directory}</p>
        {data.directoryAvailable === false && <p role="alert" className="text-xs text-destructive">{label("directoryUnavailable")}</p>}</div>
        <Button aria-label={label("directory")} title={label("directory")} variant="secondary" disabled={busy||!native} onClick={async()=>{
          try{const dir=await pickProjectFolder(label("directory"));if(dir)await save({download_dir:dir})}catch(e){setError(String(e))}
        }}><FolderOpen size={16}/></Button>
        <Button aria-label={label("reset")} title={label("reset")} variant="ghost" disabled={busy||!policy.download_dir} onClick={()=>void save({download_dir:null})}><RotateCcw size={16}/></Button>
      </div>
      <div className={row}>{label("askDestination")}<ToggleSwitch aria-label={label("askDestination")} checked={policy.ask_destination} disabled={busy} onChange={()=>void save({ask_destination:!policy.ask_destination})}/></div>
      <footer className="flex flex-wrap items-center justify-between gap-2 py-3">
        <div className="flex flex-wrap gap-2">{walk("history")}{walk("downloads")}</div>
        {data.clearProfile && <div className="flex flex-wrap gap-2">{walk("sites")}{walk("cache")}</div>}
      </footer>
    </div>
    {!kind&&error&&<p role="alert">{error}</p>}
    <Dialog open={!!kind} onOpenChange={open=>{if(!open&&!pending)setKind(null)}}>
      <DialogContent className="max-h-[85vh] max-w-xl overflow-auto">
        <DialogTitle>{kind&&label(kind==="sites"?"sitesData":kind)}</DialogTitle>
        <DialogDescription>{label(kind==="sites"?"logout":kind==="cache"?"cacheConfirm":"recordsOnly")}</DialogDescription>
        {error&&<p role="alert" className="text-sm text-destructive">{error}</p>}
        {confirm?<div className="flex flex-wrap items-center justify-end gap-3">
          {(kind==="history"||kind==="downloads")&&<select aria-label={label("range")} className="rounded-md bg-ui-tint p-2 text-sm" value={hours} onChange={e=>setHours(Number(e.target.value))}>
            {[1,24,168,0].map(h=><option key={h} value={h}>{label("range"+h)}</option>)}
          </select>}
          <Button disabled={pending} variant="secondary" onClick={()=>setKind(null)}>{label("cancel")}</Button>
          <Button disabled={pending} onClick={()=>void clear()}>{label(kind==="sites"?"sitesData":kind==="cache"?"cache":"clear")}</Button>
        </div>:<>
          <div className="flex items-center gap-3"><Input placeholder={label("search")} aria-label={label("search")} value={search} onChange={e=>setSearch(e.target.value)}/>
            <Button variant="secondary" onClick={()=>setConfirm(true)}>{label("clear")}</Button></div>
          <ul className="divide-y divide-border-theme text-sm">{!list.length&&<li className="py-4 text-text-secondary">{label("empty")}</li>}
            {list.map(r=><li key={r.id} className="flex items-center gap-2 py-3">
              <div className="min-w-0 flex-1 break-all">{kind==="history"?<button className="text-left hover:underline" onClick={()=>{
                setKind(null);window.dispatchEvent(new CustomEvent("deepagent:reopen-browser",{detail:r.url}));
              }}>{r.url}</button>:<>{r.path&&<div>{r.path}</div>}{r.url}</>}
              <div className="text-xs text-text-secondary">{new Date(r.time).toLocaleString()} {r.status!=="visit"&&label("status_"+r.status)}</div></div>
              {r.path&&r.status==="completed"&&<Button variant="ghost" title={label("reveal")} aria-label={label("reveal")} onClick={()=>void revealItemInDir(r.path!).catch(e=>setError(String(e)))}><FolderOpen size={16}/></Button>}
              <Button variant="ghost" title={label("remove")} aria-label={label("remove")} disabled={pending} onClick={()=>void clear(r.id)}><Trash2 size={16}/></Button>
            </li>)}
          </ul>
        </>}
      </DialogContent>
    </Dialog>
  </section>;
}
