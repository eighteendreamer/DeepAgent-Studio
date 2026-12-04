// Visual proposal only: local fixtures, no Tauri commands or model requests.
import { useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { ArrowUp, ArrowUpRight, ChevronDown, ChevronUp, CircleAlert, ListOrdered, Pause, Pencil, Play, Plus, RotateCcw, Trash2 } from "lucide-react";
import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import zh from "../../src/locales/zh.json";
import { ComposerGoalBar } from "../../src/components/ConversationModeCards";
import { Button } from "../../src/components/shadcn/button";
import { Textarea } from "../../src/components/shadcn/textarea";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from "../../src/components/shadcn/dialog";
import { HoverInfo } from "../../src/components/ui/HoverInfo";
import type { SessionGoal } from "../../src/api";

void i18next.use(initReactI18next).init({ lng: "zh", resources: { zh: { translation: zh } }, interpolation: { escapeValue: false } });

type Item = { id: number; text: string; uncertain?: boolean };
type Scene = "paused" | "many" | "goal";
const initial: Item[] = [
  { id: 1, text: "检查文件写入结果，再继续完善数据导出功能", uncertain: true },
  { id: 2, text: "补充导出表格的测试，并汇总这次改动" },
];
const goalFixture: SessionGoal = { revision: "preview", objective: "完善数据导出功能并通过回归验证", status: "active", elapsedMs: 162000, resumedAt: null, detail: null };

function IconAction({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return <HoverInfo content={label}><Button size="icon" variant="ghost" aria-label={label} onClick={onClick} className="strip-action">{children}</Button></HoverInfo>;
}

function Preview() {
  const [scene, setScene] = useState<Scene>("paused");
  const [items, setItems] = useState(initial);
  const [paused, setPaused] = useState(true);
  const [expanded, setExpanded] = useState(true);
  const [goal, setGoal] = useState<SessionGoal | null>(null);
  const [editing, setEditing] = useState<Item | null>(null);
  const [retrying, setRetrying] = useState<Item | null>(null);
  const [draft, setDraft] = useState("");
  const [input, setInput] = useState("");
  const [notice, setNotice] = useState("");
  const reset = (next: Scene) => {
    setScene(next); setPaused(next === "paused"); setExpanded(true); setNotice("");
    setItems(next === "many" ? Array.from({ length: 8 }, (_, n) => ({ id: n + 1, text: ["检查查询性能，保留已有数据并记录慢查询", "完善分页加载和缓存失效逻辑", "补充回归验证并汇总修改"][n % 3] })) : initial.map(item => ({ ...item, uncertain: next === "paused" && item.uncertain })));
    setGoal(next === "goal" ? goalFixture : null);
  };
  const remove = (id: number) => setItems(previous => previous.filter(item => item.id !== id));
  return <div className="preview-page">
    <header className="preview-toolbar">
      <h1>发送区预览</h1>
      <div role="group" aria-label="预览场景" className="scene-tabs">
        {([ ["paused", "待确认"], ["many", "多条消息"], ["goal", "Goal + 队列"] ] as const).map(([id, label]) => <Button key={id} size="sm" variant="ghost" aria-pressed={scene === id} onClick={() => reset(id)}>{label}</Button>)}
      </div>
    </header>
    <main className="preview-chat">
      <div className="chat-heading">数据导出优化</div>
      <div className="conversation">
        <div className="user-message">继续完善导出功能，保持现有页面的布局。</div>
        <div className="assistant-message"><span className="assistant-mark" />我会先检查当前导出链路，再补齐验证。</div>
      </div>
      <div className="composer-stack">
        {goal && <div className={items.length ? "goal-with-queue" : ""}>
          <ComposerGoalBar goal={goal} onToggle={() => setGoal({ ...goal, status: goal.status === "active" ? "paused" : "active" })} onEdit={objective => setGoal({ ...goal, objective })} onRemove={() => setGoal(null)} />
        </div>}
        {items.length > 0 && <section aria-label="待发送消息" className={`queue-strip${goal ? " has-goal" : ""}`}>
          <div className="strip-heading">
            <ListOrdered aria-hidden="true" className="strip-icon" />
            <span className="strip-label">待发送 <span className="count">{items.length}</span></span>
            {paused && <span className="pause-label">已暂停</span>}
            <span className="strip-spacer" />
            <IconAction label={paused ? "继续队列" : "暂停队列"} onClick={() => setPaused(value => !value)}>{paused ? <Play /> : <Pause />}</IconAction>
            <IconAction label={expanded ? "收起待发送消息" : "展开待发送消息"} onClick={() => setExpanded(value => !value)}>{expanded ? <ChevronDown /> : <ChevronUp />}</IconAction>
          </div>
          {expanded && <div className="queue-rows">
            {items.map((item, index) => <div key={item.id} className="queue-row" data-queue-row>
              <span className="row-index">{index + 1}</span>
              <HoverInfo content={item.text}><span className="row-text" tabIndex={0}>{item.text}</span></HoverInfo>
              {item.uncertain && <HoverInfo content="软件重启前的派发结果未确认。请先检查会话和文件，再移除或重新提交。"><span className="uncertain-state" tabIndex={0}><CircleAlert />待确认</span></HoverInfo>}
              <div className="row-actions">
                {item.uncertain
                  ? <IconAction label="重试这条消息" onClick={() => setRetrying(item)}><RotateCcw /></IconAction>
                  : <><IconAction label="编辑这条消息" onClick={() => { setEditing(item); setDraft(item.text); }}><Pencil /></IconAction><IconAction label="立即引导" onClick={() => setNotice(`预览：将“${item.text}”用于引导当前任务`)}><ArrowUpRight /></IconAction></>}
                <IconAction label="移除这条消息" onClick={() => remove(item.id)}><Trash2 /></IconAction>
              </div>
            </div>)}
          </div>}
        </section>}
        <div className="composer-preview">
          <Textarea aria-label="消息内容" placeholder="要求后续变更" value={input} onChange={event => setInput(event.target.value)} />
          <div className="composer-tools">
            <IconAction label="添加消息示例" onClick={() => { setItems(previous => [...previous, { id: Date.now(), text: "检查异常场景并补充验证" }]); setExpanded(true); }}><Plus /></IconAction>
            <span className="permission"><CircleAlert />完全访问权限<ChevronDown /></span>
            <span className="strip-spacer" />
            <span className="model">DeepSeek <ChevronDown /></span>
            <IconAction label="排队发送" onClick={() => { if (input.trim()) { setItems(previous => [...previous, { id: Date.now(), text: input.trim() }]); setInput(""); setExpanded(true); } }}><ArrowUp /></IconAction>
          </div>
        </div>
      </div>
    </main>
    {notice && <div role="status" className="preview-notice" onClick={() => setNotice("")}>{notice}</div>}
    <Dialog open={editing !== null} onOpenChange={open => { if (!open) setEditing(null); }}>
      <DialogContent className="w-[min(440px,calc(100vw-32px))]">
        <DialogHeader><DialogTitle>编辑待发送消息</DialogTitle></DialogHeader>
        <Textarea aria-label="待发送内容" value={draft} onChange={event => setDraft(event.target.value)} />
        <DialogFooter><Button variant="ghost" onClick={() => setEditing(null)}>取消</Button><Button disabled={!draft.trim()} onClick={() => { setItems(previous => previous.map(item => item.id === editing?.id ? { ...item, text: draft.trim() } : item)); setEditing(null); }}>保存</Button></DialogFooter>
      </DialogContent>
    </Dialog>
    <Dialog open={retrying !== null} onOpenChange={open => { if (!open) setRetrying(null); }}>
      <DialogContent className="w-[min(440px,calc(100vw-32px))]">
        <DialogHeader><DialogTitle>重新提交这条消息？</DialogTitle></DialogHeader>
        <p>上次任务可能执行过部分操作，请先检查会话和文件。</p>
        <DialogFooter><Button variant="ghost" onClick={() => setRetrying(null)}>取消</Button><Button onClick={() => { setItems(previous => previous.map(item => item.id === retrying?.id ? { ...item, uncertain: false } : item)); setRetrying(null); }}>确认重试</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  </div>;
}
createRoot(document.getElementById("root")!).render(<Preview />);
