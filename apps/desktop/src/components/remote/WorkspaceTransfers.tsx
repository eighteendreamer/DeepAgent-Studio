import { HoverInfo } from "../ui/HoverInfo";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { observeRemoteTransfers } from "../../remoteTransferObserver";
import {
  isTransferRequest, operationConnections, operationPath, remoteTransferCancel, remoteTransferResolveDirectoryConflict,
  remoteTransferResolveFileConflict, remoteTransferRetry, type TransferTask, type FileConflictDecision,
} from "../../remoteTransfersApi";
import { joinEndpointPath, type FilePanelEntry } from "./filePanelModel";
import type { PanelSelection } from "./FileWorkspace";
import { enqueueItem, type TransferItem, type Decision, type ServerConflict } from "./workspaceTransfer";

export interface TransferHandle { start(source: PanelSelection, destination: PanelSelection): void }
type Batch = { size: number; policy?: FileConflictDecision["policy"] };
type Item = TransferItem & { batch: Batch };
type Prompt = ServerConflict & { item?: Item; decide: (value: Decision) => void };
const terminal = (task: TransferTask) => ["completed", "cancelled", "failed"].includes(task.state);
const fileCollision = (task: TransferTask) => task.state === "failed" && task.error?.code === "conflict"
  && isTransferRequest(task.request) && task.request.kind !== "directory" && task.request.transfer.conflict === "ask";
const pending = (task: TransferTask) => !!task.pendingDirectoryConflict || !!task.pendingFileConflict || fileCollision(task);

function bytes(n: number) {
  if (n < 1024) return n + " B";
  if (n < 1048576) return (n / 1024).toFixed(1) + " KiB";
  return (n / 1048576).toFixed(1) + " MiB";
}
function details(locale: string, entry?: FilePanelEntry) {
  return [entry?.sizeBytes != null && bytes(Number(entry.sizeBytes)), entry?.modifiedMs != null && new Date(entry.modifiedMs).toLocaleString(locale)].filter(Boolean).join(" · ") || "—";
}

export const WorkspaceTransfers = forwardRef<TransferHandle, { active: boolean; connectionId: string }>(
function WorkspaceTransfers({ active, connectionId }, ref) {
  const { t, i18n } = useTranslation();
  const tr = (key: string) => t("remote.transfers." + key);
  const label = (key: string) => t("remote.files." + key);
  const [tasks, setTasks] = useState<TransferTask[]>([]);
  const items = useRef(new Map<string, Item>());
  const dismissed = useRef(new Set<string>());
  const [prompts, setPrompts] = useState<Prompt[]>([]);
  const [failures, setFailures] = useState<{ item: Item; error: string }[]>([]);
  const [error, setError] = useState("");
  const [preparing, setPreparing] = useState(0);
  const [busy, setBusy] = useState(false);
  const [scope, setScope] = useState(false);
  const submitting = useRef(new Set<string>());
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    const stop = observeRemoteTransfers({
      next: snapshot => {
        const retained = new Set(snapshot.tasks.map(row => row.id));
        for (const id of dismissed.current) if (!retained.has(id)) dismissed.current.delete(id);
        for (const row of snapshot.tasks) {
          if (row.state === "completed" || row.state === "cancelled") items.current.delete(row.id);
        }
        const current = snapshot.tasks.filter(task => !dismissed.current.has(task.id) &&
          (items.current.has(task.id) || (!terminal(task) && operationConnections(task.request).includes(connectionId)
            && (isTransferRequest(task.request) || task.request.operation === "copy"))));
        setTasks(current);
      },
      error: e => setError(String(e)),
    });
    return () => { mounted.current = false; stop(); };
  }, [connectionId]);

  function dismiss(id: string) {
    dismissed.current.add(id);
    items.current.delete(id);
    setTasks(prev => prev.filter(task => task.id !== id));
  }
  async function submit(item: Item) {
    const key = JSON.stringify([item.source, item.entry.path, item.destination, item.target]);
    if (submitting.current.has(key)) return;
    submitting.current.add(key);
    setPreparing(n => n + 1);
    try {
      const task = await enqueueItem(item, conflict => new Promise<Decision>(decide => {
        if (!mounted.current) return decide("cancel");
        if (!conflict.directory && item.batch.policy) return decide(item.batch.policy);
        setPrompts(prev => [...prev, { ...conflict, item, decide }]);
      }), label("changed"));
      if (task && mounted.current && task.state !== "completed" && task.state !== "cancelled") {
        items.current.set(task.id, item);
        setTasks(prev => prev.some(other => other.id === task.id) ? prev : [...prev, task]);
      }
    } catch (e) {
      setFailures(prev => [...prev, { item, error: String(e) }]);
    } finally {
      submitting.current.delete(key);
      setPreparing(n => n - 1);
    }
  }

  useImperativeHandle(ref, () => ({
    start(source, destination) {
      setError("");
      if (source.selected.length > 16) return setError(label("batchLimit"));
      if (source.selected.some(entry => entry.isSymlink)) return setError(label("linksUnsupported"));
      const batch = { size: source.selected.length };
      try {
        const requests = source.selected.map(entry => ({
          source: source.endpoint, destination: destination.endpoint, entry, batch,
          target: joinEndpointPath(destination.endpoint, destination.cwd, entry.name),
          existing: destination.entries.find(other => other.name === entry.name),
        }));
        void (async () => {
          for (const item of requests) {
            if (!mounted.current) break;
            await submit(item);
          }
        })();
      } catch (e) { setError(String(e)); }
    },
  }));

  async function act(request: () => Promise<TransferTask>) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const next = await request();
      setTasks(prev => prev.map(task => task.id === next.id && task.revision <= next.revision ? next : task));
      setScope(false);
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }

  const prompt = prompts[0];
  const task = prompt ? undefined : tasks.find(pending);
  const item = prompt?.item ?? (task && items.current.get(task.id));
  const directory = prompt?.directory ?? !!task?.pendingDirectoryConflict;
  const nested = task?.pendingFileConflict;
  const path = prompt?.path ?? nested?.conflict.destinationPath ?? task?.pendingDirectoryConflict?.conflict.destinationPath ?? item?.target;
  const automatic = !directory ? item?.batch.policy : undefined;
  const autoKey = useRef("");
  useEffect(() => {
    const key = task && [task.id, task.attempt, nested?.id].join("/");
    if (!key || !automatic || busy || autoKey.current === key) return;
    autoKey.current = key;
    choose(automatic);
  }, [task, automatic, busy]);
  useEffect(() => { setScope(false); }, [task?.id, nested?.id, prompt]);
  function choose(value: Decision) {
    if (busy) return;
    if (scope && item && !directory && value !== "cancel" && value !== "merge") item.batch.policy = value;
    if (prompt) {
      setPrompts(prev => prev.slice(1));
      prompt.decide(value);
    } else if (task) {
      const root = task.pendingDirectoryConflict;
      if (value === "cancel") {
        if (terminal(task)) dismiss(task.id);
        else void act(() => remoteTransferCancel(task.id));
      } else if (root) {
        void act(() => remoteTransferResolveDirectoryConflict(task.id, {
          id: root.id, attempt: root.attempt, version: root.version, decision: value,
        }));
      } else if (value !== "merge") {
        if (nested) void act(() => remoteTransferResolveFileConflict(task.id, {
          id: nested.id, attempt: nested.attempt, version: nested.version, decision: { policy: value, applyToRemainingFiles: scope || !!automatic },
        }));
        else void act(() => remoteTransferRetry(task.id, value));
      }
    }
  }

  const close = (onClick: () => void) => <Button size="icon" variant="ghost" aria-label={label("close")} onClick={onClick}><X className="size-3.5" /></Button>;
  const visible = tasks.filter(row => row.state !== "completed" && row.state !== "cancelled" && !pending(row));
  return <>
    {(visible.length > 0 || failures.length > 0 || error || preparing > 0) && <div className="max-h-36 shrink-0 overflow-auto border-t border-border-theme px-3 text-xs">
      {error && <div className="flex items-center justify-between"><p role="alert" className="break-all text-red-500">{error}</p>{close(() => setError(""))}</div>}
      {preparing > 0 && <p role="status" className="py-2">{label("preparing")}</p>}
      {failures.map((failure, index) => {
        const remove = () => setFailures(prev => prev.filter(f => f !== failure));
        return <div key={index} className="flex items-center gap-2">
          <p role="alert" className="flex-1 break-all text-red-500">{failure.item.entry.name} · {failure.error}</p>
          <Button variant="ghost" size="sm" onClick={() => { remove(); void submit({ ...failure.item, batch: { size: 1 } }); }}>{tr("retry")}</Button>
          {close(remove)}
        </div>;
      })}
      {visible.map(row => {
        const speed = Number(row.speedBps), total = Number(row.total), done = Number(row.bytes);
        const original = items.current.get(row.id);
        const name = original?.entry.name ?? operationPath(row.request);
        return <div key={row.id} className="flex flex-wrap items-center gap-2 py-1">
          <HoverInfo content={operationPath(row.request)}><span className="min-w-0 flex-1 truncate">{name} · {tr(row.state)}</span></HoverInfo>
          {row.state === "failed" ? <>
            <p className="max-w-[60%] break-all text-red-500" role="alert">{row.error?.message} {row.error?.cleanupWarnings?.join(" ")}</p>
            {(original || isTransferRequest(row.request)) && <Button size="sm" variant="ghost" disabled={busy} onClick={() => {
              if (isTransferRequest(row.request)) {
                if (original) items.current.set(row.id, { ...original, batch: { size: 1 } });
                const policy = row.request.kind === "directory" ? "ask" : undefined;
                void act(() => remoteTransferRetry(row.id, "ask", policy));
              } else if (original) { dismiss(row.id); void submit({ ...original, batch: { size: 1 } }); }
            }}>{tr("retry")}</Button>}
            {close(() => dismiss(row.id))}
          </> : <>
            <progress className="h-1.5 w-24 accent-current" max={total || 1} value={total ? done : undefined} />
            <span>{bytes(done)}{total > 0 && " / " + bytes(total)}</span>
            {speed > 0 && <span>{bytes(speed)}/s {total > done && t("remote.files.eta", { seconds: Math.ceil((total - done) / speed) })}</span>}
            <Button variant="ghost" size="sm" disabled={busy || row.state === "cancelling"} onClick={() => void act(() => remoteTransferCancel(row.id))}>{tr("cancel")}</Button>
          </>}
        </div>;
      })}
    </div>}
    {active && (prompt || task) && (!automatic || error) && <Dialog open onOpenChange={open => { if (!open) choose("cancel"); }}>
      <DialogContent aria-label={label(directory ? "folderExists" : "fileExists")} className="max-h-[85vh] w-[min(520px,94vw)] overflow-y-auto">
        <DialogHeader className="flex-col items-start gap-2">
          <DialogTitle>{label(directory ? "folderExists" : "fileExists")}</DialogTitle>
          <DialogDescription className="break-all">{path}</DialogDescription>
        </DialogHeader>
        <div className="space-y-3 px-5 py-3 text-sm">
          {directory ? <p>{label("mergeHint")}</p> : prompt && prompt.count > 1 ?
            <p>{t("remote.files.copyConflicts", { count: prompt.count })}</p> :
            <div className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2">
              <span>{label("existing")}</span><span>{nested ? "—" : details(i18n.language, item?.existing)}</span>
              <span>{label("incoming")}</span><span>{nested ? bytes(Number(nested.conflict.sourceSize)) : details(i18n.language, item?.entry)}</span>
            </div>}
          {!directory && (nested || (item?.batch.size ?? 0) > 1) && <label className="flex items-center gap-2 text-xs">
            <Checkbox checked={scope} disabled={busy} onCheckedChange={v => setScope(v === true)} />
            {label("applyBatch")}
          </label>}
          {error && <p role="alert" className="break-all text-red-500">{error}</p>}
        </div>
        <DialogFooter className="flex-wrap gap-2">
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => choose("cancel")}>{tr("cancel")}</Button>
          <Button size="sm" variant="outline" disabled={busy} onClick={() => choose("skip")}>{tr("skip")}</Button>
          <Button size="sm" variant="outline" disabled={busy} onClick={() => choose("keep_both")}>{tr("keepBoth")}</Button>
          <Button size="sm" variant={directory ? "default" : "destructive"} disabled={busy} onClick={() => choose(directory ? "merge" : "replace")}>{tr(directory ? "merge" : "replace")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>}
  </>;
});
