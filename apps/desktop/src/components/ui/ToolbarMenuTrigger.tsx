import type { ButtonHTMLAttributes, ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import { cn } from "../shadcn/utils";
import { HoverInfo } from "./HoverInfo";
import { MOTION } from "./motion";
import { Button } from "../shadcn/button";

/**
 * Composer 底栏工具触发器 —— 项目 / 环境 / Git 同级入口。
 * 统一图标和两侧留白，长名称截断，保证三项对齐一致。
 */
export function ToolbarMenuTrigger({
  open = false,
  icon,
  label,
  trailing,
  title,
  className,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  open?: boolean;
  icon: ReactNode;
  label: ReactNode;
  trailing?: ReactNode;
}) {
  return (
    <HoverInfo content={title}><Button variant="ghost"
      type="button"
      aria-expanded={open}
      data-toolbar-menu-trigger=""
      className={cn(
        "inline-flex h-8 max-w-[200px] rounded-[10px] shrink-0 items-center gap-1.5 px-2 py-0 text-[13px] font-normal text-text-secondary shadow-none",
        MOTION.fast,
        "hover:text-text-base",
        open && "bg-hover-bg text-text-base",
        className,
      )}
      {...rest}
    >
      <span className="flex size-4 shrink-0 items-center justify-center text-text-secondary [&>svg]:size-4 [&>svg]:stroke-[1.8]">
        {icon}
      </span>
      <span className="min-w-0 truncate">{label}</span>
      {trailing}
      <ChevronDown size={14} strokeWidth={1.8} aria-hidden="true" className="shrink-0 text-text-secondary opacity-70" />
    </Button></HoverInfo>
  );
}
