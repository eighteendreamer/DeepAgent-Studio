import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpen, Globe, RotateCcw, Search, Trash2, X } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { pickProjectFolder, type WorkspaceBrowserSettings } from "../../api";
import { Button } from "../shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { Select, SelectContent, SelectItem, SelectTrigger } from "../shadcn/select";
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
  const action = (key: Kind) => {
    const needsConfirmation = key === "sites" || key === "cache";
    return <Button size="sm" variant={needsConfirmation ? "ghost" : "secondary"} disabled={!native} onClick={() => {
      setSearch(""); setHours(0); setError(""); setKind(key); setConfirm(needsConfirmation);
    }}>{label(key === "sites" ? "sitesData" : key)}</Button>;
  };
  const list=data.rows.filter(r=>(r.status==="visit")===(kind==="history") && (r.url+" "+(r.path??"")).toLowerCase().includes(search.trim().toLowerCase()));
  return <section className="mt-5 text-sm">
    <h2 className="preference-heading mb-3">{label("activity")}</h2>
    <div className="preference-card">
      <div className={row}>{label("historyAccess")}{historyAccess}</div>
      <div className={row}>{label("selectionOnly")}<ToggleSwitch aria-label={label("selectionOnly")} disabled={busy} checked={policy.selection_only} onChange={()=>void save({selection_only:!policy.selection_only})}/></div>
      <div className={row}><div className="min-w-0 flex-1">{label("directory")}<p className="break-all text-xs text-text-secondary">{policy.download_dir||data.directory}</p>
        {data.directoryAvailable === false && <p role="alert" className="text-xs text-destructive">{label("directoryUnavailable")}</p>}</div>
        <HoverInfo content={label("directory")}>
          <Button aria-label={label("directory")} size="icon" className="size-8" variant="secondary" disabled={busy||!native} onClick={async()=>{
            try{const dir=await pickProjectFolder(label("directory"));if(dir)await save({download_dir:dir})}catch(e){setError(String(e))}
          }}><FolderOpen size={16} strokeWidth={1.8}/></Button>
        </HoverInfo>
        <HoverInfo content={label("reset")}>
          <Button aria-label={label("reset")} size="icon" className="size-8" variant="ghost" disabled={busy||!policy.download_dir} onClick={()=>void save({download_dir:null})}><RotateCcw size={16}/></Button>
        </HoverInfo>
      </div>
      <div className={row}>{label("askDestination")}<ToggleSwitch aria-label={label("askDestination")} checked={policy.ask_destination} disabled={busy} onChange={()=>void save({ask_destination:!policy.ask_destination})}/></div>
      <footer className="flex flex-wrap items-center justify-between gap-2 py-3">
        <div className="flex flex-wrap gap-2">{action("history")}{action("downloads")}</div>
        {data.clearProfile && <div className="flex flex-wrap gap-2">{action("sites")}{action("cache")}</div>}
      </footer>
    </div>
    {!kind&&error&&<p role="alert">{error}</p>}
    <Dialog open={!!kind} onOpenChange={open=>{if(!open&&!pending)setKind(null)}}>
      <DialogContent className="max-h-[85vh] max-w-[600px] gap-5 p-6" aria-labelledby="browser-records-title">
        <DialogHeader className="shrink-0 items-center p-0">
          <div className="min-w-0">
            <DialogTitle id="browser-records-title">{kind&&label(kind==="sites"?"sitesData":kind)}</DialogTitle>
            {confirm && <DialogDescription>{label(kind==="sites"?"logout":kind==="cache"?"cacheConfirm":"recordsOnly")}</DialogDescription>}
          </div>
          <DialogCloseIcon disabled={pending} aria-label={label("closeDialog")}>
            <X size={16} strokeWidth={1.8} aria-hidden />
          </DialogCloseIcon>
        </DialogHeader>
        {error&&<p role="alert" className="text-sm text-destructive">{error}</p>}
        {confirm?<div className="flex flex-wrap items-center justify-end gap-3">
          {(kind==="history"||kind==="downloads")&&(
            <Select value={String(hours)} onValueChange={value => setHours(Number(value))}>
              <SelectTrigger className="mr-auto h-9 w-auto" disabled={pending} aria-label={label("range")}>
                <span>{label("range"+hours)}</span>
              </SelectTrigger>
              <SelectContent align="start">
                {[1,24,168,0].map(h=><SelectItem key={h} value={String(h)}>{label("range"+h)}</SelectItem>)}
              </SelectContent>
            </Select>
          )}
          <Button disabled={pending} variant="secondary" onClick={()=>setKind(null)}>{label("cancel")}</Button>
          <Button disabled={pending} onClick={()=>void clear()}>{label(kind==="sites"?"sitesData":kind==="cache"?"cache":"clear")}</Button>
        </div>:<>
          <div className="flex items-center gap-3">
            <div className="relative min-w-0 flex-1">
              <Input className="h-10 rounded-[12px] pr-10 shadow-none" placeholder={label("search")} aria-label={label("search")} value={search} onChange={e=>setSearch(e.target.value)}/>
              <Search size={16} className="pointer-events-none absolute right-3 top-3 text-text-secondary" aria-hidden />
            </div>
            <Button variant="ghost" size="sm" className="bg-red-500/10 text-red-600 hover:bg-red-500/20 dark:text-red-400" onClick={()=>setConfirm(true)}>{label("clear")}</Button>
          </div>
          <ul className="min-h-0 divide-y divide-border-theme overflow-y-auto text-sm">{!list.length&&<li className="py-4 text-text-secondary">{label("empty")}</li>}
            {list.map(r=><li key={r.id} className="flex items-center gap-3 py-3">
              <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-ui-tint">
                {kind === "history" ? <Globe size={18} aria-hidden /> : <FolderOpen size={18} aria-hidden />}
              </span>
              <div className="min-w-0 flex-1 break-all">{kind==="history"?<button className="text-left font-medium hover:underline" onClick={()=>{
                setKind(null);window.dispatchEvent(new CustomEvent("deepagent:reopen-browser",{detail:r.url}));
              }}>{r.url}</button>:<>{r.path&&<div>{r.path}</div>}{r.url}</>}
              <div className="mt-1 text-xs text-text-secondary">{new Date(r.time).toLocaleString()} {r.status!=="visit"&&label("status_"+r.status)}</div></div>
              {r.path&&r.status==="completed"&&<HoverInfo content={label("reveal")}>
                <Button variant="ghost" size="icon" className="size-8" aria-label={label("reveal")} onClick={()=>void revealItemInDir(r.path!).catch(e=>setError(String(e)))}><FolderOpen size={16} strokeWidth={1.8}/></Button>
              </HoverInfo>}
              <HoverInfo content={label("remove")}>
                <Button variant="ghost" size="icon" className="size-8" aria-label={label("remove")} disabled={pending} onClick={()=>void clear(r.id)}><Trash2 size={16} strokeWidth={1.8}/></Button>
              </HoverInfo>
            </li>)}
          </ul>
          <DialogDescription>{label("recordsOnly")}</DialogDescription>
        </>}
      </DialogContent>
    </Dialog>
  </section>;
}
