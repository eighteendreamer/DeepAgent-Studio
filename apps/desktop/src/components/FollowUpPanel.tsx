import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUpRight, ChevronDown, ChevronUp, CircleAlert, ListOrdered, Loader2, Pause, Pencil, Play, RotateCcw, Trash2 } from "lucide-react";
import { controlFollowUps, loadFollowUps, useFollowUps, type FollowUpEntry } from "../followUpApi";
import { Button } from "./shadcn/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";
import { HoverInfo } from "./ui/HoverInfo";
import { message } from "./message";
import { useComposerPreferences } from "./composerPreferences";

function Action({ label, children, onClick, disabled }: { label: string; children: ReactNode; onClick: () => void; disabled?: boolean }) {
  return <HoverInfo content={label}><Button size="icon" variant="ghost" aria-label={label} disabled={disabled} onClick={onClick} className="follow-up-action">{children}</Button></HoverInfo>;
}

export function FollowUpPanel({ sessionId }: { sessionId?: string | null }) {
  const runtimeStatus = useComposerPreferences(state => state.status);
  const queue = useFollowUps(state => sessionId ? state.queues[sessionId] : undefined);
  const [retrying, setRetrying] = useState<FollowUpEntry | null>(null);
  const [expanded, setExpanded] = useState(true);
  const [pending, setPending] = useState(false);
  const lock = useRef(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setRetrying(null); setError(null); setExpanded(true);
    if (!sessionId || runtimeStatus !== "ready") return;
    let live = true;
    void loadFollowUps(sessionId).catch(error => { if (live) setError(String(error)); });
    return () => { live = false; };
  }, [sessionId, runtimeStatus]);
  async function act(action: Parameters<typeof controlFollowUps>[1]) {
    if (!sessionId || lock.current) return;
    lock.current = true; setPending(true);
    try { await controlFollowUps(sessionId, action); setRetrying(null); }
    catch (error) { message.error(String(error)); }
    finally { lock.current = false; setPending(false); }
  }
  if (!sessionId || runtimeStatus !== "ready") return null;
  if (error) return <div role="alert" className="flex h-7 items-center gap-2 px-3 text-xs text-text-base">待发送消息加载失败<Action label="重试加载" onClick={() => {
    void loadFollowUps(sessionId).then(() => setError(null)).catch(error => setError(String(error)));
  }}><RotateCcw /></Action></div>;
  const items = queue?.items.filter(item => item.state !== "editing") ?? [];
  const editing = queue?.items.some(item => item.state === "editing");
  if (!queue || !items.length) return null;
  return <>
    <section aria-label="待发送消息" data-follow-up-strip>
      <div className="follow-up-heading">
        <ListOrdered aria-hidden="true" className="size-4 shrink-0 text-text-secondary" />
        <span className="font-medium">待发送 <span className="ml-1 tabular-nums">{items.length}</span></span>
        {queue.paused && <span className="text-text-secondary">已暂停</span>}
        <span className="min-w-0 flex-1" />
        <Action label={queue.paused ? "继续队列" : "暂停队列"} disabled={pending} onClick={() => void act({ type: queue.paused ? "resume" : "pause" })}>{queue.paused ? <Play /> : <Pause />}</Action>
        <Action label={expanded ? "收起待发送消息" : "展开待发送消息"} onClick={() => setExpanded(value => !value)}>{expanded ? <ChevronDown /> : <ChevronUp />}</Action>
      </div>
      {expanded && <div className="follow-up-rows custom-scrollbar">
        {items.map((item, index) => <div key={item.request.id} className="follow-up-row" data-follow-up-id={item.request.id}>
          <span className="w-4 shrink-0 text-center tabular-nums text-text-secondary">{index + 1}</span>
          <HoverInfo content={item.request.display?.text || item.request.prompt}><span className="min-w-0 flex-1 truncate" tabIndex={0}>{item.request.display?.text || item.request.prompt}</span></HoverInfo>
          {(item.state === "uncertain" || item.state === "failed") && <HoverInfo content={item.error || "请检查会话后重试"}><span className="follow-up-warning" tabIndex={0}><CircleAlert />{item.state === "uncertain" ? "待确认" : "未完成"}</span></HoverInfo>}
          {(item.state === "dispatching" || item.state === "running") && <HoverInfo content={item.state === "running" ? "执行中" : "准备中"}><span role="img" aria-label={item.state === "running" ? "执行中" : "准备中"} className="flex size-6 shrink-0 items-center justify-center overflow-hidden"><Loader2 aria-hidden="true" className="size-3.5 animate-spin" /></span></HoverInfo>}
          {item.state === "queued" && <>
            <Action label="编辑这条消息" disabled={pending || editing} onClick={() => void act({ type: "begin_edit", id: item.request.id })}><Pencil /></Action>
            <Action label="立即引导" disabled={pending || editing} onClick={() => void act({ type: "guide", id: item.request.id })}><ArrowUpRight /></Action>
          </>}
          {(item.state === "failed" || item.state === "uncertain") && <Action label="重试这条消息" disabled={pending} onClick={() => setRetrying(item)}><RotateCcw /></Action>}
          {item.state !== "dispatching" && item.state !== "running" && <Action label="移除这条消息" disabled={pending} onClick={() => void act({ type: "remove", id: item.request.id })}><Trash2 /></Action>}
        </div>)}
      </div>}
    </section>
    <Dialog open={retrying !== null} onOpenChange={open => { if (!open && !pending) setRetrying(null); }}>
      <DialogContent closeOnBackdrop={!pending} closeOnEscape={!pending}>
        <DialogHeader><DialogTitle>重新提交这条消息？</DialogTitle></DialogHeader>
        <p className="text-sm">上次任务可能执行过部分操作，请先检查会话和文件。</p>
        <DialogFooter><Button variant="ghost" disabled={pending} onClick={() => setRetrying(null)}>取消</Button><Button disabled={pending} onClick={() => void act({ type: "retry", id: retrying?.request.id })}>确认重试</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  </>;
}
