"use client";

// Adapted from https://uiarc.dev/r/breadcrumb.json (MIT; see ./LICENSE).
// Local integration: existing Framer Motion and menus, local-state navigation,
// and a collapsed middle path that keeps every ancestor reachable.
import type { MouseEvent } from "react";
import { ChevronRight, Ellipsis } from "lucide-react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { Button } from "../button";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger,
} from "../dropdown-menu";
import { HoverInfo } from "../../ui/HoverInfo";
import { useTranslation } from "react-i18next";
import { motionTokens } from "./motion-tokens";
import styles from "./breadcrumb.module.css";

export interface BreadcrumbItem {
  id?: string;
  label: string;
  href?: string;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
}

export interface BreadcrumbProps {
  items: BreadcrumbItem[];
  currentId?: string;
  ariaLabel?: string;
  maxItems?: number;
}

/** New crumbs slide into place; the current file stays visible on deep paths. */
export function Breadcrumb({ items, currentId, ariaLabel = "Breadcrumb", maxItems = 4 }: BreadcrumbProps) {
  const { t } = useTranslation();
  const reduced = useReducedMotion() ?? false;
  const still = { duration: 0 };
  const path = items.map(item => item.id ?? item.label).join("/");
  const hiddenEnd = items.length > Math.max(3, maxItems) ? items.length - Math.max(3, maxItems) + 2 : 1;
  const hidden = items.slice(1, hiddenEnd);
  const visible: { item: BreadcrumbItem | null; index: number }[] = items
    .map((item, index) => ({ item: hidden.length > 0 && index === 1 ? null : item, index }))
    .filter(({ index }) => index <= 1 || index >= hiddenEnd);

  return <nav className={styles.root} aria-label={ariaLabel}>
    <ol className={styles.list}>
      <AnimatePresence mode="popLayout" initial={false}>
        {visible.map(({ item, index }) => {
          const current = currentId === undefined ? index === items.length - 1 : item?.id === currentId;
          return <motion.li key={item?.id ?? `${item?.label ?? "ellipsis"}-${index}`}
            layout={reduced ? false : "position"} layoutDependency={path}
            initial={reduced ? false : { opacity: 0, x: -8, filter: `blur(${motionTokens.blur.subtle}px)` }}
            animate={{ opacity: 1, x: 0, filter: "blur(0px)" }}
            exit={reduced ? { opacity: 0, transition: still } : { opacity: 0, x: -4, transition: { duration: motionTokens.duration.instant } }}
            transition={reduced ? still : { duration: motionTokens.duration.standard, ease: [...motionTokens.ease.enter], layout: motionTokens.spring.smooth }}>
            {index > 0 && <ChevronRight size={14} aria-hidden="true" />}
            {!item ? <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon" className="h-7 w-7" aria-label={t("common.showParentDirectory")}>
                  <Ellipsis size={15} />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start" className="max-w-80">
                {hidden.map((ancestor, ancestorIndex) => <DropdownMenuItem
                  key={ancestor.id ?? ancestorIndex} asChild={!!ancestor.href}
                  onClick={ancestor.href ? undefined : ancestor.onClick}>
                  {ancestor.href ? <a href={ancestor.href} onClick={ancestor.onClick}>{ancestor.label}</a>
                    : <span className="truncate">{ancestor.label}</span>}
                </DropdownMenuItem>)}
              </DropdownMenuContent>
            </DropdownMenu> : <HoverInfo content={item.label}>
              {!current && item.href ? <a href={item.href} data-label={item.label} onClick={item.onClick}>
                <span className={styles.label}>{item.label}</span>
              </a> : !current && item.onClick ? <button type="button" data-label={item.label} onClick={item.onClick}>
                <span className={styles.label}>{item.label}</span>
              </button> : <span aria-current={current ? "page" : undefined} data-label={item.label}>
                <span className={styles.label}>{item.label}</span>
              </span>}
            </HoverInfo>}
          </motion.li>;
        })}
      </AnimatePresence>
    </ol>
  </nav>;
}
