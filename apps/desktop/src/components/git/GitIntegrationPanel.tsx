import { GitMerge } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { cancelRun, resolveApproval, gitIntegrationValidate, gitIntegrationList, gitIntegrationAction, gitRecoveryStatus, gitRecoveryApply, gitRefDiff, type GitIntegrationEntry, type GitRecoveryStatus } from "../../api";
import type { ApprovalRequest } from "../../types";
import { ApprovalDialog } from "../ApprovalDialog";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";
import { useTranslation } from "react-i18next";

const labelKeys: Record<string, string> = { queued: "queued", preparing: "preparing", prepared: "prepared", validating: "validating", validation_failed: "validation_failed", validated: "validated", validation_failed_stage: "validation_failed_stage", blocked: "blocked", stale: "stale", merging: "merging", merged: "merged", abandoned: "abandoned", interrupted: "interrupted", cleanup_running: "cleanup_running", cleanup_done: "cleanup_done", cleanup_retained: "cleanup_retained", archived: "archived", recovered_merged: "recovered_merged", recovered_stale: "recovered_stale" };
const verificationLabelKeys: Record<string, string> = { running: "running", passed: "passed", failed: "failed", cancelled: "cancelled", stale: "stale", interrupted: "interrupted" };
function verified(row: GitIntegrationEntry) {
  return row.verification?.status === "passed" && row.verification.revision === row.candidate?.revision && row.verification.baseline === row.candidate?.baseline;
}
type Confirmation = { title: string; detail: string; run: () => Promise<void> };

export function GitIntegrationPanel({ path, onRefresh }: { path: string; onRefresh?: () => Promise<void> | void }) {
  const { t, i18n } = useTranslation();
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
      if (verified(result)) message.success(t("gitIntegration.validationPassed"));
      else message.error(result.error || t("gitIntegration.validationFailed"));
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
      if (!result.accepted) message.info(t("gitIntegration.validationNotActive"));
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
      message.error(current?.error || t("gitIntegration.resultUnavailable")); return;
    }
    const candidate = current.candidate;
    const diff = await gitRefDiff(path, candidate.baseline, candidate.revision);
    setReview({ entry: current, diff: diff.text, truncated: diff.truncated });
  });
  if (!path) return null;
  const visibleRows = rows.filter(row => maintenance || !["merged", "abandoned"].includes(row.state));
  const approvalCard = approval && <ApprovalDialog request={approval} onApprove={(request, scope) => void answerApproval(request, true, scope)} onReject={request => void answerApproval(request, false)} />;
  return <section className="mb-8 space-y-[18px]" aria-label={t("gitIntegration.ariaLabel")}>
    {!review && approvalCard}
    <div className="flex min-h-9 flex-wrap items-center justify-between gap-2"><h2 className="text-base font-semibold leading-6 text-text-base">{t("gitIntegration.results")}</h2><div className="flex gap-3"><Button variant="ghost" size="sm" onClick={() => setMaintenance(value => !value)}>{maintenance ? t("gitIntegration.collapse") : t("gitIntegration.recoveryAndCleanup")}</Button><Button variant="ghost" size="sm" disabled={busy} onClick={() => void load()}>{t("common.refresh")}</Button></div></div>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    {recovery?.checkout && <div className="flex items-center justify-between gap-3 border-y border-border-theme py-2 text-sm"><span>{t("gitIntegration.interruptedUpdates")}</span><Button size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.restoreUpdatesTitle"), detail: t("gitIntegration.restoreUpdatesDescription"), run: () => gitRecoveryApply(path, "checkout") })}>{t("gitIntegration.restore")}</Button></div>}
    <div className="divide-y divide-border-theme">
      {visibleRows.length === 0 && !error && !maintenance && (
        <div className="flex h-[min(392px,52vh)] flex-col items-center justify-center gap-3">
          <span className="flex size-14 items-center justify-center rounded-2xl bg-ui-tint">
            <GitMerge className="size-6" strokeWidth={1.8} aria-hidden />
          </span>
          <h3 className="text-lg font-semibold leading-7 text-text-base">{t("gitIntegration.empty")}</h3>
        </div>
      )}
      {visibleRows.map(row => <div key={row.id} className="py-3 text-sm">
        <div className="flex min-w-0 flex-wrap items-center gap-2"><span className="min-w-0 flex-1 truncate font-mono">{row.origin_run}</span><span>{validation?.id === row.id ? t("gitIntegration.verificationRunning") : labelKeys[row.state] ? t(`gitIntegration.states.${labelKeys[row.state]}`) : row.state}</span>
          {row === active && !["merging", "preparing", "validating"].includes(row.state) && <Button size="sm" disabled={busy} onClick={() => inspect(row)}>{t("gitIntegration.viewResult")}</Button>}
          {maintenance && <>
          {row === active && ["prepared", "validation_failed"].includes(row.state) && row.candidate && <Button variant="outline" size="sm" disabled={busy || validating} onClick={() => void validate(row)}>{row.verification_required || row.verification ? t("gitIntegration.revalidate") : t("gitIntegration.validateCandidate")}</Button>}
          {(validation?.id === row.id || row.state === "validating" && row.verification?.run_id) && <Button variant="outline" size="sm" onClick={() => void cancelValidation(validation?.id === row.id ? validation.runId : row.verification!.run_id!)}>{t("gitIntegration.cancelValidation")}</Button>}
          {row === active && !["merging", "preparing", "validating"].includes(row.state) && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "prepare"); })}>{row.candidate ? t("gitIntegration.regenerate") : t("gitIntegration.generateCandidate")}</Button>}
          {row === active && row.state === "prepared" && row.candidate && <Button size="sm" disabled={busy} onClick={() => void execute(async () => { const candidate = row.candidate!; const diff = await gitRefDiff(path, candidate.baseline, candidate.revision); setReview({ entry: row, diff: diff.text, truncated: diff.truncated }); })}>{t("gitIntegration.review")}</Button>}
          {row === active && row.state === "merging" && <Button size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "reconcile"); })}>{t("gitIntegration.restoreMerge")}</Button>}
          {row === active && ["preparing", "validating"].includes(row.state) && <Button size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.restoreStageTitle"), detail: t("gitIntegration.restoreStageDescription"), run: () => gitIntegrationAction(path, row.id, "reconcile") })}>{t("gitIntegration.restoreStage")}</Button>}
          {!["merged", "merging", "abandoned", "preparing", "validating"].includes(row.state) && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.removeQueueTitle"), detail: t("gitIntegration.removeQueueDescription"), run: () => gitIntegrationAction(path, row.id, "abandon") })}>{t("gitIntegration.remove")}</Button>}
          {["merged", "abandoned"].includes(row.state) && row.attempts.length > 0 && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.cleanupTitle"), detail: t("gitIntegration.cleanupDescription"), run: () => gitIntegrationAction(path, row.id, "cleanup") })}>{t("gitIntegration.cleanup")}</Button>}
          {["merged", "abandoned"].includes(row.state) && <Button variant="ghost" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, row.id, "archive"); })}>{t("gitIntegration.archive")}</Button>}
          </>}
          {!maintenance && (validation?.id === row.id || row.state === "validating" && row.verification?.run_id) && <Button variant="outline" size="sm" onClick={() => void cancelValidation(validation?.id === row.id ? validation.runId : row.verification!.run_id!)}>{t("gitIntegration.cancelValidation")}</Button>}
        </div>
        {row.frozen && <div className="mt-1 flex min-w-0 items-center gap-2 text-xs text-text-secondary"><span className="truncate">{t("gitIntegration.target")}{row.frozen.branch.replace(/^refs\/heads\//, "")}</span><span className="shrink-0">{t("gitIntegration.resultCount", { count: row.frozen.inputs.length })}</span></div>}
        <div className="mt-1 flex flex-wrap items-center gap-2 text-xs"><span>{row.verification ? verificationLabelKeys[row.verification.status] ? t(`gitIntegration.verificationStates.${verificationLabelKeys[row.verification.status]}`) : row.verification.status : t("gitIntegration.notVerified")}</span>{row.cleanup_state && <span>{labelKeys[`cleanup_${row.cleanup_state}`] ? t(`gitIntegration.states.${labelKeys[`cleanup_${row.cleanup_state}`]}`) : row.cleanup_state}</span>}{Boolean(row.history?.length) && <Button variant="ghost" size="sm" onClick={() => setHistory(row)}>{t("gitIntegration.stageHistory")}</Button>}</div>
        {Boolean(row.verification?.checks.length) && <ul className="mt-1 space-y-1 text-xs">{row.verification!.checks.map((check, index) => <li key={index}>{check.passed ? "✓" : "×"} {check.name}</li>)}</ul>}
        {row.error && <p className="mt-1 break-words text-red-600">{row.error}</p>}
      </div>)}
    </div>
    {maintenance && recovery?.worktrees.filter(w => w.locked || !w.managed).map(w => <div key={w.name} className="flex min-w-0 items-center gap-3 border-t border-border-theme py-2 text-sm"><span className="min-w-0 flex-1 truncate">{w.name}</span><Button variant="outline" size="sm" disabled={busy} onClick={() => setConfirmation({ title: w.managed ? t("gitIntegration.restoreWorkspaceTitle") : t("gitIntegration.adoptWorkspaceTitle"), detail: `${w.path}\n${t("gitIntegration.revisionHint", { revision: w.revision })}`, run: () => gitRecoveryApply(path, w.managed ? "unlock" : "adopt", w.name, w.revision) })}>{w.managed ? t("gitIntegration.restore") : t("gitIntegration.migrate")}</Button></div>)}
    {recovery?.truncated && <p className="text-sm text-text-secondary">{t("gitIntegration.workspaceLimit")}</p>}
    {maintenance && recovery?.outputs.map(output => <div key={output.name} className="flex min-w-0 items-center gap-3 border-t border-border-theme py-2 text-sm"><span className="min-w-0 flex-1 truncate">{output.name}</span><span className="text-text-secondary">{output.integrated ? t("gitIntegration.integrated") : t("gitIntegration.resultRetained")}</span>{!output.integrated && <Button variant="outline" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, output.revision, "queue"); })}>{t("gitIntegration.enqueue")}</Button>}{output.source_present ? <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.cleanupSourceTitle"), detail: t("gitIntegration.cleanupSourceDescription"), run: () => gitRecoveryApply(path, "cleanup", output.name, output.revision) })}>{t("gitIntegration.cleanupDirectory")}</Button> : output.integrated && <Button variant="ghost" size="sm" disabled={busy} onClick={() => setConfirmation({ title: t("gitIntegration.collectTitle"), detail: t("gitIntegration.collectDescription"), run: () => gitRecoveryApply(path, "collect", output.name, output.revision) })}>{t("gitIntegration.collect")}</Button>}</div>)}
    <Dialog open={Boolean(review)} onOpenChange={open => { if (!open && !busy) setReview(null); }}><DialogContent aria-label={t("gitIntegration.reviewCandidate")} className="flex max-h-[85vh] max-w-4xl flex-col"><DialogHeader><DialogTitle>{t("gitIntegration.reviewCandidate")}</DialogTitle><DialogDescription>{t("gitIntegration.reviewDescription")}</DialogDescription></DialogHeader>
      {review && <div className="flex flex-wrap gap-2 px-6"><Button variant="outline" size="sm" disabled={busy} onClick={() => void validate(review.entry)}>{t("gitIntegration.revalidate")}</Button><Button variant="ghost" size="sm" disabled={busy} onClick={() => void execute(async () => { await gitIntegrationAction(path, review.entry.id, "prepare"); setReview(null); })}>{t("gitIntegration.regenerate")}</Button></div>}
      <div className="break-all font-mono text-xs">{t("gitIntegration.targetBranch")}{review?.entry.candidate?.branch.replace(/^refs\/heads\//, "")}<br />{review?.entry.candidate?.path}<br />{review?.entry.candidate?.revision}</div>
      {review && <div className="text-sm">{verified(review.entry) ? t("gitIntegration.checksPassed", { count: review.entry.verification!.checks.length }) : review.entry.verification_required ? t("gitIntegration.candidateNotVerified") : t("gitIntegration.notVerified")}</div>}
      {approvalCard}
      {review?.truncated && <p role="status" className="text-sm text-text-secondary">{t("gitIntegration.diffTruncated")}</p>}
      <pre className="min-h-0 flex-1 overflow-auto rounded-md border border-border-theme p-3 text-xs">{review?.diff || t("gitIntegration.noDiff")}</pre>
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setReview(null)}>{t("common.cancel")}</Button><Button disabled={busy || Boolean(review?.entry.verification_required && !verified(review.entry))} onClick={() => { const current = review; if (!current?.entry.candidate) return; void execute(async () => { await gitIntegrationAction(path, current.entry.id, "accept", current.entry.candidate!.revision); setReview(null); message.success(t("gitIntegration.merged")); }); }}>{t("gitIntegration.confirmMerge")}</Button></DialogFooter>
    </DialogContent></Dialog>
    <Dialog open={Boolean(confirmation)} onOpenChange={open => { if (!open && !busy) setConfirmation(null); }}><DialogContent><DialogHeader><DialogTitle>{confirmation?.title}</DialogTitle><DialogDescription className="whitespace-pre-wrap break-all">{confirmation?.detail}</DialogDescription></DialogHeader><DialogFooter><Button variant="outline" disabled={busy} onClick={() => setConfirmation(null)}>{t("common.cancel")}</Button><Button disabled={busy} onClick={() => { const current = confirmation; if (current) void execute(async () => { await current.run(); setConfirmation(null); message.success(t("gitIntegration.actionCompleted")); }); }}>{t("common.confirm")}</Button></DialogFooter></DialogContent></Dialog>
    <Dialog open={Boolean(history)} onOpenChange={open => { if (!open) setHistory(null); }}><DialogContent aria-label={t("gitIntegration.deliveryStage")}><DialogHeader><DialogTitle>{t("gitIntegration.deliveryStage")}</DialogTitle><DialogDescription>{history?.origin_run}</DialogDescription></DialogHeader>
      {history && (history.history_sequence || 0) > (history.history?.length || 0) && <p className="mx-6 text-sm">{t("gitIntegration.historyLimit", { count: history.history?.length ?? 0 })}</p>}
      <ol className="mx-6 mb-4 max-h-[60vh] divide-y divide-border-theme overflow-auto">{history?.history?.map(event => <li key={event.sequence} className="flex items-center justify-between gap-4 py-2 text-sm"><span>{labelKeys[event.phase] ? t(`gitIntegration.states.${labelKeys[event.phase]}`) : event.phase}</span><time className="shrink-0 text-xs">{new Date(event.at).toLocaleString(i18n.language)}</time></li>)}</ol>
    </DialogContent></Dialog>
  </section>;
}
