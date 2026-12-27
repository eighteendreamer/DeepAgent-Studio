import { Blocks, Construction } from "lucide-react";

export function WorkspacePlaceholder({ title, showTitle = true, variant = "default" }: {
  title: string;
  showTitle?: boolean;
  variant?: "default" | "utilities";
}) {
  const Icon = variant === "utilities" ? Blocks : Construction;
  return <section className="flex h-full min-h-0 w-full flex-col bg-bg-base text-text-base" aria-label={title}>
    {showTitle && <header className="border-b border-border-theme px-6 py-4"><h1 className="text-lg font-semibold">{title}</h1></header>}
    <div className="flex flex-1 flex-col items-center justify-center gap-4 p-6">
      <Icon className="size-8 text-text-secondary" strokeWidth={1.8} aria-hidden="true" />
      <p className={variant === "default" ? "text-[15px] font-medium leading-[22px] text-text-secondary" : "text-[13px] leading-[18px] text-text-secondary"}>功能建设中</p>
    </div>
  </section>;
}
