import { loadThemeState } from "./themeStorage";
import { applyTokens, paletteToTokens, resolveThemeAppearance } from "./themeTokens";
import { applyThemeBackground } from "./themeBackground";
import type { ThemeMode, ThemeVariant } from "./themeTypes";

export function resolveVariant(mode: ThemeMode): ThemeVariant {
  if (mode === "light") return "light";
  if (mode === "dark") return "dark";
  return window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

export function bootstrapTheme(): void {
  try {
    const state = loadThemeState();
    const variant = resolveVariant(state.mode);
    const palette = state.workingPalettes[variant];
    const appearance = resolveThemeAppearance(palette, state.preferences);
    applyTokens(paletteToTokens(palette), appearance, variant === "dark");
    applyThemeBackground({ ...state.preferences, ...appearance }, palette);
  } catch {
    // startup must not fail; leave defaults
  }
}
