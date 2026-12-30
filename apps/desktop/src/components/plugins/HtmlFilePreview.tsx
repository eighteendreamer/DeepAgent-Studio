import { useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/button";
import { SyntaxHighlightedCode } from "../SyntaxHighlightedCode";

// Generated documents are separate-origin content, never part of the app DOM.
// Inline scripts support self-contained animations; external subresources are denied.
const PREVIEW_POLICY = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'";

export function HtmlFilePreview({ html, fileName, controlsTarget }: {
  html: string; fileName: string; controlsTarget?: HTMLElement | null;
}) {
  const [source, setSource] = useState(false);
  const { t } = useTranslation();
  const controls = <div className="flex shrink-0 gap-1" data-html-preview-controls>
    <Button variant="ghost" size="sm" aria-pressed={!source} onClick={() => setSource(false)}>{t("filePreview.preview")}</Button>
    <Button variant="ghost" size="sm" aria-pressed={source} onClick={() => setSource(true)}>{t("filePreview.source")}</Button>
  </div>;
  return <div className="flex h-full min-h-0 flex-col" data-html-preview>
    {controlsTarget ? createPortal(controls, controlsTarget) :
      <div className="shrink-0 border-b border-border-theme px-3 py-1">{controls}</div>}
    {source ? <div className="min-h-0 flex-1 overflow-auto p-4">
      <SyntaxHighlightedCode language="html" content={html} showLineNumbers />
    </div> : <iframe title={fileName} sandbox="allow-scripts" referrerPolicy="no-referrer"
      className="min-h-0 w-full flex-1 border-0 bg-white"
      srcDoc={`<!doctype html><meta http-equiv="Content-Security-Policy" content="${PREVIEW_POLICY}">${html}`} />}
  </div>;
}
