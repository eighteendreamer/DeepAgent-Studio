import { GitMerge } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { cancelRun, resolveApproval, gitIntegrationValidate, gitIntegrationList, gitIntegrationAction, gitRecoveryStatus, gitRecoveryApply, gitRefDiff, type GitIntegrationEntry, type GitRecoveryStatus } from "../../api";
import type { ApprovalRequest } from "../../types";
import { ApprovalDialog } from "../ApprovalDialog";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";

const labels: Record<string, string> = { queued: "待处理", preparing: "准备待完成", prepared: "待审阅", validating: "验证待完成", validation_failed: "验证未通过", validated: "组合检查通过", validation_failed_stage: "组合检查未通过", blocked: "需处理", stale: "需重新生成", merging: "合并中断", merged: "已合并", abandoned: "已移出", interrupted: "已恢复中断阶段", cleanup_running: "开始清理", cleanup_done: "候选已清理", cleanup_retained: "保留待检查", archived: "已归档", recovered_merged: "合入已恢复", recovered_stale: "合入未完成" };
const verificationLabels: Record<string, string> = { running: "组合检查中", passed: "组合检查通过", failed: "组合检查未通过", cancelled: "组合检查已取消", stale: "验证已失效", interrupted: "验证已中断" };
function verified(row: GitIntegrationEntry) {
  return row.verification?.status === "passed" && row.verification.revision === row.candidate?.revision && row.verification.baseline === row.candidate?.baseline;
}
type Confirmation = { title: string; detail: string; run: () => Promise<void> };

export function GitIntegrationPanel({ path, onRefresh }: { path: string; onRefresh?: () => Promise<void> | void }) {
  const [rows, setRows] = useState<GitIntegrationEntry[]>([]);
  const [recovery, setRecovery] = useState<GitRecoveryStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [review, setReview] = useState<{ entry: GitIntegrationEntry; diff: string; truncated: boolean } | null>(null);
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null);
  const [history, setHistory] = useState<GitIntegrationEntry | null>(null);
  const [maintenance, setMaintenance] = useState(false);
  const [validation, setValidation] = useState<{ id: string; runId: string } | null>(null);
  const [approval, setApproval] = useState<ApprovalRequest | null>(null);
  const mounted = useRef(true);
  const validationRun = useRef<string | null>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (validationRun.current) void cancelRun(validationRun.current).catch(error => console.warn("Cancel verification on view close failed", error));
    };
  }, []);
  const load = async () => {
    try {
      const [queue, state] = await Promise.all([gitIntegrationList(path), gitRecoveryStatus(path)]);
      setRows(queue); setRecovery(state); setError("");
    } catch (e) { setError(String(e)); }
  };
  useEffect(() => { void load(); }, [path]);
  const validating = Boolean(validation) || rows.some(row => row.state === "validating");
  useEffect(() => {
    if (!validating) return;
    const timer = window.setInterval(() => { void load(); }, 1500);
    return () => window.clearInterval(timer);
  }, [path, validating]);
  const validate = async (row: GitIntegrationEntry) => {
    if (!row.candidate) return;
    const runId = `git_validation_${crypto.randomUUID()}`;
    validationRun.current = runId;
    setValidation({ id: row.id, runId });
    await execute(async () => {
      const result = await gitIntegrationValidate(path, row.id, row.candidate!.revision, runId, request => {
        if (mounted.current) setApproval(request);
        else void resolveApproval(request.call_id, false).catch(error => console.warn("Resolve closed-view verification approval failed", error));
      });
      if (!mounted.current) return;
      setReview(current => current?.entry.id === result.id ? { ...current, entry: result } : current);
      if (verified(result)) message.success("组合检查通过");
      else message.error(result.error || "组合检查未通过");
    });
    validationRun.current = null;
    if (mounted.current) { setValidation(null); setApproval(null); }
  };
  const answerApproval = async (request: ApprovalRequest, approved: boolean, scope?: string) => {
    try { await resolveApproval(request.call_id, approved, scope); setApproval(null); }
    catch (e) { message.error(String(e)); }
  };
  const cancelValidation = async (runId: string) => {
    try {
      const result = await cancelRun(runId);
      if (!result.accepted) message.info("验证尚在准备或已结束，请刷新后重试");
    } catch (e) { message.error(String(e)); }
  };
  const execute = async (work: () => Promise<void>) => {
    setBusy(true);
    try { await work(); } catch (e) { message.error(String(e)); }
    finally { await load(); await onRefresh?.(); setBusy(false); }
  };
  const active = rows.find(row => !["merged", "abandoned"].includes(row.state));
  const inspect = (row: GitIntegrationEntry) => void execute(async () => {
    if (!["prepared", "validation_failed"].includes(row.state)) await gitIntegrationAction(path, row.id, "prepare");
    const current = (await gitIntegrationList(path)).find(entry => entry.id === row.id);
    if (!current?.candidate || !["prepared", "validation_failed"].includes(current.state)) {
      message.error(current?.error || "成果尚不可交付，请查看任务状态"); return;
    }
    const candidate = current.candidate;
    const diff = await gitRefDiff(path, candidate.baseline, candidate.revision);
    setReview({ entry: current, diff: diff.text, truncated: diff.truncated });
  });
  if (!path) return null;
  const visibleRows = rows.filter(row => maintenance || !["merged", "abandoned"].includes(row.state));
  const approvalCard = approval && <ApprovalDialog request={approval} onApprove={(request, scope) => void answerApproval(request, true, scope)} onReject={request => void answerApproval(request, false)} />;
  return <section className="mb-8 space-y-[18px]" aria-label="Git 合并与恢复">
    {!review && approvalCard}
    <div className="flex min-h-9 flex-wrap items-center justify-between gap-2"><h2 className="text-base font-semibold leading-6 text-text-base">任务成果</h2><div className="flex gap-3"><Button variant="ghost" size="sm" onClick={() => setMaintenance(value => !value)}>{maintenance ? "收起" : "恢复与清理"}</Button><Button variant="ghost" size="sm" disabled={busy} onClick={() => void load()}>刷新</Button></div></div>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    {recovery?.checkout && <div className="flex items-center justify-between gap-3 border-y border-border-theme py-2 text-sm"><span>有中断的文件更新</span><Button size="sm" disabled={busy} onClick={() => setConfirmation({ title: "核对并恢复文件更新", detail: "仅核对完整的更新前后状态。混合状态或新增编辑会保留，需手动检查。", run: () => gitRecoveryApply(path, "checkout") })}>恢复</Button></div>}
    <div className="divide-y divide-border-theme">
      {visibleRows.length === 0 && !error && !maintenance && (
        <div className="flex h-[min(392px,52vh)] flex-col items-center justify-center gap-3">
          <span className="flex size-14 items-center justify-center rounded-2xl bg-ui-tint">
            <GitMerge className="size-6" strokeWidth={1.8} aria-hidden />
          </span>
          <h3 className="text-lg font-semibold leading-7 text-text-base">暂无合并任务</h3>
        </div>
      )}
      {visibleRows.map(row => <div key={row.id} className="py-3 text-sm">
        <div className="flex min-w-0 flex-wrap items-center gap-2"><span className="min-w-0 flex-1 truncate font-mono">{row.origin_run}</span><span>{validation?.id === row.id ? "组合检查中" : labels[row.state] || row.state}</span>
          {row === active && !["merging", "preparing", "validating"].includes(row.state) && <Button size="sm" disabled={busy} onClick={() => inspect(row)}>查看成果</Button>}
          {maintenance && <>
          {row === active && ["prepared", "validation_failed"].includes(row.state) && row.candidate && <Button variant="outline" size="sm" disabled={busy || validating} onClick={() => void validate(row)}>{row.verification_required || row.verification ? "重新验证" : "验证候选"}</Button>}
          {(validation?.id === row.id || row.state === "validating" && row.verification?.run_id) && <Button variant="outline" size="sm" onClick={() => void cancelValidation(validation?.id === row.id ? validation.runId : row.verification!.run_id!)}>取消验证</Button>}
          {row === active && !["merging", "preparing", "validating"].includes(row.state) && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "prepare"); })}>{row.candidate ? "重新生成" : "生成候选"}</Button>}
          {row === active && row.state === "prepared" && row.candidate && <Button size="sm" disabled={busy} onClick={() => void execute(async () => { const candidate = row.candidate!; const diff = await gitRefDiff(path, candidate.baseline, candidate.revision); setReview({ entry: row, diff: diff.text, truncated: diff.truncated }); })}>审阅</Button>}
          {row === active && row.state === "merging" && <Button size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "reconcile"); })}>恢复合并</Button>}
          {row === active && ["preparing", "validating"].includes(row.state) && <Button size="sm" disabled={busy} onClick={() => setConfirmation({ title: "恢复交付阶段", detail: "核对执行器已退出后恢复状态，保留候选、源成果及现有编辑。", run: () => gitIntegrationAction(path, row.id, "reconcile") })}>恢复阶段</Button>}
          {!["merged", "merging", "abandoned", "preparing", "validating"].includes(row.state) && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: "移出合并队列", detail: "保留源 worktree 和成果引用。", run: () => gitIntegrationAction(path, row.id, "abandon") })}>移出</Button>}
          {["merged", "abandoned"].includes(row.state) && row.attempts.length > 0 && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: "清理临时合并目录", detail: "只清理此任务未修改的候选目录；源成果会保留。", run: () => gitIntegrationAction(path, row.id, "cleanup") })}>清理候选</Button>}
          {["merged", "abandoned"].includes(row.state) && <Button variant="ghost" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "archive"); })}>归档</Button>}
          </>}
          {!maintenance && (validation?.id === row.id || row.state === "validating" && row.verification?.run_id) && <Button variant="outline" size="sm" onClick={() => void cancelValidation(validation?.id === row.id ? validation.runId : row.verification!.run_id!)}>取消验证</Button>}
        </div>
        {row.frozen && <div className="mt-1 flex min-w-0 items-center gap-2 text-xs text-text-secondary"><span className="truncate">目标：{row.frozen.branch.replace(/^refs\/heads\//, "")}</span><span className="shrink-0">{row.frozen.inputs.length} 项成果</span></div>}
        <div className="mt-1 flex flex-wrap items-center gap-2 text-xs"><span>{row.verification ? verificationLabels[row.verification.status] || row.verification.status : "尚未组合验证"}</span>{row.cleanup_state && <span>{labels[`cleanup_${row.cleanup_state}`] || row.cleanup_state}</span>}{Boolean(row.history?.length) && <Button variant="ghost" size="sm" onClick={() => setHistory(row)}>阶段记录</Button>}</div>
        {Boolean(row.verification?.checks.length) && <ul className="mt-1 space-y-1 text-xs">{row.verification!.checks.map((check, index) => <li key={index}>{check.passed ? "✓" : "×"} {check.name}</li>)}</ul>}
        {row.error && <p className="mt-1 break-words text-red-600">{row.error}</p>}
      </div>)}
    </div>
    {maintenance && recovery?.worktrees.filter(w => w.locked || !w.managed).map(w => <div key={w.name} className="flex min-w-0 items-center gap-3 border-t border-border-theme py-2 text-sm"><span className="min-w-0 flex-1 truncate">{w.name}</span><Button variant="outline" size="sm" disabled={busy} onClick={() => setConfirmation({ title: w.managed ? "恢复中断的工作区" : "迁移旧工作区", detail: `${w.path}\n核对版本 ${w.revision}，保留现有文件与暂存区。`, run: () => gitRecoveryApply(path, w.managed ? "unlock" : "adopt", w.name, w.revision) })}>{w.managed ? "恢复" : "迁移"}</Button></div>)}
    {recovery?.truncated && <p className="text-sm text-text-secondary">仅显示前 100 个工作区</p>}
    {maintenance && recovery?.outputs.map(output => <div key={output.name} className="flex min-w-0 items-center gap-3 border-t border-border-theme py-2 text-sm"><span className="min-w-0 flex-1 truncate">{output.name}</span><span className="text-text-secondary">{output.integrated ? "已纳入当前分支" : "成果已保留"}</span>{!output.integrated && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, output.revision, "queue"); })}>加入合并队列</Button>}{output.source_present ? <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: "清理源工作区", detail: "仅清理可由成果引用还原的文件。独立暂存、新增编辑或运行中的目录会保留。", run: () => gitRecoveryApply(path, "cleanup", output.name, output.revision) })}>清理目录</Button> : output.integrated && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: "回收已合并成果引用", detail: "仅删除此条临时引用，版本仍由当前工作分支保留。", run: () => gitRecoveryApply(path, "collect", output.name, output.revision) })}>回收引用</Button>}</div>)}
    <Dialog open={Boolean(review)} onOpenChange={open => { if (!open && !busy) setReview(null); }}><DialogContent aria-label="审阅合并候选" className="flex max-h-[85vh] max-w-4xl flex-col"><DialogHeader><DialogTitle>审阅合并候选</DialogTitle><DialogDescription>确认后更新当前工作分支。此处为人工审阅，不代表已运行编译或测试。</DialogDescription></DialogHeader>
      {review && <div className="flex flex-wrap gap-2 px-6"><Button variant="outline" size="sm" disabled={busy} onClick={() => void validate(review.entry)}>重新验证</Button><Button variant="ghost" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, review.entry.id, "prepare"); setReview(null); })}>重新生成</Button></div>}
      <div className="break-all font-mono text-xs">目标分支：{review?.entry.candidate?.branch.replace(/^refs\/heads\//, "")}<br />{review?.entry.candidate?.path}<br />{review?.entry.candidate?.revision}</div>
      {review && <div className="text-sm">{verified(review.entry) ? `已通过 ${review.entry.verification!.checks.length} 项组合检查` : review.entry.verification_required ? "当前候选尚未通过组合验证" : "尚未运行组合验证"}</div>}
      {approvalCard}
      {review?.truncated && <p role="status" className="text-sm text-text-secondary">差异预览已截断，请在候选目录中检查完整内容。</p>}
      <pre className="min-h-0 flex-1 overflow-auto rounded-md border border-border-theme p-3 text-xs">{review?.diff || "无文件差异"}</pre>
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setReview(null)}>取消</Button><Button disabled={busy || Boolean(review?.entry.verification_required && !verified(review.entry))} onClick={() => { const current = review; if (!current?.entry.candidate) return; void execute(async () => { await gitIntegrationAction(path, current.entry.id, "accept", current.entry.candidate!.revision); setReview(null); message.success("已合并"); }); }}>确认合并此版本</Button></DialogFooter>
    </DialogContent></Dialog>
    <Dialog open={Boolean(confirmation)} onOpenChange={open => { if (!open && !busy) setConfirmation(null); }}><DialogContent><DialogHeader><DialogTitle>{confirmation?.title}</DialogTitle><DialogDescription className="whitespace-pre-wrap break-all">{confirmation?.detail}</DialogDescription></DialogHeader><DialogFooter><Button variant="outline" disabled={busy} onClick={() => setConfirmation(null)}>取消</Button><Button disabled={busy} onClick={() => { const current = confirmation; if (current) void execute(async () => { await current.run(); setConfirmation(null); message.success("操作完成"); }); }}>确认</Button></DialogFooter></DialogContent></Dialog>
    <Dialog open={Boolean(history)} onOpenChange={open => { if (!open) setHistory(null); }}><DialogContent aria-label="交付阶段"><DialogHeader><DialogTitle>交付阶段</DialogTitle><DialogDescription>{history?.origin_run}</DialogDescription></DialogHeader>
      {history && (history.history_sequence || 0) > (history.history?.length || 0) && <p className="mx-6 text-sm">仅保留最近 64 条阶段记录</p>}
      <ol className="mx-6 mb-4 max-h-[60vh] divide-y divide-border-theme overflow-auto">{history?.history?.map(event => <li key={event.sequence} className="flex items-center justify-between gap-4 py-2 text-sm"><span>{labels[event.phase] || event.phase}</span><time className="shrink-0 text-xs">{new Date(event.at).toLocaleString()}</time></li>)}</ol>
    </DialogContent></Dialog>
  </section>;
}
