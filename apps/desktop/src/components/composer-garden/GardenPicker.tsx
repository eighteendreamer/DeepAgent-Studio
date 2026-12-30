import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, CircleDashed } from "lucide-react";
import type { ContextUsageSnapshot } from "../../types";
import { Composer } from "../Composer";
import { Button } from "../shadcn/button";
import { composerGardens, type ComposerGardenId } from "../../theme/themeTypes";
import { Popover, PopoverContent, PopoverTrigger } from "../shadcn/popover";
import { GardenCanvas } from "./GardenCanvas";
import "./garden.css";

type PickerProps = {
  value: ComposerGardenId;
  dark: boolean;
  onChange: (garden: ComposerGardenId) => void;
};

export function GardenPicker({ value, dark, onChange }: PickerProps) {
  const [open, setOpen] = useState(false);
  const selected = useRef<HTMLButtonElement>(null);
  const { t } = useTranslation();
  const title = t("composer.garden.title");
  const name = (id: ComposerGardenId) => t(`composer.garden.${id}`);
  function choose(id: ComposerGardenId) {
    onChange(id);
    setOpen(false);
  }

  return (
    <div className="garden-picker">
      <span>{title}</span>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          render={<Button variant="outline" className="garden-trigger h-10 rounded-xl bg-transparent px-3 py-0 shadow-none aria-expanded:bg-hover-bg" />}
          aria-label={title + " · " + name(value)}
        >
          {value === "off" ? (
            <CircleDashed size={16} />
          ) : (
            <GardenCanvas theme={value} dark={dark} ratio={1} thumbnail />
          )}
          {name(value)}
          <ChevronDown size={16} className="ml-auto text-text-secondary" aria-hidden />
        </PopoverTrigger>
        <PopoverContent
          side="top"
          align="end"
          sideOffset={10}
          initialFocus={type => type === "keyboard" ? selected.current : false}
          aria-label={title}
          className="garden-options"
        >
          <div className="garden-swatches">
            {composerGardens.map((id) => (
              <Button
                key={id}
                variant="outline"
                className="block h-auto rounded-xl bg-transparent shadow-none"
                ref={id === value ? selected : undefined}
                aria-pressed={id === value}
                onClick={() => choose(id)}
              >
                <GardenCanvas theme={id} dark={dark} thumbnail ratio={1} />
                <span>
                  {name(id)}
                  {id === value && <Check size={16} strokeWidth={1.8} className="shrink-0 text-[color:var(--theme-accent)]" aria-hidden />}
                </span>
              </Button>
            ))}
          </div>
          <Button
            variant="ghost"
            className="garden-off h-auto w-full justify-start rounded-xl px-2 py-1 text-[13px]"
            ref={value === "off" ? selected : undefined}
            aria-pressed={value === "off"}
            onClick={() => choose("off")}
          >
            <CircleDashed size={16} className="text-text-secondary" aria-hidden />
            {t("composer.garden.ringOnly")}
            {value === "off" && <Check size={16} className="ml-auto" aria-hidden />}
          </Button>
        </PopoverContent>
      </Popover>
    </div>
  );
}

export function GardenPreview({ contextUsage }: { contextUsage?: ContextUsageSnapshot | null }) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState("");
  return (
    <div className="garden-preview min-w-0">
      <Composer
        controls="appearance-preview"
        value={draft}
        onChange={setDraft}
        onSubmit={() => {}}
        placeholder={t("chatView.requestFollowUp")}
        contextUsage={contextUsage}
        textareaMaxHeight={72}
      />
    </div>
  );
}
