import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, Folder, FolderPlus, Laptop, Plus, X } from "lucide-react";
import { pickProjectFolder } from "../api";
import { Button } from "./shadcn/button";
import { Input } from "./shadcn/input";
import { Label } from "./shadcn/label";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel,
  DropdownMenuSeparator, DropdownMenuTrigger,
} from "./shadcn/dropdown-menu";

export function CreateProjectDialog({ open, onClose, onAddExisting, onManageRemote, remoteHostName }: {
  open: boolean;
  onClose: () => void;
  onAddExisting: (path: string, name: string) => Promise<void>;
  onManageRemote: () => void;
  remoteHostName?: string;
}) {
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  const [sourceOpen, setSourceOpen] = useState(false);
  const generation = useRef(0);
  const pending = useRef(false);
  const nameInput = useRef<HTMLInputElement>(null);
  const locked = busy || picking;

  useEffect(() => {
    generation.current++;
    if (open) {
      setName(""); setFolder(""); setError(""); setSourceOpen(false);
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
      setName(current => current.trim() ? current : value.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? "");
    } catch (failure) {
      if (generation.current === epoch) setError(`选择文件夹失败：${String(failure)}`);
    } finally { pending.current = false; setPicking(false); }
  };

  return <Dialog open={open} onOpenChange={next => { if (!next && !pending.current) onClose(); }}>
    <DialogContent aria-label="创建项目" className="w-full max-w-[780px] rounded-[24px] p-7 sm:p-8"
      closeOnEscape={!locked && !sourceOpen} closeOnBackdrop={!locked}>
      <DialogHeader className="items-center p-0">
        <DialogTitle className="text-[28px] leading-9">创建项目</DialogTitle>
        <Button variant="ghost" size="icon" aria-label="关闭" className="size-7" disabled={locked} onClick={onClose}>
          <X className="size-4" aria-hidden="true" />
        </Button>
      </DialogHeader>
      <form className="mt-4" onSubmit={async event => {
        event.preventDefault();
        if (pending.current || !name.trim() || !folder) return;
        pending.current = true; setBusy(true); setError("");
        try {
          await onAddExisting(folder, name.trim());
          onClose();
        } catch (failure) { setError(String(failure)); }
        finally { pending.current = false; setBusy(false); }
      }}>
        <div className="flex h-[60px] items-center overflow-hidden rounded-[18px] border border-border-theme bg-bg-base focus-within:border-text-secondary">
          <span className="flex size-[60px] shrink-0 items-center justify-center border-r border-border-theme text-text-secondary">
            <Folder className="size-4" aria-hidden="true" />
          </span>
          <Input ref={nameInput} aria-label="项目名称" placeholder="项目名称" maxLength={128} value={name} disabled={locked}
            className="min-w-0 rounded-none border-0 bg-transparent px-3 text-base shadow-none focus:border-transparent"
            onChange={event => setName(event.target.value)} />
        </div>
        <Label className="mb-2 mt-5 block text-base text-text-base">源文件夹</Label>
        <div className="flex min-h-[154px] flex-col items-center justify-center gap-2 rounded-[18px] border border-border-theme bg-bg-base px-5 py-5">
          <DropdownMenu open={sourceOpen} onOpenChange={setSourceOpen}>
            <DropdownMenuTrigger asChild>
              <Button type="button" variant="ghost" disabled={locked} className="h-8 max-w-full px-1 text-base font-normal text-text-secondary">
                <span className="truncate">在此电脑上添加文件夹</span>
                <ChevronDown className="size-4 shrink-0" aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="center" sideOffset={4} collisionPadding={12} className="w-[300px] max-w-[calc(100vw-24px)] rounded-xl p-1.5">
              <DropdownMenuItem className="gap-2 text-sm" onSelect={() => setSourceOpen(false)}>
                <Laptop className="size-4" aria-hidden="true" />此电脑
                <Check className="ml-auto size-4" aria-hidden="true" />
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuLabel className="px-2 py-1 text-sm font-normal text-text-secondary">远程设备</DropdownMenuLabel>
              <DropdownMenuItem disabled className="text-sm text-text-secondary">
                {remoteHostName ? `${remoteHostName}（已连接）` : "未连接任何远程主机"}
              </DropdownMenuItem>
              <DropdownMenuItem className="gap-2 text-sm" onSelect={() => { onClose(); onManageRemote(); }}>
                <Plus className="size-4" aria-hidden="true" />添加远程主机
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
          {folder ? <div className="flex w-full min-w-0 items-center gap-2">
            <Folder className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
            <span className="min-w-0 flex-1 truncate text-sm text-text-base" title={folder}>{folder}</span>
            <Button type="button" variant="ghost" size="sm" className="h-7 px-2" disabled={locked} onClick={() => void chooseFolder()}>更换</Button>
            <Button type="button" variant="ghost" size="icon" aria-label="移除文件夹" className="size-7" disabled={locked} onClick={() => setFolder("")}>
              <X className="size-3.5" aria-hidden="true" />
            </Button>
          </div> : <Button type="button" variant="secondary" size="sm" className="h-9 rounded-full px-3 font-normal" disabled={locked}
            onClick={() => void chooseFolder()}>
            <FolderPlus className="size-4" aria-hidden="true" />{picking ? "选择中…" : "添加"}
          </Button>}
        </div>
        {error && <p role="alert" className="mt-3 break-words text-xs text-red-600">{error}</p>}
        <DialogFooter className="mt-6 p-0">
          <Button type="button" variant="ghost" className="text-text-secondary" disabled={locked} onClick={onClose}>取消</Button>
          <Button type="submit" disabled={locked || !name.trim() || !folder}>{busy ? "创建中…" : "创建项目"}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
