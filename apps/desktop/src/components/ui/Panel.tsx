import { forwardRef, type HTMLAttributes } from "react";
import { cn } from "../shadcn/utils";
import { FLOATING_MENU } from "./motion";

/**
 * 浮层容器，浅色投影统一由 menuSurface.css 控制。
 * menu=true 时附加统一的弹出动效；模态框等传 menu={false}。
 */
export const Panel = forwardRef<HTMLDivElement, HTMLAttributes<HTMLDivElement> & { menu?: boolean }>(
  function Panel({ className, menu = true, ...rest }, ref) {
    return (
      <div
        ref={ref}
        data-app-surface="popover"
        className={cn(
          "ui-overlay rounded-2xl bg-elevated-bg shadow-[0_6px_24px_rgba(0,0,0,0.10)]",
          menu && FLOATING_MENU.panel,
          className,
        )}
        {...rest}
      />
    );
  },
);
