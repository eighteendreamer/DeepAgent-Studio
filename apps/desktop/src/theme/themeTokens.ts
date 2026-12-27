import { contrastRatio, formatHex, mixHex, parseHex, relativeLuminance } from "./colorUtils";
import { fontStack } from "./themeFonts";
import type { ThemePalette, ThemePreferences } from "./themeTypes";

// The contrast slider (0-100) reshapes derived tokens around a neutral of 50.
// Below 50 we pull derived colors toward the background (softer separation).
// Above 50 we push them toward the foreground (crisper separation).
function contrastBlend(
  base: string,
  towardFg: string,
  towardBg: string,
  contrast: number,
  fgWeight: number,
  bgWeight: number,
): string {
  const c = Math.max(0, Math.min(100, contrast));
  const delta = (c - 50) / 50;
  if (delta === 0) return base;
  if (delta > 0) {
    return mixHex(base, towardFg, delta * fgWeight);
  }
  return mixHex(base, towardBg, -delta * bgWeight);
}

function semanticColor(value?: string): string {
  return value && parseHex(value) ? value : "";
}

// Local design: preserve readable inks, otherwise find the nearest blend toward
// black/white that works on the theme's text surfaces. Run only on theme changes.
function readableText(color: string, surfaces: string[]): string {
  const ink = parseHex(color);
  if (!ink) return color;
  const backgrounds = surfaces.map(parseHex).filter(value => value !== null)
    .map(relativeLuminance);
  const score = (rgb: typeof ink) => {
    const luminance = relativeLuminance(rgb);
    return Math.min(...backgrounds.map(background =>
      (Math.max(luminance, background) + 0.05) / (Math.min(luminance, background) + 0.05)));
  };
  let best = color;
  let bestScore = score(ink);
  if (bestScore >= 4.5) return color;
  // Bounded, quantized to 8-bit colors; also handles custom themes whose chosen
  // foreground is itself unreadable. Do not mutate the user's saved palette.
  for (let step = 1; step <= 255; step++) {
    for (const endpoint of [0, 255]) {
      const blend = (channel: number) => Math.round(channel + (endpoint - channel) * step / 255);
      const candidate = { r: blend(ink.r), g: blend(ink.g), b: blend(ink.b) };
      const ratio = score(candidate);
      if (ratio >= 4.5) return formatHex(candidate);
      if (ratio > bestScore) {
        best = formatHex(candidate);
        bestScore = ratio;
      }
    }
  }
  // Contradictory custom surface colors may have no common compliant ink.
  return best;
}

export function paletteToTokens(palette: ThemePalette): Record<string, string> {
  const { background, foreground, contrast } = palette;
  const foregroundMuted = contrastBlend(
    palette.foregroundMuted,
    foreground,
    background,
    contrast,
    0.45,
    0.35,
  );
  const border = contrastBlend(
    palette.border,
    foreground,
    background,
    contrast,
    0.35,
    0.45,
  );
  const hover = contrastBlend(
    palette.hover,
    foreground,
    background,
    contrast,
    0.25,
    0.45,
  );
  const selection = contrastBlend(
    palette.selection,
    palette.accent,
    background,
    contrast,
    0.2,
    0.35,
  );
  const sidebar = contrastBlend(
    palette.sidebar,
    foreground,
    background,
    contrast,
    0.12,
    0.35,
  );
  const textSurfaces = [background, sidebar, palette.elevated, hover, selection];
  const warning = contrastRatio(background, "#FFFFFF") >= 4.5 ? "#FF9F43" : "#AD4200";
  const accent = parseHex(palette.accent);
  return {
    "--theme-accent": palette.accent,
    "--theme-on-accent": accent && relativeLuminance(accent) > 0.3 ? "#18181B" : "#FFFFFF",
    "--theme-accent-hover": palette.accentHover,
    "--theme-bg": palette.background,
    "--theme-sidebar": sidebar,
    "--theme-elevated": palette.elevated,
    "--theme-fg": readableText(foreground, textSurfaces),
    "--theme-text-secondary": readableText(foregroundMuted, textSurfaces),
    "--theme-warning-text": readableText(warning, textSurfaces),
    "--theme-border": border,
    "--theme-hover": hover,
    "--theme-selection": selection,
    "--theme-diff-added": semanticColor(palette.diffAdded),
    "--theme-diff-removed": semanticColor(palette.diffRemoved),
    "--theme-skill": semanticColor(palette.skill),
  };
}

export function resolveThemeAppearance(palette: ThemePalette, preferences: ThemePreferences) {
  const uiFont = palette.uiFont ?? preferences.uiFont;
  const contentFont = preferences.contentFontSameAsUi ? uiFont : preferences.contentFont;
  return {
    uiFont,
    uiFontStyle: preferences.uiFontStyle,
    contentFont,
    contentFontStyle: preferences.contentFontSameAsUi ? preferences.uiFontStyle : preferences.contentFontStyle,
    codeFont: palette.codeFont ?? preferences.codeFont,
    codeFontStyle: preferences.codeFontStyle,
    uiFontSize: preferences.uiFontSize,
    codeFontSize: preferences.codeFontSize,
    translucentSidebar: typeof palette.opaqueWindows === "boolean"
      ? !palette.opaqueWindows
      : preferences.translucentSidebar,
  };
}

export function applyTokens(
  tokens: Record<string, string>,
  appearance: ReturnType<typeof resolveThemeAppearance>,
  isDark: boolean,
): void {
  const root = document.documentElement;
  for (const [k, v] of Object.entries(tokens)) {
    root.style.setProperty(k, v);
  }
  const weights = { normal: 400, medium: 500, semibold: 600, bold: 700, italic: 400 };
  for (const kind of ["ui", "content", "code"] as const) {
    const style = appearance[`${kind}FontStyle`];
    const family = fontStack(kind === "code" ? "code" : "ui", appearance[`${kind}Font`]);
    root.style.setProperty(`--${kind}-font`, family);
    root.style.setProperty(`--${kind}-font-style`, style === "italic" ? "italic" : "normal");
    root.style.setProperty(`--${kind}-font-weight`, String(weights[style]));
  }
  root.style.setProperty("--ui-font-size", `${appearance.uiFontSize}px`);
  root.style.setProperty("--code-font-size", `${appearance.codeFontSize}px`);
  for (const [name, enabled] of Object.entries({
    dark: isDark,
    "theme-has-diff-added": tokens["--theme-diff-added"],
    "theme-has-diff-removed": tokens["--theme-diff-removed"],
    "theme-has-skill-color": tokens["--theme-skill"],
  })) {
    if (enabled) root.classList.add(name);
    else root.classList.remove(name);
  }
}
