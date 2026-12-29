// Adapted from https://uiarc.dev/r/dropdown-menu.json (MIT). Uses existing Radix runtime.
"use client";

import { Fragment, useRef, useState, type ReactNode } from "react";
import { DropdownMenu as DropdownPrimitive } from "radix-ui";
import { HoverInfo } from "../../ui/HoverInfo";
import { SpringSurface } from "../../ui/SpringSurface";
import { ChevronDown } from "lucide-react";
import styles from "./dropdown-menu.module.css";

export interface DropdownItem { id?: string; label: string; trailing?: ReactNode; onSelect?: () => void; disabled?: boolean; icon?: ReactNode; destructive?: boolean; separatorBefore?: boolean; children?: DropdownItem[]; }
export interface DropdownMenuProps {
  label: string;
  trailing?: ReactNode;
  items: DropdownItem[];
  icon?: ReactNode;
  ariaLabel?: string;
  className?: string;
  popupClassName?: string;
  side?: "top" | "bottom";
  disabled?: boolean;
  liquid?: boolean;
  align?: "start" | "end";
}

export function DropdownMenu({ label, trailing, items, icon, ariaLabel, className, popupClassName, side = "bottom", disabled, align = "start", liquid }: DropdownMenuProps) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [present, setPresent] = useState(false);
  const rows = items.map(item => item.children ? (
        <DropdownPrimitive.Sub key={item.label}>
          <DropdownPrimitive.SubTrigger className={styles.item} disabled={item.disabled}>
            {item.icon}{item.label}<ChevronDown size={16} strokeWidth={1.8} className="ml-auto -rotate-90" />
          </DropdownPrimitive.SubTrigger>
          <DropdownPrimitive.Portal>
            <DropdownPrimitive.SubContent asChild className={["ui-overlay", styles.menu, popupClassName].filter(Boolean).join(" ")} sideOffset={4} collisionPadding={10}>
              <SpringSurface reveal="menu">
                {item.children.map(child => <DropdownPrimitive.Item key={child.label} className={styles.item}
                  disabled={child.disabled} onSelect={child.onSelect}>{child.icon}{child.label}</DropdownPrimitive.Item>)}
              </SpringSurface>
            </DropdownPrimitive.SubContent>
          </DropdownPrimitive.Portal>
        </DropdownPrimitive.Sub>
      ) : <Fragment key={item.id ?? item.label}>{item.separatorBefore && <DropdownPrimitive.Separator className={styles.separator}/>}<DropdownPrimitive.Item className={[styles.item, item.destructive ? styles.destructive : ""].filter(Boolean).join(" ")} data-tone={item.destructive ? "danger" : undefined} disabled={item.disabled} onSelect={item.onSelect}>{item.icon && <span className={styles.icon} aria-hidden="true">{item.icon}</span>}{item.id !== undefined ? <HoverInfo content={item.label}><span className="truncate">{item.label}</span></HoverInfo> : item.label}{item.trailing}</DropdownPrimitive.Item></Fragment>);
  return <DropdownPrimitive.Root modal={false} onOpenChange={open => { if (liquid && open) setPresent(true); }}>
    <DropdownPrimitive.Trigger ref={trigger} className={[styles.trigger, className].filter(Boolean).join(" ")} type="button" aria-label={ariaLabel} disabled={disabled}>{icon && <span className={styles.triggerIcon} aria-hidden="true">{icon}</span>}{label && <><span className={styles.labelText}>{label}</span>{trailing}<ChevronDown className={styles.chevron} size={16} strokeWidth={1.8} aria-hidden="true"/></>}</DropdownPrimitive.Trigger>
    <DropdownPrimitive.Portal forceMount={present || undefined}><DropdownPrimitive.Content asChild={liquid}
      className={["ui-overlay", styles.menu, popupClassName].filter(Boolean).join(" ")} side={side} sideOffset={8} align={align} collisionPadding={12} loop>
      {liquid ? <SpringSurface reveal="liquid" anchor={trigger} onMotionExit={() => setPresent(false)}>{rows}</SpringSurface> : rows}
    </DropdownPrimitive.Content></DropdownPrimitive.Portal>
  </DropdownPrimitive.Root>;
}

export default DropdownMenu;
