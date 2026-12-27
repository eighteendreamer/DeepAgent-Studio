import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, Folder, FolderPlus, Laptop, LoaderCircle, Plus, Server, X } from "lucide-react";
import { defaultProjectParent, pickProjectFolder, sshListConnections, type SshConnection } from "../api";
import { Button } from "./shadcn/button";
import { Input } from "./shadcn/input";
import { Label } from "./shadcn/label";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel,
  DropdownMenuSeparator, DropdownMenuTrigger,
} from "./shadcn/dropdown-menu";

export function CreateProjectDialog({ open, onClose, onCreate, onOpenFolder, onManageRemote }: {
  open: boolean;
  onClose: () => void;
  onCreate: (parent: string | null, name: string) => Promise<void>;
  onOpenFolder: (path: string) => Promise<void>;
  onManageRemote: (connectionId?: string) => void;
}) {
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [selectedFolder, setSelectedFolder] = useState("");
  const [defaultFolder, setDefaultFolder] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  const [sourceOpen, setSourceOpen] = useState(false);
  const [connections, setConnections] = useState<SshConnection[]>([]);
  const [connectionsLoading, setConnectionsLoading] = useState(false);
  const [connectionsError, setConnectionsError] = useState("");
  const generation = useRef(0);
  const pending = useRef(false);
  const nameInput = useRef<HTMLInputElement>(null);
  const locked = busy || picking;
  useEffect(() => {
    generation.current++;
    if (open) {
      setName(""); setFolder(""); setSelectedFolder(""); setDefaultFolder(""); setError(""); setSourceOpen(false);
      const epoch = generation.current;
      void defaultProjectParent()
        .then(value => {
          if (generation.current !== epoch) return;
          setDefaultFolder(value);
          setFolder(current => current || value);
        })
        .catch(failure => {
          if (generation.current === epoch) setError(`读取默认项目位置失败：${String(failure)}`);
        });
      setConnectionsLoading(true);
      setConnectionsError("");
      void sshListConnections()
        .then(setConnections)
        .catch(failure => setConnectionsError(String(failure)))
        .finally(() => setConnectionsLoading(false));
      nameInput.current?.focus();
    }
    return () => { generation.current++; };
  }, [open]);

  const chooseFolder = async () => {
    if (pending.current) return;
    pending.current = true;
    const epoch = generation.current;
    setPicking(true); setError("");
    try {
      const value = await pickProjectFolder();
      if (generation.current !== epoch || !value) return;
      setFolder(value);
      setSelectedFolder(value);
    } catch (failure) {
      if (generation.current === epoch) setError(`选择文件夹失败：${String(failure)}`);
    } finally { pending.current = false; setPicking(false); }
  };

  return <Dialog open={open} onOpenChange={next => { if (!next && !pending.current) onClose(); }}>
    <DialogContent aria-label="创建项目" className="max-w-[520px] p-5 sm:p-6"
      closeOnEscape={!locked && !sourceOpen} closeOnBackdrop={!locked}>
      <DialogHeader className="items-center p-0">
        <DialogTitle className="text-xl">创建项目</DialogTitle>
        <Button variant="ghost" size="icon" aria-label="关闭" className="size-7" disabled={locked} onClick={onClose}>
          <X className="size-4" aria-hidden="true" />
        </Button>
      </DialogHeader>
      <form className="mt-4" onSubmit={async event => {
        event.preventDefault();
        if (pending.current || (!selectedFolder && !name.trim())) return;
        pending.current = true; setBusy(true); setError("");
        try {
          if (selectedFolder) await onOpenFolder(selectedFolder);
          else await onCreate(folder || null, name.trim());
          onClose();
        } catch (failure) { setError(String(failure)); }
        finally { pending.current = false; setBusy(false); }
      }}>
        <div className="flex h-10 items-center overflow-hidden rounded-xl border border-border-theme bg-bg-base focus-within:border-text-secondary">
          <span className="flex size-10 shrink-0 items-center justify-center border-r border-border-theme text-text-secondary">
            <Folder className="size-4" aria-hidden="true" />
          </span>
          <Input ref={nameInput} aria-label="项目名称" placeholder="项目名称" maxLength={128} value={name} disabled={locked}
            className="min-w-0 rounded-none border-0 bg-transparent shadow-none focus:border-transparent"
            onChange={event => setName(event.target.value)} />
        </div>
        <Label className={`mb-2 mt-4 block text-[13px] ${selectedFolder ? "flex items-center justify-between" : ""}`}>
          <span>{selectedFolder ? "源文件夹" : "工作区位置"}</span>
          {selectedFolder && <span className="flex items-center gap-1.5 font-normal text-text-secondary"><Laptop className="size-3.5" aria-hidden="true" />此电脑</span>}
        </Label>
        <div className={`flex flex-col justify-center rounded-xl border border-border-theme bg-bg-base ${selectedFolder
          ? "min-h-0 items-stretch gap-0 px-4 py-2"
          : "min-h-[104px] items-center gap-2 px-4 py-4"}`}>
          {!selectedFolder && <DropdownMenu open={sourceOpen} onOpenChange={setSourceOpen}>
            <DropdownMenuTrigger asChild>
              <Button type="button" variant="ghost" aria-label="文件夹来源：此电脑" disabled={locked}
                className="h-7 max-w-full px-1 text-[13px] font-normal text-text-secondary">
                <span className="truncate">在此电脑上创建工作区</span>
                <ChevronDown className="size-3.5 shrink-0" aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="center" sideOffset={4} collisionPadding={12} className="w-56 max-w-[calc(100vw-24px)]">
              <DropdownMenuItem className="gap-2" onSelect={() => setSourceOpen(false)}>
                <Laptop className="size-4" aria-hidden="true" />此电脑
                <Check className="ml-auto size-4" aria-hidden="true" />
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuLabel>远程设备</DropdownMenuLabel>
              {connectionsLoading
                ? <DropdownMenuItem disabled><LoaderCircle className="size-4 animate-spin" />正在加载 SSH 连接…</DropdownMenuItem>
                : connections.map(connection => (
                  <DropdownMenuItem key={connection.id} className="gap-2" onSelect={() => {
                    onClose();
                    onManageRemote(connection.id);
                  }}>
                    <Server className="size-4 shrink-0" aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate">{connection.name}</span>
                    <span className="shrink-0 text-[10px] text-text-secondary">
                      {connection.status === "connected" ? "已连接" : `${connection.username}@${connection.host}`}
                    </span>
                  </DropdownMenuItem>
                ))}
              {!connectionsLoading && connections.length === 0 && (
                <DropdownMenuItem disabled className="text-text-secondary">
                  {connectionsError ? "读取 SSH 连接失败" : "未连接任何远程主机"}
                </DropdownMenuItem>
              )}
              <DropdownMenuItem className="gap-2" onSelect={() => { onClose(); onManageRemote(); }}>
                <Plus className="size-4" aria-hidden="true" />添加远程主机
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>}
          {selectedFolder ? (
            <>
              <div className="flex min-w-0 items-center gap-2 px-1 py-2">
                <Folder className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate text-[13px] text-text-base" aria-label={`已选择文件夹：${selectedFolder}`}>
                  {selectedFolder.split(/[\\/]/).filter(Boolean).pop() || selectedFolder}
                </span>
                <Button type="button" variant="ghost" size="icon" aria-label="移除文件夹" className="size-7 shrink-0 text-text-secondary"
                  disabled={locked} onClick={() => { setSelectedFolder(""); setFolder(defaultFolder); }}>
                  <X className="size-3.5" aria-hidden="true" />
                </Button>
              </div>
              <div className="-mx-4 border-t border-border-theme" aria-hidden="true" />
              <Button type="button" variant="ghost" size="sm" className="h-9 w-full justify-start rounded-none px-1.5 font-normal text-text-secondary" disabled={locked}
                onClick={() => void chooseFolder()}>
                <FolderPlus className="size-4" aria-hidden="true" />
                {picking ? "选择中…" : "添加文件夹"}
              </Button>
            </>
          ) : (
            <Button type="button" variant="secondary" size="sm" className="h-8 rounded-full px-2.5 font-normal" disabled={locked}
              onClick={() => void chooseFolder()}>
              <FolderPlus className="size-4" aria-hidden="true" />
              {picking ? "选择中…" : "更改位置"}
            </Button>
          )}
        </div>
        {error && <p role="alert" className="mt-2 break-words text-xs text-red-600">{error}</p>}
        <DialogFooter className="mt-5 p-0">
          <Button type="button" variant="ghost" className="text-text-secondary" disabled={locked} onClick={onClose}>取消</Button>
          <Button type="submit" disabled={locked || (!selectedFolder && !name.trim())}>{busy ? "处理中…" : selectedFolder ? "确认" : "创建项目"}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
