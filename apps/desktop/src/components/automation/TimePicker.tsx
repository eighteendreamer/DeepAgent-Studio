import { Popover } from "@base-ui/react/popover";
import { Clock3 } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

function TimeColumn({ label, count, value, onChange }: {
  label: string; count: number; value: string; onChange: (value: string) => void;
}) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const selected = Number(value);
  useLayoutEffect(() => {
    const column = list.current!;
    const option = column.children[selected] as HTMLElement;
    column.scrollTop = (selected + 0.5) * option.offsetHeight - column.clientHeight / 2;
  }, [selected]);
  const select = (n: number) => onChange(String(n).padStart(2, "0"));
  return <div ref={list} role="listbox" aria-label={label} tabIndex={0}
    aria-activedescendant={id + "-" + selected}
    onKeyDown={event => {
      const next = {ArrowUp: selected - 1, ArrowDown: selected + 1, Home: 0, End: count - 1}[event.key];
      if (next === undefined) return;
      event.preventDefault();
      select((next + count) % count);
    }}>
    {Array.from({ length: count }, (_, n) =>
      <div key={n} id={id + "-" + n} role="option" aria-selected={selected === n}
        onClick={() => { list.current?.focus({preventScroll:true}); select(n); }}>
        {String(n).padStart(2, "0")}
      </div>)}
  </div>;
}

export function TimePicker({value, onChange}: {value: string; onChange: (time: string) => void}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [hour, minute] = value.split(":");
  const label = t("automationView.time.picker");
  return <Popover.Root open={open} onOpenChange={setOpen}>
    <Popover.Trigger type="button" aria-label={label} className="au-trigger au-time">
      {value}<Clock3 aria-hidden="true"/>
    </Popover.Trigger>
    <Popover.Portal>
      <Popover.Positioner align="end" sideOffset={6} className="z-[10020]">
        <Popover.Popup className="au-clock" aria-label={label} onKeyDown={event => {
          if (event.key === "Enter" || event.key === "Escape") {
            event.preventDefault();
            setOpen(false);
          }
        }}>
          <TimeColumn label={t("automationView.time.hours")} count={24} value={hour}
            onChange={h => onChange(h + ":" + minute)}/>
          <TimeColumn label={t("automationView.time.minutes")} count={60} value={minute}
            onChange={m => onChange(hour + ":" + m)}/>
        </Popover.Popup>
      </Popover.Positioner>
    </Popover.Portal>
  </Popover.Root>;
}
