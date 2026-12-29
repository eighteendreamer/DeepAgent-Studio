import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  ChevronRight,
  ImagePlus,
  Info,
  LoaderCircle,
  Check,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type { SessionSummary } from "../../types";
import { DropdownMenu } from "../arc/dropdown-menu/dropdown-menu";
import { SortableDataTable, type DataColumn } from "../arc/sortable-data-table/sortable-data-table";
import { Checkbox } from "../shadcn/checkbox";
import tokens from "../shadcn/arc/control-tokens.module.css";
import styles from "./FeedbackScope.module.css";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogTitle } from "../shadcn/dialog";
import { ImagePreviewTrigger } from "../ImagePreviewTrigger";
import { message } from "../message";
import { DiagnosticPreview } from "./DiagnosticPreview";
import { prepareScreenshot } from "./screenshot";
import { TransferChannel, type Transfer } from "./TransferChannel";
import {
  emptyDraft,
  endpoint,
  failed,
  feedbackBody,
  isSimulator,
  listTurns,
  recommended,
  submitFeedback,
  sessionOptions,
  snapshot,
  type Draft,
  type LocalTurn,
  type Scope,
} from "./feedback";

const destination = endpoint(import.meta.env.VITE_FEEDBACK_URL, import.meta.env.DEV);
const simulation = isSimulator(destination);
const maxTurns = 5;
const kinds = ["bug", "idea", "other"] as const;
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

const sessionDate = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "2-digit", day: "2-digit" });
const sessionClock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" });

function SessionTime({ date }: { date: Date }) {
  return (
    <time className={styles.sessionTime} dateTime={date.toISOString()}>
      <span>{sessionDate.format(date)}</span>
      <span>{sessionClock.format(date)}</span>
    </time>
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
  const selected = rows?.filter((row) => ids.includes(row.id)).sort((a, b) => a.number - b.number) ?? [];
  const options = [
    { id: "", title: t("feedback.none"), updated: undefined },
    ...sessionOptions(sessions, t("sidebar.newChat")),
  ];
  if (session && !sessions.some((item) => item.id === session))
    options.splice(1, 0, { id: session, title: t("feedback.current"), updated: undefined });
  const current = options.find((item) => item.id === session) ?? options[0];
  const columns: DataColumn<LocalTurn>[] = [
    {
      key: "number",
      label: t("feedback.roundColumn"),
      width: 83,
      render: (row) => <span className="tabular-nums">{t("feedback.round", { n: row.number })}</span>,
    },
    {
      key: "label",
      label: t("feedback.messageColumn"),
      render: (row) => <HoverInfo content={row.label}><span>{row.label || t("feedback.noTitle")}</span></HoverInfo>,
    },
    {
      key: "timestamp",
      label: t("feedback.timeColumn"),
      width: 155,
      render: (row) => {
        const ts = row.timestamp;
        if (!ts) return "—";
        const date = new Date(ts < 1e11 ? ts * 1000 : ts);
        return (
          <HoverInfo content={date.toLocaleString()}><time className="tabular-nums text-text-secondary text-xs">
            {date.toLocaleDateString(undefined, { year: "numeric", month: "2-digit", day: "2-digit" })}{" "}
            {date.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hour12: false })}
          </time></HoverInfo>
        );
      },
    },
    {
      key: "status",
      label: t("feedback.statusColumn"),
      width: 108,
      render: (row) => {
        const state = failed(row)
          ? "failed"
          : row.status === "succeeded"
            ? "completed"
            : row.status === "cancelled"
              ? "cancelled"
              : "unknown";
        return (
          <span className={styles.status} data-outcome={state}>
            {t(`feedback.${state}`)}
          </span>
        );
      },
    },
  ];
  return (
    <div className={`${tokens.tokens} flex min-h-0 flex-col gap-3`} data-feedback-picker>
      <DropdownMenu
        label={current.title}
        trailing={current.updated && <SessionTime date={current.updated} />}
        ariaLabel={[t("feedback.conversation"), current.title, current.updated?.toLocaleString()].filter(Boolean).join(" · ")}
        className={styles.trigger}
        popupClassName={`${tokens.tokens} ${styles.menu} custom-scrollbar`}
        items={options.map(({ id, title, updated }) => ({
          id,
          label: title,
          trailing: updated && <SessionTime date={updated} />,
          icon: id === session ? <Check size={16} strokeWidth={1.8} /> : <span />,
          onSelect: () => {
            if (id === session) return;
            setIds([]);
            setRows(undefined);
            setSession(id);
          },
        }))}
      />
      {session &&
        (rows?.length ? (
          <SortableDataTable
            key={session}
            rows={rows}
            columns={columns}
            rowKey="id"
            caption={t("feedback.choose")}
            defaultSort={{ key: "number", direction: "desc" }}
            selectedKeys={ids}
            maxSelection={maxTurns}
            onSelectionChange={setIds}
            rowLabel={(row) => t("feedback.round", { n: row.number })}
            selectAllLabel={t("feedback.all")}
            clearLabel={t("feedback.deselect")}
          />
        ) : (
          <p className="py-5 text-center text-sm text-text-secondary">
            {t(rows === undefined ? "feedback.loading" : "feedback.noTurns")}
          </p>
        ))}
      <div className="flex items-center justify-end gap-2">
        {session && (
          <span role="status" className="mr-auto text-xs text-text-secondary">
            {t("feedback.selected", { n: selected.length })}
          </span>
        )}
        <Button variant="ghost" onClick={cancel}>
          {t("feedback.cancel")}
        </Button>
        <Button
          data-feedback-apply
          disabled={!!session && (!selected.length || selected.length > maxTurns)}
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
  const [tooLarge, setTooLarge] = useState(false);
  const [approved, setApproved] = useState(false);
  const [show, setShow] = useState(false);
  const [transfer, setTransfer] = useState<Transfer | null>(null);
  const [background, setBackground] = useState(false);
  const busy = !!transfer;
  const panel = useRef<HTMLDivElement>(null);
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
    setTooLarge(false);
  };
  useEffect(() => {
    let active = true;
    resetAuthorization();
    setPicker(false);
    setPreviewing(false);
    if (request !== opened.current) setReceipt("");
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
      .catch((failure) => {
        if (active) {
          setTooLarge(String(failure).includes("diagnostic_too_large"));
          setReport(null);
        }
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
    for (const file of files) void prepareScreenshot(file);
    change({ images });
  }
  async function upload(url: string) {
    try {
      const log = approved && report ? report : undefined;
      const last = lastAttempt.current;
      const [bytes, images] = await Promise.all([
        log && crypto.subtle.digest("SHA-256", new TextEncoder().encode(log)),
        Promise.all(draft.images.map(prepareScreenshot)),
      ]);
      const signature = revision.current + ":" + (bytes ? Array.from(new Uint8Array(bytes)).join(",") : "");
      const id = last?.signature === signature ? last.id : crypto.randomUUID();
      lastAttempt.current = { id, signature };
      return await submitFeedback(url, feedbackBody(id, { ...draft, images }, log));
    } catch {
      return { error: "prepare" };
    }
  }
  function submit() {
    if (locked.current || !destination || !draft.text.trim() || !panel.current) return;
    locked.current = true;
    setError("");
    setTransfer({
      panel: panel.current,
      pending: upload(destination),
      release: () => setBackground(true),
      finish(result) {
        if (result.id) {
          lastAttempt.current = null;
          change(emptyDraft);
          resetAuthorization();
          setScope({ session: "", turns: [] });
          if (result.copied) {
            close();
            message.success(t(simulation ? "feedback.simulated" : "feedback.delivered"));
          } else setReceipt(result.id);
        } else {
          message.error(t(`feedback.errors.${result.error ?? "network"}`));
        }
        locked.current = false;
        setBackground(false);
        setTransfer(null);
      },
    });
  }
  const label = sessions.find((s) => s.id === scope.session)?.title || t("feedback.current");
  return (
    <Dialog
      open={!!request && !background}
      onOpenChange={(open) => {
        if (!open && !locked.current) close();
      }}
    >
      <DialogContent
        ref={panel}
        aria-busy={busy}
        closeOnEscape={!previewing}
        data-feedback-dialog
        className={`${picker ? "max-w-[660px]" : "max-w-[600px]"} gap-4 rounded-[24px] border border-border-theme bg-elevated-bg p-6 text-text-base shadow-2xl`}
        aria-label={t("feedback.title")}
      >
        <header className="flex items-center justify-between">
          <DialogTitle className="text-xl font-bold leading-8">
            {t(picker ? "feedback.choose" : "feedback.title")}
          </DialogTitle>
          <Button
            aria-label={t("feedback.close")}
            variant="ghost"
            size="icon"
            disabled={busy}
            onClick={close}
          >
            <X size={16} strokeWidth={1.8} />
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
            className={`${styles.scroll} min-h-0 overflow-y-auto`}
            onSubmit={(e) => {
              e.preventDefault();
              submit();
            }}
            onPaste={(e) => {
              if (!busy && e.clipboardData.files.length) {
                e.preventDefault();
                add(e.clipboardData.files);
              }
            }}
          >
            <fieldset disabled={busy} className="flex min-w-0 flex-col gap-4">
              <div className="flex max-w-full flex-wrap gap-0.5 self-start rounded-[14px] bg-hover-bg p-1">
                {kinds.map(kind => (
                  <Button
                    key={kind}
                    data-kind={kind}
                    variant="outline"
                    aria-pressed={draft.kind === kind}
                    className="h-[30px] min-w-0 rounded-[10px] border-0 bg-transparent px-3.5 text-[13px] shadow-none aria-pressed:bg-elevated-bg aria-pressed:shadow-sm"
                    onClick={() => {
                      if (kind !== draft.kind) {
                        resetAuthorization();
                        change({ kind });
                      }
                    }}
                  >
                    {t(`feedback.${kind}`)}
                  </Button>
                ))}
              </div>
              <div className={`rounded-[24px] border border-border-theme bg-bg-base focus-within:border-text-secondary`}>
                <textarea
                  className="block min-h-[124px] w-full resize-y bg-transparent px-4 py-4 text-sm outline-none"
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
                    <ImagePlus size={16} strokeWidth={1.8} />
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
                <div className={`space-y-2 text-sm`}>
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
                  <div className="break-words text-xs leading-5 text-text-secondary">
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
                            <Checkbox
                              data-feedback-consent
                              checked={approved}
                              onCheckedChange={(checked) => {
                                setApproved(checked === true);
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
                        {show && (
                          <DiagnosticPreview report={report} />
                        )}
                      </>
                    ) : (
                      <span className="text-xs text-text-secondary">
                        {t(tooLarge ? "feedback.errors.reportSize" : report === null ? "feedback.errors.unavailable" : "feedback.loading")}
                      </span>
                    ))}
                </div>
              )}
              {(error || !destination) && (
                <p role="alert" className={error ? "text-sm text-red-600" : "flex items-center gap-2.5 text-[13px] leading-[18px] text-text-secondary"}>
                  {!error && <Info size={16} strokeWidth={1.8} aria-hidden="true" />}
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
                <Button variant="secondary" onClick={close}>
                  {t("feedback.cancel")}
                </Button>
                <Button
                  type="submit"
                  disabled={!draft.text.trim() || !destination || busy}
                  data-feedback-submit
                >
                  {busy && <LoaderCircle size={16} className="animate-spin" />}
                  {t(busy ? "feedback.sending" : simulation ? "feedback.testSend" : "feedback.send")}
                </Button>
              </div>
            </fieldset>
          </form>
        )}
      </DialogContent>
      {transfer && <TransferChannel transfer={transfer} />}
    </Dialog>
  );
}
