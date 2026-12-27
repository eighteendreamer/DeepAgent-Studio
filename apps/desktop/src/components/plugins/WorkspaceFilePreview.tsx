import { Table2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { PreviewResult } from "../../types";
import { MarkdownText } from "../MarkdownText";
import { SyntaxHighlightedCode } from "../SyntaxHighlightedCode";
import styles from "./WorkspaceFilePreview.module.css";
import { HtmlFilePreview } from "./HtmlFilePreview";

function parseDelimited(text: string, sep: string): string[][] {
  return text.split(/\r?\n/).filter(line => line.length > 0).slice(0, 200).map(line => line.split(sep));
}

function CodeFilePreview({ text, language, showLineNumbers }: {
  text: string; language: string; showLineNumbers: boolean;
}) {
  return <div className={styles.code} data-file-code>
    <SyntaxHighlightedCode language={language} content={text} showLineNumbers={showLineNumbers} />
  </div>;
}

export function WorkspaceFilePreview({
  preview,
  imageUrl,
  pdfPages,
  enhancedViewEnabled,
}: {
  preview: PreviewResult;
  imageUrl: string | null;
  pdfPages: string[] | null;
  enhancedViewEnabled: boolean;
}) {
  const { t } = useTranslation();
  const { kind, ext } = preview.metadata;
  if (/^html?$/i.test(ext) && preview.text != null && enhancedViewEnabled) {
    return <HtmlFilePreview html={preview.text} fileName={preview.metadata.name} />;
  }

  if (kind === "image") {
    if (!imageUrl) {
      return <div className="px-6 py-5 text-[13px] text-text-secondary">{t("plugins.filePreview.imageUnavailable")}</div>;
    }
    return (
      <div className="flex h-full items-center justify-center px-8 py-8">
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={imageUrl} alt={preview.metadata.name} className="max-h-full max-w-full object-contain" />
      </div>
    );
  }

  if (kind === "xlsx") {
    const sheets = preview.sheets ?? [];
    if (sheets.length === 0) {
      return <div className="px-6 py-5 text-[13px] text-text-secondary">{t("plugins.filePreview.noSheets")}</div>;
    }
    return (
      <div className="space-y-6 px-6 py-5">
        {sheets.map((sheet) => (
          <div key={sheet.name}>
            <div className="mb-2 flex items-center text-[13px] font-semibold text-text-base">
              <Table2 className="mr-2 h-4 w-4 text-text-secondary" aria-hidden="true" />
              {sheet.name}
              {sheet.truncated ? (
                <span className="ml-2 text-[11px] font-normal text-text-secondary">
                  {t("plugins.filePreview.truncatedRows")}
                </span>
              ) : null}
            </div>
            <div className="overflow-auto rounded-lg border border-border-theme">
              <table className="border-collapse text-[12px]">
                <tbody>
                  {sheet.rows.map((row, rowIndex) => (
                    <tr key={`${sheet.name}-${rowIndex}`} className={rowIndex === 0 ? "bg-hover-bg font-medium" : ""}>
                      {row.map((cell, cellIndex) => (
                        <td
                          key={`${sheet.name}-${rowIndex}-${cellIndex}`}
                          className="whitespace-nowrap border border-border-theme px-2 py-1"
                        >
                          {cell}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        ))}
      </div>
    );
  }

  if (kind === "csv") {
    const rows = parseDelimited(preview.text ?? "", ext === "tsv" ? "\t" : ",");
    return (
      <div className="overflow-auto px-6 py-5">
        <table className="border-collapse text-[12px]">
          <tbody>
            {rows.map((row, rowIndex) => (
              <tr key={rowIndex} className={rowIndex === 0 ? "bg-hover-bg font-medium" : ""}>
                {row.map((cell, cellIndex) => (
                  <td key={`${rowIndex}-${cellIndex}`} className="whitespace-nowrap border border-border-theme px-2 py-1">
                    {cell}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  if (kind === "pdf" && pdfPages && pdfPages.length > 0) {
    return (
      <div className="space-y-4 px-6 py-5">
        {pdfPages.map((src, index) => (
          // eslint-disable-next-line @next/next/no-img-element
          <img key={index} src={src} alt={`page ${index + 1}`} className="max-w-full rounded border border-border-theme" />
        ))}
      </div>
    );
  }

  if (preview.text != null) {
    return (
      <>
        {preview.truncated ? (
          <div className="px-8 pt-4 text-[11px] text-amber-600">{t("plugins.filePreview.truncated")}</div>
        ) : null}
        {ext === "md" || ext === "markdown" ? (
          enhancedViewEnabled ? (
            <div className={styles.markdown}>
              <MarkdownText text={preview.text} className="max-w-none text-[14px] leading-5" />
            </div>
          ) : (
            <CodeFilePreview text={preview.text} language="markdown" showLineNumbers={false} />
          )
        ) : (
          <CodeFilePreview text={preview.text} language={ext} showLineNumbers={enhancedViewEnabled} />
        )}
      </>
    );
  }

  return (
    <div className="px-6 py-5 text-[13px] text-text-secondary">
      {preview.message ?? t("plugins.filePreview.unsupported")}
    </div>
  );
}
