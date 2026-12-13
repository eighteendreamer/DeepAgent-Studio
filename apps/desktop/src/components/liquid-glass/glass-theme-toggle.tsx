import { useRef } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { Monitor, Moon, Sun } from "lucide-react";
import type { ThemeMode } from "@/theme/themeTypes";
import { GlassTabs } from "./glass-tabs";
import type { SWEEP } from "./glass-sweep";
import "./glass-theme-toggle.css";

const modes = [
  { value: "light", icon: Sun },
  { value: "dark", icon: Moon },
  { value: "system", icon: Monitor },
] as const;

// Same band and palettes as the Liquid Glass site's theme demo.
const themeTurn = {
  look: "band",
  gather: 620,
  hold: 1,
  strike: 1,
  snap: 440,
  release: 220,
  run: 2700,
  tight: 28,
  curve: 0.12,
  alpha: 1.1,
  brightness: 1.15,
  dim: 1.15,
  swell: 0.15,
  tones: 0,
  soft: 1.2,
  dusk: 0.09,
} satisfies Partial<typeof SWEEP>;

const palettes = {
  dark: { a: [0.6845, 0.4668, 0.5485], b: [0.3523, 0.3275, 0.4449], c: [0.5, 0.5, 0.5], d: [0.8777, 0.2144, 0.525] },
  light: { a: [0.2145, 0.5587, 0.8347], b: [0.258, 0.2285, 0.173], c: [0.5, 0.5, 0.5], d: [0.3511, 0.9302, 0.6401] },
} satisfies Record<"light" | "dark", typeof SWEEP.palette>;

const loadSweep = () => import("./glass-sweep");

export function GlassThemeToggle({
  theme,
  onThemeChange,
  size = "compact",
}: {
  theme: ThemeMode;
  onThemeChange: (theme: ThemeMode) => void;
  size?: "compact" | "wide";
}) {
  const { t } = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  const changing = useRef(false);

  const selectTheme = async (next: ThemeMode) => {
    if (theme === next || changing.current) return;
    const system = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    const effective = next === "system" ? system : next;
    const control = host.current?.querySelectorAll<HTMLElement>('[role="radio"]')[modes.findIndex(({ value }) => value === next)];
    if (
      !control ||
      effective === (theme === "system" ? system : theme) ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
      !document.startViewTransition
    ) {
      onThemeChange(next);
      return;
    }

    changing.current = true;
    const change = () => {
      changing.current = false;
      flushSync(() => onThemeChange(next));
    };
    const sweep = await loadSweep().catch(() => null);
    const played = sweep && control.isConnected && sweep.sweepPage({
      ...sweep.sweepFrom(control, "center"),
      from: "top",
      colors: null,
      tune: { ...themeTurn, palette: palettes[effective] },
      work: Promise.resolve(),
      change,
    });
    if (!played) change();
  };

  return (
    <div ref={host} className="glass-theme-toggle" data-size={size} data-sweep-keep="">
      <GlassTabs
        aria-label={t("settings.appearance.theme")}
        className="glass-theme-toggle-track"
        highlightClassName="glass-theme-toggle-highlight"
        value={theme}
        size={size === "wide" ? "lg" : "md"}
        onValueChange={selectTheme}
        options={modes.map(({ value, icon: Icon }) => ({
          value,
          label: t(`settings.appearance.${value}`),
          icon: <Icon aria-hidden="true" strokeWidth={1.8} />,
        }))}
      />
    </div>
  );
}
