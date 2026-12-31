import { HoverInfo } from "../ui/HoverInfo";
import { useState } from "react";
import { Check, ChevronDown, Pencil, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useThemeContext } from "../../theme/ThemeProvider";
import type { ThemePreset, ThemeVariant } from "../../theme/themeTypes";
import { Button } from "../shadcn/button";
import { Popover, PopoverContent, PopoverTrigger } from "../shadcn/popover";

export function ThemePresetMenu({ variant }: { variant: ThemeVariant }) {
  const { t } = useTranslation();
  const {
    state,
    availablePresets,
    selectPreset,
    renameCustomPreset,
    deleteCustomPreset,
  } = useThemeContext();
  const [isOpen, setIsOpen] = useState(false);

  const selectedId = state.selectedPresetIds[variant];
  const isCustom = selectedId.startsWith("custom-") &&
    !state.customPresets.some((p) => p.id === selectedId);

  const presets = availablePresets.filter((p) => p.variants[variant]);
  const selected = presets.find((p) => p.id === selectedId);
  const presetName = (preset: ThemePreset) =>
    preset.nameKey ? t(preset.nameKey, { defaultValue: preset.name }) : preset.name;
  const displayName = isCustom
    ? t("settings.appearance.customTheme")
    : selected ? presetName(selected) : selectedId;

  const sourceLabel = (preset: ThemePreset) => {
    if (preset.source === "custom") return t("settings.appearance.sourceCustom");
    if (preset.source === "imported") return t("settings.appearance.sourceImported");
    return null;
  };

  return (
    <Popover open={isOpen} onOpenChange={setIsOpen}>
      <PopoverTrigger className="inline-flex h-10 w-[236px] max-w-full items-center gap-2 rounded-xl border border-border-theme px-3 transition-colors duration-100 ease-out hover:bg-hover-bg aria-expanded:bg-hover-bg">
        <span className="truncate text-sm font-medium text-text-base">{displayName}</span>
        <ChevronDown className="ml-auto text-text-secondary" size={16} />
      </PopoverTrigger>
      <PopoverContent align="end" sideOffset={4} motionTone="compact" aria-label={t("settings.appearance.theme")}
        className="max-h-[min(442px,var(--available-height))] w-[236px] max-w-[calc(100vw-24px)] overflow-y-auto p-1.5">
        {presets.map(preset => {
          const label = sourceLabel(preset);
          const checked = selectedId === preset.id;
          return (
            <div key={preset.id}
              data-selected={checked || undefined} className="group flex items-center rounded-[12px] px-1 transition-colors duration-100 ease-out hover:bg-ui-tint data-[selected]:bg-[color-mix(in_srgb,var(--theme-accent)_14%,transparent)]">
              <button type="button" aria-pressed={checked}
                className="flex min-h-[39px] min-w-0 flex-1 items-center gap-2 rounded-[12px] px-1.5 text-left focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--theme-accent)]"
                onClick={() => {
                  selectPreset(variant, preset.id);
                  setIsOpen(false);
                }}>
                <span aria-hidden className="size-3.5 shrink-0 rounded-full" style={{ backgroundColor: preset.variants[variant]?.accent }} />
                <span className="truncate text-[13px] text-text-base">{presetName(preset)}</span>
                {label && <span className="shrink-0 text-xs text-text-secondary">{label}</span>}
                {checked && <Check className="ml-auto shrink-0 text-[color:var(--theme-accent)]" size={16} strokeWidth={1.8} />}
              </button>
              {preset.source !== "builtin" && (
                <div className="flex shrink-0 items-center opacity-0 transition-opacity duration-100 ease-out group-hover:opacity-100 group-focus-within:opacity-100">
                  <HoverInfo content={t("settings.appearance.rename")}>
                    <Button variant="ghost" size="icon" aria-label={t("settings.appearance.rename")}
                      onClick={() => {
                        const name = window.prompt(t("settings.appearance.renamePrompt"), preset.name);
                        if (name?.trim()) renameCustomPreset(preset.id, name.trim());
                      }}>
                      <Pencil size={16} strokeWidth={1.8} />
                    </Button>
                  </HoverInfo>
                  <HoverInfo content={t("settings.appearance.delete")}>
                    <Button variant="ghost" size="icon" className="hover:text-red-500" aria-label={t("settings.appearance.delete")}
                      onClick={() => {
                        if (window.confirm(t("settings.appearance.deleteConfirm"))) {
                          deleteCustomPreset(preset.id);
                        }
                      }}>
                      <Trash2 size={16} strokeWidth={1.8} />
                    </Button>
                  </HoverInfo>
                </div>
              )}
            </div>
          );
        })}
      </PopoverContent>
    </Popover>
  );
}
