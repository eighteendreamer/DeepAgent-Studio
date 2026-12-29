import type { ReactNode, RefObject } from "react";
import { ToolbarMenuTrigger } from "./ToolbarMenuTrigger";
import { MorphingMenuShell } from "./MorphingMenuShell";

type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  layoutId: string;
  icon: ReactNode;
  label: ReactNode;
  trailing?: ReactNode;
  title?: string;
  panelClassName?: string;
  panelPlacement?: "above" | "below";
  panelAlign?: "left" | "right";
  horizontalBoundaryRef?: RefObject<HTMLElement | null>;
  zIndex?: number;
  staggerContent?: boolean;
  unstyled?: boolean;
  children: ReactNode;
};

/** Footer 工具栏入口 —— MorphingMenuShell + ToolbarMenuTrigger */
export function MorphingToolbarMenu({
  open,
  onOpenChange,
  layoutId,
  icon,
  label,
  trailing,
  title,
  panelClassName,
  panelPlacement,
  panelAlign = "left",
  horizontalBoundaryRef,
  zIndex = 60,
  children,
  staggerContent = true,
  unstyled = false,
}: Props) {
  const trigger = (
    <ToolbarMenuTrigger
      open={open}
      icon={icon}
      label={label}
      trailing={trailing}
      title={title}
      onClick={() => onOpenChange(!open)}
    />
  );

  return (
    <MorphingMenuShell
      liquid
      open={open}
      onOpenChange={onOpenChange}
      layoutId={layoutId}
      trigger={trigger}
      className="shrink-0"
      panelClassName={panelClassName}
      panelPlacement={panelPlacement}
      panelAlign={panelAlign}
      horizontalBoundaryRef={horizontalBoundaryRef}
      zIndex={zIndex}
      staggerContent={staggerContent}
      unstyled={unstyled}
    >
      {children}
    </MorphingMenuShell>
  );
}
