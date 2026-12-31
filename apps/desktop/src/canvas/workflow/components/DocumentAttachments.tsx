import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { FileText, Plus, X } from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent, DialogHeader, DialogTitle } from "../../../components/shadcn/dialog";
import { PreviewBody } from "../../../components/plugins/FilePreviewPlugin";
import { importCanvasMediaFile } from "../utils/canvasMedia";
import { CANVAS_BUTTON_CLASS } from "./CanvasFields";

interface DocumentAttachment { reference: string; name: string }
const ACCEPT = ".txt,.md,.csv,.docx,.xlsx,.pptx,.pdf";
const MAX_BYTES = 10 * 1024 * 1024;

function isAttachment(value: unknown): value is DocumentAttachment {
  return value !== null && typeof value === "object"
    && typeof (value as DocumentAttachment).reference === "string"
    && typeof (value as DocumentAttachment).name === "string";
}

function originalBlob(dataUrl: string, invalidMessage: string, tooLargeMessage: string): Blob {
  const match = /^data:([^;,]*);base64,([A-Za-z0-9+/=]*)$/.exec(dataUrl);
  if (!match) throw new Error(invalidMessage);
  const decoded = atob(match[2]);
  if (decoded.length > MAX_BYTES) throw new Error(tooLargeMessage);
  return new Blob([Uint8Array.from(decoded, char => char.charCodeAt(0))], { type: match[1] });
}

/** Only artifact references enter the graph; previews are transient original bytes. */
export function DocumentAttachments({ nodeId, value, onChange }: {
  nodeId: string; value: unknown; onChange: (value: unknown[]) => void;
}) {
  const { t } = useTranslation();
  const entries: unknown[] = Array.isArray(value) ? value : [];
  const latest = useRef({ value, onChange });
  latest.current = { value, onChange };
  const alive = useRef(true);
  const importing = useRef(false);
  const previewVersion = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<{ name: string; blob?: Blob; error?: string } | null>(null);
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; previewVersion.current += 1; };
  }, []);

  async function upload(files: File[]) {
    if (!files.length || importing.current) return;
    setError("");
    if (!entries.every(isAttachment)) { setError(t("canvas.documents.invalidReference")); return; }
    if (entries.length + files.length > 5) { setError(t("canvas.documents.maxFiles")); return; }
    for (const file of files) {
      if (!/\.(txt|md|csv|docx|xlsx|pptx|pdf)$/i.test(file.name)) { setError(t("canvas.documents.unsupportedFormat", { name: file.name })); return; }
      if (file.size <= 0 || file.size > MAX_BYTES) { setError(t("canvas.documents.invalidSize", { name: file.name })); return; }
    }
    importing.current = true; setBusy(true);
    const snapshot = value;
    try {
      const added: DocumentAttachment[] = [];
      for (const file of files) {
        if (!alive.current || latest.current.value !== snapshot) return;
        const reference = await importCanvasMediaFile("document", file);
        added.push({ reference, name: file.name });
      }
      if (alive.current && latest.current.value === snapshot) latest.current.onChange([...entries, ...added]);
    } catch {
      if (alive.current) setError(t("canvas.documents.uploadFailed"));
    } finally {
      importing.current = false;
      if (alive.current) setBusy(false);
    }
  }

  async function openPreview(document: DocumentAttachment) {
    const version = ++previewVersion.current;
    setPreview({ name: document.name });
    try {
      // Same current default canvas namespace as start_workflow; not a host path.
      const data = await invoke<string>("canvas_document_preview", { reference: document.reference, workspaceId: null });
      const blob = originalBlob(data, t("canvas.documents.previewInvalid"), t("canvas.documents.previewTooLarge"));
      if (alive.current && previewVersion.current === version) setPreview({ name: document.name, blob });
    } catch {
      if (alive.current && previewVersion.current === version) setPreview({ name: document.name, error: t("canvas.documents.previewFailed") });
    }
  }

  return <div className="wf-documents flex min-w-0 flex-col gap-1.5">
    <input ref={input} id={`${nodeId}-documents`} type="file" className="hidden" multiple accept={ACCEPT}
      aria-label={t("canvas.documents.select")} disabled={busy} onChange={async event => {
        const files = Array.from(event.currentTarget.files ?? []);
        event.currentTarget.value = "";
        await upload(files);
      }} />
    {entries.map((document, index) => !isAttachment(document)
      ? <div key={`invalid:${index}`} className="flex items-center gap-2">
        <p role="alert" className="flex-1 text-[11px] text-red-300">{t("canvas.documents.invalidReferenceShort")}</p>
        <Button variant="ghost" size="icon" className={`${CANVAS_BUTTON_CLASS} !size-7 !rounded-lg !p-0`} disabled={busy}
          aria-label={t("canvas.documents.removeInvalid", { index: index + 1 })} onClick={() => onChange(entries.filter((_, i) => i !== index))}><X className="h-4 w-4" /></Button>
      </div>
      : <div key={`${document.reference}:${index}`} className="flex min-w-0 items-center gap-1 rounded-md border border-white/10 px-1.5">
      <FileText aria-hidden="true" className="h-4 w-4 shrink-0 text-white/40" />
      <Button variant="ghost" size="sm" className={`${CANVAS_BUTTON_CLASS} min-w-0 flex-1 justify-start !px-1`}
        aria-label={t("canvas.documents.preview", { name: document.name })} onClick={() => openPreview(document)}><span className="truncate">{document.name}</span></Button>
      <Button variant="ghost" size="icon" className={`${CANVAS_BUTTON_CLASS} !size-7 !rounded-lg !p-0`} disabled={busy}
        aria-label={t("canvas.documents.remove", { name: document.name })} onClick={() => onChange(entries.filter((_, i) => i !== index))}><X className="h-4 w-4" /></Button>
    </div>)}
    <Button variant="ghost" size="sm" className={`${CANVAS_BUTTON_CLASS} wf-add-document self-start !h-8 !rounded-[10px] !px-2.5 !text-[13px]`} disabled={busy || entries.length >= 5}
      onClick={() => input.current?.click()}><Plus className="h-4 w-4" />{busy ? t("canvas.documents.uploading") : t("canvas.documents.add", { count: entries.length })}</Button>
    {error && <p role="alert" className="text-[11px] text-red-300">{error}</p>}
    <Dialog open={preview !== null} onOpenChange={open => { if (!open) { previewVersion.current += 1; setPreview(null); } }}>
      <DialogContent className="flex h-[80vh] w-[min(1000px,90vw)] max-w-none flex-col overflow-hidden p-0" zIndexClass="z-[200]" aria-label={t("canvas.documents.originalPreview")}>
        <DialogHeader className="flex flex-row items-center justify-between px-4 py-3">
          <DialogTitle className="truncate text-sm">{preview?.name ?? t("canvas.documents.previewTitle")}</DialogTitle><DialogCloseIcon aria-label={t("canvas.documents.closePreview")}><X className="h-4 w-4" /></DialogCloseIcon>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-hidden bg-white">
          {preview?.blob ? <PreviewBody fileBlob={preview.blob} fileName={preview.name} />
            : <p role={preview?.error ? "alert" : "status"} className="p-4 text-sm text-gray-600">{preview?.error ?? t("canvas.documents.reading")}</p>}
        </div>
      </DialogContent>
    </Dialog>
  </div>;
}
