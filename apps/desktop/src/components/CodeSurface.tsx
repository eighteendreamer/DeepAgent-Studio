import type { ReactNode } from "react";

export function CodeSurface({ language, children }: { language: string; children: ReactNode }) {
  return <div className="markdown-code-surface relative mb-4 mt-2 overflow-hidden rounded-lg border border-border-theme bg-hover-bg">
    <div className="flex items-center justify-between border-b border-border-theme px-4 py-1.5 text-xs text-text-secondary">
      <span className="font-mono lowercase">{language || "text"}</span>
    </div>
    <div className="overflow-x-auto p-4 pt-2 text-[13px]">{children}</div>
  </div>;
}
