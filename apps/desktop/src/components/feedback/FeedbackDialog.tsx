import { useEffect, useRef, useState } from "react";
import {
  Bug,
  CheckCircle2,
  ChevronRight,
  ImagePlus,
  Lightbulb,
  LoaderCircle,
  MessageCircle,
  MessageSquarePlus,
  ShieldCheck,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SessionSummary } from "../../types";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogTitle } from "../shadcn/dialog";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
import {
  emptyDraft,
  endpoint,
  failed,
  feedbackBody,
  isSimulator,
  listTurns,
  recommended,
  sendFeedback,
  snapshot,
  type Draft,
  type LocalTurn,
  type Scope,
} from "./feedback";

const destination = endpoint(import.meta.env.VITE_FEEDBACK_URL, import.meta.env.DEV);
const simulation = isSimulator(destination);
const kinds = [
  ["bug", Bug],
  ["idea", Lightbulb],
  ["other", MessageCircle],
] as const;
const surface = "rounded-xl border border-border-theme bg-bg-base";
const input = `${surface} w-full px-3 py-2 text-sm outline-none focus:border-text-secondary`;
const link = "text-xs text-blue-600 dark:text-blue-400 hover:underline";
type Request = { session: string | null; run?: string };
type Props = { request: Request | null; sessions: SessionSummary[]; close: () => void };

function Picture({
  file,
  remove,
  onPreview,
}: {
  file: File;
  remove: () => void;
  onPreview: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const [url, setUrl] = useState("");
  useEffect(() => {
    const src = URL.createObjectURL(file);
    setUrl(src);
    return () => URL.revokeObjectURL(src);
  }, [file]);
  return (
    <div className="relative flex">
      {url && (
        <ImagePreviewTrigger
          src={url}
          onOpenChange={onPreview}
          alt={t("feedback.screenshot")}
          triggerClassName="rounded-lg bg-hover-bg"
          imageClassName="h-14 w-20 object-contain"
        />
      )}
      <button
        type="button"
        className="absolute -right-1 -top-1 rounded-full bg-text-base p-0.5 text-bg-base"
        aria-label={t("feedback.remove")}
        onClick={remove}
      >
        <X size={13} />
      </button>
    </div>
  );
}
function ScopePicker({
  sessions,
  scope,
  cancel,
  apply,
}: {
  sessions: SessionSummary[];
  scope: Scope;
  cancel: () => void;
  apply: (scope: Scope) => void;
}) {
  const { t } = useTranslation();
  const [session, setSession] = useState(scope.session);
  const [ids, setIds] = useState(scope.turns.map((row) => row.id));
  const [rows, setRows] = useState<LocalTurn[] | null>();
  useEffect(() => {
    let active = true;
    if (session)
      listTurns(session)
        .then((value) => {
          if (active) setRows(value);
        })
        .catch(() => {
          if (active) setRows(null);
        });
    return () => {
      active = false;
    };
  }, [session]);
  const selected = rows?.filter((row) => ids.includes(row.id)).reverse() ?? [];
  return (
    <div className="flex min-h-0 flex-col gap-3">
      <p className="text-xs text-text-secondary">{t("feedback.scopeNote")}</p>
      <select
        className={input}
        value={session}
        aria-label={t("feedback.conversation")}
        onChange={(e) => {
          setIds([]);
          setRows(undefined);
          setSession(e.target.value);
        }}
      >
        <option value="">{t("feedback.none")}</option>
        {session && !sessions.some((s) => s.id === session) && (
          <option value={session}>{t("feedback.current")}</option>
        )}
        {sessions.map((s) => (
          <option key={s.id} value={s.id}>
            {s.title || t("sidebar.newChat")}
          </option>
        ))}
      </select>
      {session && (
        <div className="custom-scrollbar max-h-[44vh] space-y-1 overflow-auto">
          {!rows?.length && (
            <p className="py-5 text-center text-sm text-text-secondary">
              {t(rows === undefined ? "feedback.loading" : "feedback.noTurns")}
            </p>
          )}
          {rows?.map((row) => {
            const checked = ids.includes(row.id);
            const ts = row.timestamp;
            const date = ts ? new Date(ts < 1e11 ? ts * 1000 : ts).toLocaleString() : "";
            return (
              <label
                key={row.id}
                className={`flex cursor-pointer items-center gap-3 rounded-lg border px-3 py-2 text-sm ${checked ? "border-blue-400/60 bg-blue-500/10" : "border-transparent hover:bg-hover-bg"}`}
              >
                <input
                  type="checkbox"
                  checked={checked}
                  disabled={!checked && ids.length >= 5}
                  onChange={() => setIds(checked ? ids.filter((x) => x !== row.id) : [...ids, row.id])}
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate">{row.label || t("feedback.noTitle")}</span>
                  <span className="text-xs text-text-secondary">
                    {t("feedback.round", { n: row.number })}　{date}
                  </span>
                </span>
                <span className={`text-xs ${failed(row) ? "text-orange-500" : "text-text-secondary"}`}>
                  {t(
                    failed(row)
                      ? "feedback.failed"
                      : row.status === "succeeded"
                        ? "feedback.completed"
                        : row.status === "cancelled"
                          ? "feedback.cancelled"
                          : "feedback.unknown",
                  )}
                </span>
              </label>
            );
          })}
        </div>
      )}
      <div className="flex items-center justify-end gap-2">
        <span className="mr-auto text-xs text-text-secondary">
          {t("feedback.selected", { n: selected.length })}
        </span>
        <Button variant="ghost" onClick={cancel}>
          {t("feedback.cancel")}
        </Button>
        <Button
          data-feedback-apply
          disabled={!!session && (!selected.length || selected.length > 5)}
          onClick={() => apply({ session, turns: selected })}
        >
          {t("feedback.apply")}
        </Button>
      </div>
    </div>
  );
}

export default function FeedbackDialog({ request, sessions, close }: Props) {
  const { t } = useTranslation();
  // Only keep user-authored drafts in memory. Local scope and approval expire on close.
  const [draft, setDraft] = useState<Draft>(emptyDraft);
  // Retrying an unchanged payload after reopening must keep its submission ID.
  const lastAttempt = useRef<{ signature: string; id: string } | null>(null);
  const revision = useRef(0);
  const [scope, setScope] = useState<Scope>({ session: "", turns: [] });
  const [previewing, setPreviewing] = useState(false);
  const [picker, setPicker] = useState(false);
  const [loading, setLoading] = useState(false);
  const [report, setReport] = useState<string | null>();
  const [approved, setApproved] = useState(false);
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [receipt, setReceipt] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const locked = useRef(false);
  const opened = useRef<Request | null>(null);
  const change = (patch: Partial<Draft>) => {
    revision.current++;
    setDraft((prev) => ({ ...prev, ...patch }));
    setError("");
  };
  const resetAuthorization = () => {
    setApproved(false);
    setShow(false);
    setReport(undefined);
  };
  useEffect(() => {
    let active = true;
    resetAuthorization();
    setPicker(false);
    setPreviewing(false);
    setReceipt("");
    setError("");
    const session = request?.session ?? "";
    if (request?.run && draft.kind !== "bug" && request !== opened.current) {
      opened.current = request;
      change({ kind: "bug" });
      return;
    }
    opened.current = request;
    setScope({ session, turns: [] });
    if (!request || !session || draft.kind !== "bug") {
      setLoading(false);
      return;
    }
    setLoading(true);
    listTurns(session)
      .then((rows) => {
        if (!active) return;
        const row = recommended(rows, request.run);
        if (row) setScope({ session, turns: [row] });
        else if (request.run) setError("unavailable");
      })
      .catch(() => {
        if (active) setError("unavailable");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [request, draft.kind]);
  useEffect(() => {
    if (!request || draft.kind !== "bug" || !scope.turns.length) return;
    let active = true;
    snapshot(scope)
      .then((value) => {
        if (active) setReport(value);
      })
      .catch(() => {
        if (active) setReport(null);
      });
    return () => {
      active = false;
    };
  }, [scope, request, draft.kind]);
  function add(files: FileList) {
    const images = [...draft.images, ...Array.from(files)];
    if (
      images.length > 3 ||
      images.some(
        (file) =>
          !["image/png", "image/jpeg", "image/webp"].includes(file.type) ||
          !file.size ||
          file.size > 5 * 1024 * 1024,
      )
    )
      return setError("image");
    change({ images });
  }
  async function submit() {
    if (locked.current || !destination || !draft.text.trim()) return;
    locked.current = true;
    setBusy(true);
    setError("");
    try {
      const log = approved && report ? report : undefined;
      const last = lastAttempt.current;
      const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(log ?? ""));
      const signature = revision.current + ":" + Array.from(new Uint8Array(bytes)).join(",");
      const id = last?.signature === signature ? last.id : crypto.randomUUID();
      lastAttempt.current = { id, signature };
      const result = await sendFeedback(destination, feedbackBody(id, draft, log));
      if (result.id) {
        lastAttempt.current = null;
        setReceipt(result.id);
        change(emptyDraft);
        resetAuthorization();
      } else setError(result.error ?? "network");
    } catch {
      setError("network");
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }
  const label = sessions.find((s) => s.id === scope.session)?.title || t("feedback.current");
  return (
    <Dialog
      open={!!request}
      onOpenChange={(open) => {
        if (!open && !locked.current) close();
      }}
    >
      <DialogContent
        closeOnEscape={!previewing}
        data-feedback-dialog
        className="max-w-[510px] gap-3 rounded-2xl border border-border-theme bg-elevated-bg p-5 text-text-base shadow-2xl"
        aria-label={t("feedback.title")}
      >
        <header className="flex items-center justify-between">
          <DialogTitle className="flex items-center gap-2 text-[17px]">
            <MessageSquarePlus size={18} />
            {t(picker ? "feedback.choose" : "feedback.title")}
          </DialogTitle>
          <Button
            aria-label={t("feedback.close")}
            variant="ghost"
            size="icon"
            disabled={busy}
            onClick={close}
          >
            <X size={17} />
          </Button>
        </header>
        {receipt ? (
          <div className="flex flex-col items-center gap-3 pb-2" role="status">
            <CheckCircle2 className="text-emerald-500" />
            <b>{t(simulation ? "feedback.simulated" : "feedback.sent")}</b>
            <code className="select-text">{receipt}</code>
            <Button onClick={close}>{t("feedback.done")}</Button>
          </div>
        ) : picker ? (
          <ScopePicker
            sessions={sessions}
            scope={scope}
            cancel={() => setPicker(false)}
            apply={(next) => {
              resetAuthorization();
              setScope(next);
              setPicker(false);
              setError("");
            }}
          />
        ) : (
          <form
            className="custom-scrollbar min-h-0 overflow-y-auto"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
            onPaste={(e) => {
              if (!busy && e.clipboardData.files.length) {
                e.preventDefault();
                add(e.clipboardData.files);
              }
            }}
          >
            <fieldset disabled={busy} className="flex min-w-0 flex-col gap-3">
              <p className="text-[13px] text-text-secondary">{t(simulation ? "feedback.local" : "feedback.about")}</p>
              <div className="flex gap-2">
                {kinds.map(([kind, Icon]) => (
                  <Button
                    key={kind}
                    data-kind={kind}
                    variant={draft.kind === kind ? "secondary" : "outline"}
                    aria-pressed={draft.kind === kind}
                    className={`flex-1 px-1 ${draft.kind === kind ? "ring-1 ring-text-secondary" : ""}`}
                    onClick={() => {
                      if (kind !== draft.kind) {
                        resetAuthorization();
                        change({ kind });
                      }
                    }}
                  >
                    <Icon size={15} />
                    {t(`feedback.${kind}`)}
                  </Button>
                ))}
              </div>
              <div className={`${surface} focus-within:border-text-secondary`}>
                <textarea
                  className="block min-h-28 w-full resize-y bg-transparent px-3 py-2.5 text-sm outline-none"
                  aria-label={t("feedback.description")}
                  placeholder={t(`feedback.${draft.kind}Hint`)}
                  value={draft.text}
                  required
                  maxLength={2000}
                  onChange={(e) => change({ text: e.target.value })}
                />
                {draft.images.length > 0 && (
                  <div className="flex flex-wrap gap-3 px-3 py-2">
                    {draft.images.map((file, i) => (
                      <Picture
                        key={i}
                        file={file}
                        onPreview={setPreviewing}
                        remove={() => change({ images: draft.images.filter((_, n) => i !== n) })}
                      />
                    ))}
                  </div>
                )}
                <div className="flex items-center justify-between p-1 pr-3 text-xs text-text-secondary">
                  <input
                    hidden
                    type="file"
                    ref={inputRef}
                    accept="image/png,image/jpeg,image/webp"
                    multiple
                    onChange={(e) => {
                      if (e.target.files) add(e.target.files);
                      e.target.value = "";
                    }}
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={draft.images.length >= 3}
                    onClick={() => inputRef.current?.click()}
                  >
                    <ImagePlus size={15} />
                    {t("feedback.add")}
                  </Button>
                  {draft.text.length} / 2000
                </div>
              </div>
              <input
                type="email"
                aria-label={t("feedback.email")}
                className={input}
                placeholder={t("feedback.email")}
                maxLength={254}
                value={draft.email}
                onChange={(e) => change({ email: e.target.value })}
              />
              {draft.kind === "bug" && (
                <div className={`${surface} space-y-2 p-3 text-[13px]`}>
                  <div className="flex items-center justify-between gap-2">
                    <strong className="font-medium">{t("feedback.scope")}</strong>
                    <button
                      type="button"
                      className={`${link} flex items-center`}
                      disabled={loading}
                      data-feedback-scope
                      onClick={() => setPicker(true)}
                    >
                      {t("feedback.choose")}
                      <ChevronRight size={14} />
                    </button>
                  </div>
                  <div className="truncate text-xs text-text-secondary">
                    {loading
                      ? t("feedback.loading")
                      : scope.turns.length
                        ? `${label} · ${scope.turns.map((row) => t("feedback.round", { n: row.number })).join(" / ")}`
                        : t("feedback.none")}
                  </div>
                  {scope.turns.length > 0 &&
                    (report ? (
                      <>
                        <div className="flex items-center justify-between gap-2 border-t border-border-theme pt-2">
                          <label className="flex cursor-pointer items-center gap-2">
                            <input
                              data-feedback-consent
                              type="checkbox"
                              checked={approved}
                              onChange={(e) => {
                                setApproved(e.target.checked);
                                setError("");
                              }}
                            />
                            {t("feedback.consent")}
                          </label>
                          <button
                            type="button"
                            className={link}
                            aria-expanded={show}
                            data-feedback-preview
                            onClick={() => setShow(!show)}
                          >
                            {t(show ? "feedback.hide" : "feedback.inspect")}
                          </button>
                        </div>
                        <p className="text-xs text-text-secondary">{t("feedback.includes")}</p>
                        {show && (
                          <pre className="custom-scrollbar max-h-44 select-text overflow-auto rounded-lg bg-hover-bg p-2 text-xs">
                            {report}
                          </pre>
                        )}
                      </>
                    ) : (
                      <span className="text-xs text-text-secondary">
                        {t(report === null ? "feedback.errors.unavailable" : "feedback.loading")}
                      </span>
                    ))}
                </div>
              )}
              <p className="flex gap-2 text-xs leading-5 text-text-secondary">
                <ShieldCheck size={15} className="mt-0.5 shrink-0" />
                {t("feedback.privacy")}
              </p>
              {(error || !destination) && (
                <p role="alert" className="text-xs text-orange-600 dark:text-orange-400">
                  {t(`feedback.errors.${error || "disabled"}`)}
                </p>
              )}
              <div className="flex items-center justify-end gap-2">
                <Button
                  variant="ghost"
                  className="mr-auto"
                  onClick={() => {
                    lastAttempt.current = null;
                    change(emptyDraft);
                    resetAuthorization();
                    setScope({ session: "", turns: [] });
                  }}
                >
                  {t("feedback.clear")}
                </Button>
                <Button variant="ghost" onClick={close}>
                  {t("feedback.cancel")}
                </Button>
                <Button
                  type="submit"
                  disabled={!draft.text.trim() || !destination || busy}
                  data-feedback-submit
                >
                  {busy && <LoaderCircle size={14} className="animate-spin" />}
                  {t(busy ? "feedback.sending" : simulation ? "feedback.testSend" : "feedback.send")}
                </Button>
              </div>
            </fieldset>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
