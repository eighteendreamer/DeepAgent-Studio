import { Construction } from "lucide-react";

export function WorkspacePlaceholder({ title, showTitle = true }: { title: string; showTitle?: boolean }) {
  return <section className="flex h-full min-h-0 w-full flex-col bg-bg-base text-text-base" aria-label={title}>
    {showTitle && <header className="border-b border-border-theme px-6 py-4"><h1 className="text-lg font-semibold">{title}</h1></header>}
    <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6">
      <Construction className="size-8 text-text-secondary" aria-hidden="true" />
      <p className="text-sm text-text-secondary">功能建设中</p>
    </div>
  </section>;
}
