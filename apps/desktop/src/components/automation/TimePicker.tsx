import { Popover } from "@base-ui/react/popover";
import { Clock3 } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

// Duplicate just the two edge rows so that 00 and 23/59 can also sit at the center.
const edgeRows = 2;
const digits = (n: number) => String(n).padStart(2, "0");

function TimeColumn({ list, label, count, value, onChange }: {
  list: RefObject<HTMLDivElement | null>;
  label: string;
  count: number;
  value: string;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const selected = Number(value);
  const pendingDigit = useRef<{ digit: number; time: number } | null>(null);
  const wrap = (n: number) => ((n % count) + count) % count;
  const select = (n: number) => onChange(digits(wrap(n)));

  useLayoutEffect(() => {
    const column = list.current!;
    const row = column.children[0] as HTMLElement;
    // Let native wheel/touch scrolling settle. Only move for clicks, keys or a wrap.
    if (Math.round(column.scrollTop / row.offsetHeight) !== selected + edgeRows) {
      column.scrollTop = (selected + edgeRows) * row.offsetHeight;
    }
  }, [list, selected]);

  return <div ref={list} role="listbox" aria-label={label} tabIndex={0}
    aria-activedescendant={id + "-" + selected}
    onScroll={event => {
      const column = event.currentTarget;
      const row = column.children[0] as HTMLElement;
      const index = Math.round(column.scrollTop / row.offsetHeight) - edgeRows;
      if (index !== selected) select(index);
    }}
    onBlur={() => { pendingDigit.current = null; }}
    onKeyDown={event => {
      if (event.altKey || event.ctrlKey || event.metaKey) return;
      if (/^[0-9]$/.test(event.key)) {
        event.preventDefault();
        const digit = Number(event.key);
        const previous = pendingDigit.current;
        const pair = previous && event.timeStamp - previous.time < 900 ? previous.digit * 10 + digit : count;
        pendingDigit.current = pair < count ? null : { digit, time: event.timeStamp };
        select(pair < count ? pair : digit);
        return;
      }
      pendingDigit.current = null;
      const next = {
        ArrowUp: selected - 1, ArrowDown: selected + 1, Home: 0, End: count - 1,
        PageUp: selected - 5, PageDown: selected + 5,
      }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      select(next);
    }}>
    {Array.from({ length: count + 2 * edgeRows }, (_, index) => {
      const n = index - edgeRows;
      const copy = n < 0 || n >= count;
      return <div key={n} className="au-clock-option"
        role={copy ? undefined : "option"} id={copy ? undefined : id + "-" + n}
        aria-hidden={copy || undefined} aria-selected={copy ? undefined : selected === n}
        onClick={() => {
          list.current?.focus({ preventScroll: true });
          pendingDigit.current = null;
          select(n);
        }}>
        {digits(wrap(n))}
      </div>;
    })}
  </div>;
}

export function TimePicker({ value, onChange }: { value: string; onChange: (time: string) => void }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const hours = useRef<HTMLDivElement>(null);
  const minutes = useRef<HTMLDivElement>(null);
  const [hour, minute] = value.split(":");
  const label = t("automationView.time.picker");
  const hourLabel = t("automationView.time.hours");
  const minuteLabel = t("automationView.time.minutes");

  return <Popover.Root open={open} onOpenChange={setOpen}>
    <Popover.Trigger type="button" aria-label={label} className="au-trigger au-time">
      {value}<Clock3 size={16} strokeWidth={1.8} aria-hidden="true"/>
    </Popover.Trigger>
    <Popover.Portal>
      {/* Reserve the fixed footer and its bottom inset when a short viewport forces a flip. */}
      <Popover.Positioner side="top" align="end" sideOffset={8} collisionPadding={{ top: 12, right: 12, bottom: 120, left: 12 }}
        collisionAvoidance={{ side: "flip", align: "shift" }} className="au-clock-anchor">
        <Popover.Popup className="au-clock ui-popup ui-overlay" aria-label={label} initialFocus={hours} onKeyDown={event => {
          if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
            event.preventDefault();
            const next = event.key === "ArrowLeft" ? hours : minutes;
            next.current?.focus({ preventScroll: true });
          }
          if (event.key === "Enter" || event.key === "Escape" || event.key === " ") {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
          }
        }}>
          <div className="au-clock-labels" aria-hidden="true"><span>{hourLabel}</span><span>{minuteLabel}</span></div>
          <div className="au-clock-wheels">
            <TimeColumn list={hours} label={hourLabel} count={24} value={hour}
              onChange={h => onChange(h + ":" + minute)}/>
            <TimeColumn list={minutes} label={minuteLabel} count={60} value={minute}
              onChange={m => onChange(hour + ":" + m)}/>
          </div>
        </Popover.Popup>
      </Popover.Positioner>
    </Popover.Portal>
  </Popover.Root>;
}
