import { useTranslation } from "react-i18next";
import { HoverInfo } from "./ui/HoverInfo";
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
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [selectedFolder, setSelectedFolder] = useState("");
  const [defaultFolder, setDefaultFolder] = useState("");
  const [error, setError] = useState<{ key?: string; detail: string } | null>(null);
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
      setName(""); setFolder(""); setSelectedFolder(""); setDefaultFolder(""); setError(null); setSourceOpen(false);
      const epoch = generation.current;
      void defaultProjectParent()
        .then(value => {
          if (generation.current !== epoch) return;
          setDefaultFolder(value);
          setFolder(current => current || value);
        })
        .catch(failure => {
          if (generation.current === epoch) setError({ key: "createProject.readFailure", detail: String(failure) });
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
    setPicking(true); setError(null);
    try {
      const value = await pickProjectFolder();
      if (generation.current !== epoch || !value) return;
      setFolder(value);
      setSelectedFolder(value);
    } catch (failure) {
      if (generation.current === epoch) setError({ key: "createProject.pickFailure", detail: String(failure) });
    } finally { pending.current = false; setPicking(false); }
  };

  return <Dialog open={open} onOpenChange={next => { if (!next && !pending.current) onClose(); }}>
    <DialogContent aria-label={t("createProject.title")} className="max-w-[544px] overflow-y-auto rounded-[24px] p-6"
      closeOnEscape={!locked && !sourceOpen} closeOnBackdrop={!locked}>
      <DialogHeader className="min-h-8 items-center p-0">
        <DialogTitle className="text-xl font-bold">{t("createProject.title")}</DialogTitle>
        <Button variant="ghost" size="icon" aria-label={t("createProject.close")} className="size-8" disabled={locked} onClick={onClose}>
          <X className="size-4" aria-hidden="true" />
        </Button>
      </DialogHeader>
      <form className="mt-[22px]" onSubmit={async event => {
        event.preventDefault();
        if (pending.current || (!selectedFolder && !name.trim())) return;
        pending.current = true; setBusy(true); setError(null);
        try {
          if (selectedFolder) await onOpenFolder(selectedFolder);
          else await onCreate(folder || null, name.trim());
          onClose();
        } catch (failure) { setError({ detail: String(failure) }); }
        finally { pending.current = false; setBusy(false); }
      }}>
        <Label htmlFor="create-project-name" className="mb-2 block text-sm">{t("createProject.name")}</Label>
        <Input id="create-project-name" ref={nameInput} aria-label={t("createProject.name")} placeholder={t("createProject.placeholder")} maxLength={128} value={name} disabled={locked}
            className="h-[42px] rounded-xl border border-border-theme bg-bg-base px-3 text-sm shadow-none"
            onChange={event => setName(event.target.value)} />
        <Label className={`mb-2 mt-4 block text-[13px] ${selectedFolder ? "flex items-center justify-between" : ""}`}>
          <span>{selectedFolder ? t("createProject.source") : t("createProject.location")}</span>
          {selectedFolder && <span className="flex items-center gap-1.5 font-normal text-text-secondary"><Laptop className="size-3.5" aria-hidden="true" />{t("createProject.local")}</span>}
        </Label>
        <div className={`flex flex-col justify-center rounded-xl border border-border-theme bg-bg-base ${selectedFolder
          ? "min-h-0 items-stretch gap-0 px-4 py-2"
          : "min-h-[104px] items-center gap-2 px-4 py-4"}`}>
          {!selectedFolder && <DropdownMenu open={sourceOpen} onOpenChange={setSourceOpen}>
            <DropdownMenuTrigger asChild>
              <Button type="button" variant="ghost" aria-label={t("createProject.localSource")} title={t("createProject.localHint")} disabled={locked}
                className="h-[42px] w-[132px] justify-between rounded-xl border border-border-theme px-3 text-sm font-normal">
                <Laptop size={16} /><span className="truncate">{t("createProject.local")}</span>
                <ChevronDown className="size-3.5 shrink-0" aria-hidden="true" />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="center" sideOffset={4} collisionPadding={12} className="w-56 max-w-[calc(100vw-24px)]">
              <DropdownMenuItem className="gap-2" onSelect={() => setSourceOpen(false)}>
                <Laptop className="size-4" aria-hidden="true" />{t("createProject.local")}
                <Check className="ml-auto size-4" aria-hidden="true" />
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuLabel>{t("createProject.remote")}</DropdownMenuLabel>
              {connectionsLoading
                ? <DropdownMenuItem disabled><LoaderCircle className="size-4 animate-spin" />{t("createProject.loading")}</DropdownMenuItem>
                : connections.map(connection => (
                  <DropdownMenuItem key={connection.id} className="gap-2" onSelect={() => {
                    onClose();
                    onManageRemote(connection.id);
                  }}>
                    <Server className="size-4 shrink-0" aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate">{connection.name}</span>
                    <span className="shrink-0 text-[10px] text-text-secondary">
                      {connection.status === "connected" ? t("createProject.connected") : `${connection.username}@${connection.host}`}
                    </span>
                  </DropdownMenuItem>
                ))}
              {!connectionsLoading && connections.length === 0 && (
                <DropdownMenuItem disabled className="text-text-secondary">
                  {connectionsError ? t("createProject.failed") : t("createProject.empty")}
                </DropdownMenuItem>
              )}
              <DropdownMenuItem className="gap-2" onSelect={() => { onClose(); onManageRemote(); }}>
                <Plus className="size-4" aria-hidden="true" />{t("createProject.addRemote")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>}
          {selectedFolder ? (
            <>
              <div className="flex min-w-0 items-center gap-2 px-1 py-2">
                <Folder className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
                <HoverInfo content={selectedFolder}><span className="min-w-0 flex-1 truncate text-[13px] text-text-base" aria-label={t("createProject.selected", { path: selectedFolder })}>
                  {selectedFolder.split(/[\\/]/).filter(Boolean).pop() || selectedFolder}
                </span></HoverInfo>
                <Button type="button" variant="ghost" size="icon" aria-label={t("createProject.remove")} className="size-7 shrink-0 text-text-secondary"
                  disabled={locked} onClick={() => { setSelectedFolder(""); setFolder(defaultFolder); }}>
                  <X className="size-3.5" aria-hidden="true" />
                </Button>
              </div>
              <div className="-mx-4 border-t border-border-theme" aria-hidden="true" />
              <Button type="button" variant="ghost" size="sm" className="h-9 w-full justify-start rounded-none px-1.5 font-normal text-text-secondary" disabled={locked}
                onClick={() => void chooseFolder()}>
                <FolderPlus className="size-4" aria-hidden="true" />
                {picking ? t("createProject.picking") : t("createProject.addFolder")}
              </Button>
            </>
          ) : (
            <Button type="button" variant="secondary" size="sm" className="h-8 rounded-full px-2.5 font-normal" disabled={locked}
              onClick={() => void chooseFolder()}>
              <FolderPlus className="size-4" aria-hidden="true" />
              {picking ? t("createProject.picking") : t("createProject.changeLocation")}
            </Button>
          )}
        </div>
        {error && <p role="alert" className="mt-2 break-words text-xs text-red-600">{error.key ? t(error.key, { error: error.detail }) : error.detail}</p>}
        <DialogFooter className="mt-[22px] gap-2.5 p-0">
          <Button type="button" variant="secondary" disabled={locked} onClick={onClose}>{t("createProject.cancel")}</Button>
          <Button type="submit" disabled={locked || (!selectedFolder && !name.trim())}>{busy ? t("createProject.working") : selectedFolder ? t("createProject.confirm") : t("createProject.title")}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
