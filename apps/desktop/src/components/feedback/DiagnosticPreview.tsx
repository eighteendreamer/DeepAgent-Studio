import { memo, useMemo } from "react";
import { useTranslation } from "react-i18next";
import styles from "./FeedbackScope.module.css";

type Entry = {
  event: string; source: string; tool?: string; skill?: string; action?: string;
  duration_ms?: number; http_status?: number; error?: string; stage?: string;
  exit_code?: number; ok?: boolean; causes?: string[]; call?: number;
};
type Turn = {
  number: number; run: number; status: string; events: Entry[]; missing?: string[];
  messages: {role: string; bytes: number; attachments: unknown[]; parts: {kind: string; tool?: string; state?: string}[]}[];
};

export const DiagnosticPreview = memo(function DiagnosticPreview({report}: {report: string}) {
  const { t } = useTranslation();
  const labels: Record<string, string> = {
    succeeded:t("feedback.labels.succeeded"), failed:t("feedback.labels.failed"),
    cancelled:t("feedback.labels.cancelled"), interrupted:t("feedback.labels.interrupted"),
    unknown:t("feedback.labels.unknown"), user:t("feedback.labels.user"),
    assistant:t("feedback.labels.assistant"), reasoning:t("feedback.labels.reasoning"),
    text:t("feedback.labels.text"), error:t("feedback.labels.error"), ok:t("feedback.labels.ok"),
    running:t("feedback.labels.running"), tool_started:t("feedback.labels.toolStarted"),
    tool_completed:t("feedback.labels.toolCompleted"), tool_blocked:t("feedback.labels.toolBlocked"),
    select_skill:t("feedback.labels.selectSkill"), tool_failed:t("feedback.labels.toolFailed"),
    not_found:t("feedback.labels.notFound"), permission_denied:t("feedback.labels.permissionDenied"),
    authentication:t("feedback.labels.authentication"), before_headers:t("feedback.labels.beforeHeaders"),
    before_output:t("feedback.labels.beforeOutput"), streaming:t("feedback.labels.streaming"),
    http:"HTTP", terminal:t("feedback.labels.terminal"),
    approval_required:t("feedback.labels.approvalRequired"), unclassified:t("feedback.labels.unclassified"),
    runtime_logs:t("feedback.labels.runtimeLogs"), run_events:t("feedback.labels.runEvents"),
    conversation:t("feedback.labels.conversation"), wire_request:t("feedback.labels.wireRequest"),
    exchange_items:t("feedback.labels.exchangeItems"),
  };
  const label = (key: string) => labels[key] ?? key;
  const data = useMemo(() => JSON.parse(report) as {schema_version: number; turns: Turn[]}, [report]);
  return (
    <div data-diagnostic-preview className={`${styles.scroll} max-h-72 select-text overflow-auto rounded-lg bg-hover-bg px-3 text-xs leading-5 [overflow-wrap:anywhere]`}>
      {data.schema_version === 3 && data.turns.map(turn => {
        const key = (e: Entry) => `${e.event.replace("model_attempt_receipt","responses_attempt_receipt")}:${e.call ?? ""}`;
        const runtime = new Set(turn.events.filter(e=>e.source==="runtime").map(key));
        const events = turn.events.filter(e => e.source !== "ledger" || !runtime.has(key(e)));
        const tools = events.filter(e => e.skill || ["tool_started","tool_completed","tool_blocked"].includes(e.event));
        const detailed = new Set(events.filter(e => e.http_status || e.stage).map(e => e.error));
        const issues = events.filter(e => e.error || e.http_status && e.http_status >= 400)
          .filter(e => e.http_status || e.stage || !detailed.has(e.error));
        const reasons = new Set(issues.map(e => [e.http_status,e.stage && label(e.stage),e.error && label(e.error),...(e.causes ?? []).map(label)].filter(Boolean).join(" · ")));
        return <details key={turn.run} open className="border-b border-border-theme py-2">
          <summary className="cursor-pointer font-medium">
            {t("feedback.round",{n:turn.number ?? turn.run})} · {label(turn.status)} · {t("feedback.eventCount",{n:turn.events.length})}
          </summary>
          {turn.messages.map((m,i)=><div className="text-text-secondary" key={i}>
            {label(m.role)} · {m.bytes} B · {m.parts.map(p=>p.tool ? `${p.tool} (${label(p.state ?? "unknown")})` : label(p.kind)).join(" → ")}
            {m.attachments.length > 0 && ` · ${t("feedback.fileCount",{n:m.attachments.length})}`}
          </div>)}
          {tools.map((e,i)=><div key={i}>
            {[e.call && `#${e.call}`,e.tool,e.skill,label(e.action ?? e.event),
              e.ok === undefined ? null : label(e.ok ? "ok" : "failed"),
              e.exit_code !== undefined && `exit ${e.exit_code}`,
              e.duration_ms !== undefined && `${e.duration_ms} ms`].filter(Boolean).join(" · ")}
          </div>)}
          {[...reasons].map(reason=><div key={reason} className="text-orange-600 dark:text-orange-400">{reason}</div>)}
          {!!turn.missing?.length && <div className="text-text-secondary">{t("feedback.missingRecords")} {turn.missing.map(label).join(", ")}</div>}
        </details>;
      })}
      <details className="py-2" data-diagnostic-raw>
        <summary className="cursor-pointer font-medium">{t("feedback.rawReport")}</summary>
        <pre className="mt-2 whitespace-pre-wrap break-words">{report}</pre>
      </details>
    </div>
  );
});
