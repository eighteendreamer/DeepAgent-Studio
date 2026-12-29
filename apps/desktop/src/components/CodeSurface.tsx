import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CodeBlockCopyButton } from "./shadcn/code-block";

export function CodeSurface({ language, content, children }: { language: string; content: string; children: ReactNode }) {
  const { t } = useTranslation();
  return <div className="markdown-code-surface relative mb-4 mt-2 overflow-hidden rounded-lg border border-border-theme bg-hover-bg">
    <div className="flex items-center justify-between gap-2 border-b border-border-theme pl-4 pr-3 py-0.5 text-xs text-text-secondary">
      <span className="truncate font-mono lowercase">{language || "text"}</span>
      <CodeBlockCopyButton value={content} aria-label={t("composer.copyCode")} disabled={!content} />
    </div>
    <div className="overflow-x-auto p-4 pt-2 text-[13px]">{children}</div>
  </div>;
}
