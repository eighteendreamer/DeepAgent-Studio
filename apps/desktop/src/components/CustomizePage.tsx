import type { ReactNode } from "react";
import { Search } from "lucide-react";
import { Button } from "./shadcn/button";
import { Input } from "./shadcn/input";
import styles from "./CustomizePage.module.css";

export const toolbarIconBtn =
  "h-8 w-8 shrink-0 rounded-xl bg-transparent text-text-secondary hover:bg-ui-tint-strong hover:text-text-base";

export function CustomizePage<T extends string>({
  title, tabs, active, onSelect, search, onSearch, placeholder, actions, children, className = "",
}: {
  title: string;
  tabs: readonly { id: T; label: string }[];
  active: T;
  onSelect: (id: T) => void;
  search: string;
  onSearch: (value: string) => void;
  placeholder: string;
  actions: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={`${styles.page} custom-scrollbar ${className}`} data-customize-page>
      <div className={styles.content}>
        <h1 className="mb-[22px] text-[26px] font-bold leading-[37px] text-text-base">{title}</h1>
        <div className={styles.toolbar}>
          <div role="group" aria-label={title} data-app-surface="card"
            className="flex max-w-full flex-wrap items-center gap-0.5 rounded-[14px] bg-ui-tint-strong p-1">
            {tabs.map(({ id, label }) => (
              <Button key={id} variant="ghost" size="sm" aria-pressed={active === id}
                onClick={() => onSelect(id)}
                className="h-[30px] rounded-[10px] px-3.5 text-[13px] text-text-secondary transition-[background-color,box-shadow,color] hover:text-text-base aria-pressed:bg-elevated-bg aria-pressed:text-text-base aria-pressed:shadow-sm">
                {label}
              </Button>
            ))}
          </div>
          <div className={styles.actions}>
            <div data-app-surface="card" className="flex h-9 min-w-0 flex-1 items-center rounded-xl bg-hover-bg focus-within:bg-ui-tint-strong">
              <Search className="ml-3 size-4 shrink-0 text-text-secondary" aria-hidden="true" />
              <Input type="search" value={search} onChange={event => onSearch(event.target.value)}
                aria-label={placeholder} placeholder={placeholder}
                className="h-full min-w-0 flex-1 border-0 bg-transparent pl-2 pr-3 text-[13px] shadow-none" />
            </div>
            {actions}
          </div>
        </div>
        {children}
      </div>
    </div>
  );
}

export function CustomizeHeading({ children }: { children: ReactNode }) {
  return <h2 className="mb-2.5 text-[15px] font-bold leading-[22px] text-text-base">{children}</h2>;
}

export function CustomizeItem({ icon, name, badge, description }: {
  icon: ReactNode; name: string; badge: ReactNode; description: string;
}) {
  return <>
    {icon}
    <span className="min-w-0 flex-1">
      <span className={styles.itemHeading}>
        <span className="truncate text-sm font-semibold text-text-base">{name}</span>
        <span className="shrink-0 rounded-full border border-border-theme px-1.5 py-0.5 text-[11px] leading-4 text-text-secondary">{badge}</span>
      </span>
      <span className="mt-[5px] block truncate text-[13px] leading-[18px] text-text-secondary">{description}</span>
    </span>
  </>;
}
