import { useEffect, useState } from "react";
import { controlFollowUps, loadFollowUps, useFollowUps, type FollowUpEntry } from "../followUpApi";
import { Button } from "./shadcn/button";
import { Textarea } from "./shadcn/textarea";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "./shadcn/dialog";
import { message } from "./message";

export function FollowUpPanel({ sessionId }: { sessionId?: string | null }) {
  const queue = useFollowUps(state => sessionId ? state.queues[sessionId] : undefined);
  const [editing, setEditing] = useState<FollowUpEntry | null>(null);
  const [retrying, setRetrying] = useState<FollowUpEntry | null>(null);
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setEditing(null); setRetrying(null); setError(null);
    if (!sessionId) return;
    let live = true;
    void loadFollowUps(sessionId).catch(error => { if (live) setError(String(error)); });
    return () => { live = false; };
  }, [sessionId]);
  async function act(action: Parameters<typeof controlFollowUps>[1]) {
    if (!sessionId || pending) return;
    setPending(true);
    try { await controlFollowUps(sessionId, action); setEditing(null); setRetrying(null); }
    catch (error) { message.error(String(error)); }
    finally { setPending(false); }
  }
  if (!sessionId) return null;
  if (error) return <div role="alert" className="mb-2 flex items-center gap-2 text-sm text-text-base">待发送消息加载失败<Button variant="ghost" size="sm" onClick={() => {
    void loadFollowUps(sessionId).then(() => setError(null)).catch(error => setError(String(error)));
  }}>重试</Button></div>;
  if (!queue?.items.length) return null;
  return <section aria-label="待发送消息" className="mb-2 rounded-xl border border-border-theme bg-bg-base p-2 text-sm text-text-base">
    <div className="flex items-center justify-between gap-2 px-1">
      <span>待发送 {queue.items.length}{queue.paused ? " · 已暂停" : ""}</span>
      <Button size="sm" variant="ghost" disabled={pending} onClick={() => void act({ type: queue.paused ? "resume" : "pause" })}>{queue.paused ? "继续" : "暂停"}</Button>
    </div>
    <div className="max-h-40 overflow-y-auto">
      {queue.items.map(item => <div key={item.request.id} className="border-t border-border-theme px-1 py-2">
        <div className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate">{item.request.display?.text || item.request.prompt}</span>
          <span className="shrink-0 text-xs">{item.state === "dispatching" ? item.request.behavior === "guide" ? "正在调整任务" : "执行中" : item.state === "failed" ? "未完成" : item.state === "uncertain" ? "待确认" : "排队中"}</span>
          {item.state === "queued" && <>
            <Button size="sm" variant="ghost" disabled={pending} onClick={() => { setEditing(item); setDraft(item.request.prompt); }}>编辑</Button>
            <Button size="sm" variant="ghost" disabled={pending} onClick={() => void act({ type: "guide", id: item.request.id })}>立即引导</Button>
          </>}
          {item.state !== "dispatching" && <Button size="sm" variant="ghost" disabled={pending} onClick={() => void act({ type: "remove", id: item.request.id })}>移除</Button>}
          {(item.state === "failed" || item.state === "uncertain") && <Button size="sm" variant="ghost" disabled={pending} onClick={() => setRetrying(item)}>重试</Button>}
        </div>
        {item.error && <div className="mt-1 break-words text-xs">{item.error}</div>}
      </div>)}
    </div>
    <Dialog open={editing !== null} onOpenChange={open => { if (!open && !pending) setEditing(null); }}>
      <DialogContent closeOnBackdrop={!pending} closeOnEscape={!pending}>
        <DialogHeader><DialogTitle>编辑待发送消息</DialogTitle></DialogHeader>
        <Textarea aria-label="待发送内容" value={draft} disabled={pending} onChange={event => setDraft(event.target.value)} className="min-h-40" />
        <DialogFooter><Button variant="ghost" disabled={pending} onClick={() => setEditing(null)}>取消</Button><Button disabled={pending || !draft.trim()} onClick={() => void act({ type: "edit", id: editing?.request.id, prompt: draft })}>保存</Button></DialogFooter>
      </DialogContent>
    </Dialog>
    <Dialog open={retrying !== null} onOpenChange={open => { if (!open && !pending) setRetrying(null); }}>
      <DialogContent closeOnBackdrop={!pending} closeOnEscape={!pending}>
        <DialogHeader><DialogTitle>重新提交这条消息？</DialogTitle></DialogHeader>
        <p className="text-sm">上次任务可能已经执行过部分操作。请先检查会话和文件，确认后将作为新任务排队执行。</p>
        <DialogFooter><Button variant="ghost" disabled={pending} onClick={() => setRetrying(null)}>取消</Button><Button disabled={pending} onClick={() => void act({ type: "retry", id: retrying?.request.id })}>确认重试</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
