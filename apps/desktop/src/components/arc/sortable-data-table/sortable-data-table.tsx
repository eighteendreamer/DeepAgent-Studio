// Adapted from https://uiarc.dev/r/sortable-data-table.json (MIT, see ../LICENSE).
// Controlled selection, bounded ranges, localized labels and fixed columns for desktop dialogs.
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent, MouseEvent as ReactMouseEvent, ReactNode, RefObject } from "react";
import { ArrowUp } from "lucide-react";
import { animate, motion, useMotionValue, useReducedMotion, type Transition } from "framer-motion";
import { motionTokens } from "../motion-tokens";
import styles from "./sortable-data-table.module.css";

export type SortState = { key: string; direction: "asc" | "desc" };
export type DataColumn<T> = {
  key: keyof T & string;
  label: string;
  width?: number;
  render?: (row: T) => ReactNode;
};
type Props<T> = {
  rows: T[];
  columns: DataColumn<T>[];
  rowKey: keyof T;
  caption: string;
  defaultSort: SortState;
  selectedKeys: string[];
  maxSelection: number;
  onSelectionChange: (keys: string[]) => void;
  rowLabel: (row: T) => string;
  selectAllLabel: string;
  clearLabel: string;
};
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
const isEmpty = (value: unknown) => value == null || value === "";
const comparable = (value: unknown) => (value instanceof Date ? value.getTime() : value);
const blur = (px: number) => `blur(${px}px)`;
const enter: Transition = { duration: motionTokens.duration.standard, ease: [...motionTokens.ease.enter] };
const instant: Transition = { duration: motionTokens.duration.instant };
const checkPath = "M4.25 9.25 L7.25 12.25 L13.75 5.75";
const dashPath = "M4.75 9 L9 9 L13.25 9";

/** The arrow fades in where a column becomes sorted and flips on a spring when the direction changes. */
function SortGlyph({
  active,
  descending,
  reduced,
}: {
  active: boolean;
  descending: boolean;
  reduced: boolean;
}) {
  const rotate = useMotionValue(descending ? 180 : 0);
  const seen = useRef({ active, hiddenAt: -Infinity });
  useLayoutEffect(() => {
    const state = seen.current;
    if (active) {
      // Turn only while the arrow is visible; a freshly shown arrow starts pointing the right way.
      const visible = state.active || performance.now() - state.hiddenAt < 160;
      if (visible && !reduced) animate(rotate, descending ? 180 : 0, motionTokens.spring.snappy);
      else rotate.jump(descending ? 180 : 0);
    } else if (state.active) state.hiddenAt = performance.now();
    state.active = active;
  }, [active, descending, reduced, rotate]);
  const transition: Transition = reduced
    ? instant
    : active
      ? { opacity: enter, filter: enter, scale: motionTokens.spring.snappy }
      : { duration: motionTokens.duration.instant, ease: [...motionTokens.ease.standard] };
  return (
    <span className={styles.sortIcon} aria-hidden="true">
      <ArrowUp className={styles.sortHint} size={16} strokeWidth={1.75} />
      <motion.span
        className={styles.sortArrow}
        style={{ rotate }}
        initial={false}
        animate={
          active
            ? { opacity: 1, scale: 1, filter: blur(0) }
            : { opacity: 0, scale: 0.6, filter: blur(motionTokens.blur.subtle) }
        }
        transition={transition}
      >
        <ArrowUp size={16} strokeWidth={1.75} />
      </motion.span>
    </span>
  );
}

function SelectBox({
  checked,
  disabled = false,
  mixed = false,
  label,
  nav,
  reduced,
  onToggle,
  inputRef,
}: {
  checked: boolean;
  disabled?: boolean;
  mixed?: boolean;
  label: string;
  nav: "head" | "row";
  reduced: boolean;
  onToggle: (extend: boolean) => void;
  inputRef?: RefObject<HTMLInputElement | null>;
}) {
  const local = useRef<HTMLInputElement>(null);
  const ref = inputRef ?? local;
  const on = checked || mixed;
  useLayoutEffect(() => {
    if (ref.current) ref.current.indeterminate = mixed;
  }, [mixed, ref]);
  const opacity: Transition = {
    duration: on ? motionTokens.duration.instant : motionTokens.duration.fast,
    ease: [...motionTokens.ease.standard],
  };
  return (
    <label className={styles.selectHit}>
      <input
        ref={ref}
        type="checkbox"
        disabled={disabled}
        className={styles.selectInput}
        checked={checked}
        aria-label={label}
        data-nav={nav}
        onChange={(event) => onToggle((event.nativeEvent as MouseEvent).shiftKey === true)}
      />
      <span className={styles.selectBox} data-on={on || undefined} aria-hidden="true">
        <motion.span
          className={styles.selectFill}
          initial={false}
          animate={{ opacity: on ? 1 : 0, scale: on ? 1 : 0.6 }}
          transition={reduced ? { duration: 0 } : { scale: motionTokens.spring.snappy, opacity }}
        />
        <svg className={styles.selectMark} viewBox="0 0 18 18" fill="none" focusable="false">
          <motion.path
            initial={false}
            animate={{ d: mixed ? dashPath : checkPath, pathLength: on ? 1 : 0, opacity: on ? 1 : 0 }}
            transition={
              reduced
                ? { duration: 0 }
                : { d: motionTokens.spring.morph, pathLength: motionTokens.spring.snappy, opacity }
            }
            stroke="currentColor"
            strokeWidth={1.75}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </span>
    </label>
  );
}

export function SortableDataTable<T extends Record<string, unknown>>({
  rows,
  columns,
  rowKey,
  caption,
  defaultSort,
  selectedKeys,
  maxSelection,
  onSelectionChange,
  rowLabel,
  selectAllLabel,
  clearLabel,
}: Props<T>) {
  const reduced = useReducedMotion() ?? false;
  const selectAllRef = useRef<HTMLInputElement>(null);
  const anchor = useRef<string | null>(null);
  const [sort, setSort] = useState(defaultSort);
  const selection = new Set(selectedKeys);
  const sortedRows = useMemo(() => {
    return rows
      .map((row, index) => ({ row, index }))
      .sort((a, b) => {
        const left = comparable(a.row[sort.key]);
        const right = comparable(b.row[sort.key]);
        // Empty values stay at the bottom in both directions.
        if (isEmpty(left) || isEmpty(right))
          return isEmpty(left) === isEmpty(right) ? a.index - b.index : isEmpty(left) ? 1 : -1;
        const result =
          typeof left === "number" && typeof right === "number"
            ? left - right
            : collator.compare(String(left), String(right));
        return (sort.direction === "asc" ? result : -result) || a.index - b.index;
      })
      .map((entry) => entry.row);
  }, [rows, sort]);

  const keys = sortedRows.map((row) => String(row[rowKey]));
  const order = keys.join("\u0000");
  const selectedCount = selection.size;
  const allSelected = selectedCount === keys.length;
  const canSelectAll = keys.length <= maxSelection;
  function sortBy(column: DataColumn<T>) {
    setSort({
      key: column.key,
      direction: sort.key === column.key && sort.direction === "asc" ? "desc" : "asc",
    });
  }
  function commit(next: Set<string>) {
    if (next.size <= maxSelection) onSelectionChange([...next]);
  }
  function toggleRow(key: string, extend: boolean) {
    const next = new Set(selection);
    const checked = !selection.has(key);
    const from = extend && anchor.current ? keys.indexOf(anchor.current) : -1;
    const to = keys.indexOf(key);
    const range = from < 0 ? [key] : keys.slice(Math.min(from, to), Math.max(from, to) + 1);
    if (from > to) range.reverse();
    for (const item of range) {
      if (!checked) next.delete(item);
      else if (next.size < maxSelection) next.add(item);
    }
    anchor.current = key;
    commit(next);
  }
  function onRowClick(event: ReactMouseEvent<HTMLTableRowElement>, key: string) {
    if (
      (event.target as HTMLElement).closest(
        "a, button, input, label, select, textarea, [role='button'], [contenteditable='true']",
      ) ||
      window.getSelection()?.toString()
    )
      return;
    toggleRow(key, event.shiftKey);
    // Keep the keyboard path where the pointer left off, so arrows continue from this row.
    event.currentTarget
      .querySelector<HTMLInputElement>("input[type='checkbox']")
      ?.focus({ preventScroll: true });
  }

  /** Arrows walk the header controls and the row checkboxes; Escape clears the selection. */
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const target = event.target as HTMLElement;
    if (event.key === "Escape" && selectedCount) {
      event.preventDefault();
      event.stopPropagation();
      anchor.current = null;
      commit(new Set());
      return;
    }
    const nav = target.dataset.nav;
    if (!nav) return;
    const list = (name: string) => [
      ...event.currentTarget.querySelectorAll<HTMLElement>(`[data-nav="${name}"]:not(:disabled)`),
    ];
    const items = list(nav);
    const index = items.indexOf(target);
    const steps: Record<string, [HTMLElement[], number]> =
      nav === "head"
        ? {
            ArrowRight: [items, index + 1],
            ArrowLeft: [items, index - 1],
            Home: [items, 0],
            End: [items, items.length - 1],
            ArrowDown: [list("row"), 0],
          }
        : {
            ArrowDown: [items, index + 1],
            ArrowUp: index === 0 ? [list("head"), 0] : [items, index - 1],
            Home: [items, 0],
            End: [items, items.length - 1],
          };
    const step = steps[event.key];
    const next = step?.[0][step[1]];
    if (!next) return;
    event.preventDefault();
    next.focus();
  }

  return (
    <div className={styles.wrapper} onKeyDown={onKeyDown}>
      <div className={styles.scroller}>
        <table className={styles.table} data-selectable>
          <caption>{caption}</caption>
          <colgroup>
            <col className={styles.selectCol} />
            {columns.map((column) => (
              <col key={column.key} style={{ width: column.width }} />
            ))}
          </colgroup>
          <thead>
            <tr>
              <th scope="col" className={styles.selectCell}>
                <SelectBox
                  inputRef={selectAllRef}
                  checked={allSelected}
                  mixed={selectedCount > 0 && !allSelected}
                  disabled={!canSelectAll && !selectedCount}
                  label={allSelected || !canSelectAll ? clearLabel : selectAllLabel}
                  nav="head"
                  reduced={reduced}
                  onToggle={() => {
                    anchor.current = null;
                    commit(new Set(allSelected || !canSelectAll ? [] : keys));
                  }}
                />
              </th>
              {columns.map((column) => {
                const active = sort.key === column.key;
                return (
                  <th
                    key={column.key}
                    scope="col"
                    data-key={column.key}
                    data-sorted={active || undefined}
                    data-sortable
                    aria-sort={active ? (sort.direction === "asc" ? "ascending" : "descending") : "none"}
                  >
                    <button
                      className={styles.sortButton}
                      data-nav="head"
                      type="button"
                      onClick={() => sortBy(column)}
                    >
                      <span className={styles.sortInner}>
                        {column.label}
                        <SortGlyph
                          active={active}
                          descending={active && sort.direction === "desc"}
                          reduced={reduced}
                        />
                      </span>
                    </button>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {sortedRows.map((row, index) => {
              const key = keys[index];
              const selected = selection.has(key);
              const disabled = !selected && selectedCount >= maxSelection;
              return (
                <motion.tr
                  key={key}
                  layout={reduced || rows.length > 100 ? false : "position"}
                  layoutDependency={order}
                  transition={motionTokens.spring.smooth}
                  data-selected={selected || undefined}
                  data-disabled={disabled || undefined}
                  onClick={(event) => {
                    if (!disabled) onRowClick(event, key);
                  }}
                  onMouseDown={(event) => {
                    if (event.shiftKey) event.preventDefault();
                  }}
                >
                  <td className={styles.selectCell}>
                    <SelectBox
                      checked={selected}
                      disabled={disabled}
                      label={rowLabel(row)}
                      nav="row"
                      reduced={reduced}
                      onToggle={(extend) => toggleRow(key, extend)}
                    />
                  </td>
                  {columns.map((column) => (
                    <td key={column.key} data-sorted={sort.key === column.key || undefined}>
                      {column.render ? column.render(row) : String(row[column.key] ?? "–")}
                    </td>
                  ))}
                </motion.tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
