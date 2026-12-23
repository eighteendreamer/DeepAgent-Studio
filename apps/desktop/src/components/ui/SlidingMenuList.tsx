import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../shadcn/utils";
import { MENU_LIST } from "./motion";
import { useSlidingIndicator, SlidingPill } from "./SlidingPill";

/** 浮层菜单行统一 data 属性，配合 SlidingMenuList 使用 */
export const MENU_ITEM_ATTR = "data-menu-item";

type Props = HTMLAttributes<HTMLDivElement> & {
  activeId: string;
  pillClassName?: string;
  children: ReactNode;
};

/**
 * 选中项由 activeId 决定，悬停和键盘焦点只预览。
 * 行元素须带 `data-menu-item={id}` 与 `relative z-[1]`。
 */
export function SlidingMenuList({
  activeId,
  pillClassName,
  className,
  children,
  ...rest
}: Props) {
  const { containerRef, containerProps, indicatorStyle } = useSlidingIndicator({
    followFocus: true,
    hoverSelector: `[${MENU_ITEM_ATTR}]`,
    activeSelector: `[${MENU_ITEM_ATTR}="${CSS.escape(activeId)}"]`,
  });

  return (
    <div ref={containerRef} {...containerProps} className={cn("relative w-full overflow-hidden", className)} {...rest}>
      {children}
      <SlidingPill
        className={cn("rounded-lg", MENU_LIST.pillInset, pillClassName)}
        style={indicatorStyle}
      />
    </div>
  );
}
