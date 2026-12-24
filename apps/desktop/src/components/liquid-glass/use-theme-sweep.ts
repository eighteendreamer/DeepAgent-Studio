import { shouldReduceMotion } from "../settings/interactionPreferences";
import { useRef } from "react";
import { flushSync } from "react-dom";
import type { ThemeMode } from "@/theme/themeTypes";
import type { SWEEP } from "./glass-sweep";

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

// Start loading the animation engine as soon as this feature chunk is evaluated.
// Waiting for the first click made a cold WebView appear frozen while the large
// WebGL module was parsed and compiled. Reusing one promise keeps the click path
// non-blocking after the onboarding panel has rendered.
const sweepPromise = import("./glass-sweep").catch(() => null);

export function useThemeSweep(theme: ThemeMode, onThemeChange: (theme: ThemeMode) => void) {
  const changing = useRef(false);

  return async (next: ThemeMode, control: HTMLElement) => {
    if (theme === next || changing.current) return;
    const system = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    const effective = next === "system" ? system : next;
    if (
      effective === (theme === "system" ? system : theme) ||
      shouldReduceMotion() ||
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
    const sweep = await sweepPromise;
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
}
