import { mixHex } from "../../theme/colorUtils";
import type { ThemePalette } from "../../theme/themeTypes";

export function buildTerminalTheme(palette: ThemePalette, isDark: boolean, highContrastText = false, wallpaper = false) {
  const bg = palette.background;
  const fg = highContrastText ? (isDark ? "#ffffff" : "#000000") : palette.foreground;
  const muted = palette.foregroundMuted;
  const border = palette.border;
  const accent = palette.accent;
  const accentHover = palette.accentHover;
  const makeShade = (lightT: number, darkT: number) =>
    mixHex(bg, palette.foreground, isDark ? darkT : lightT);

  return {
    background: wallpaper ? "#00000000" : bg,
    foreground: fg,
    cursor: fg,
    cursorAccent: bg,
    selectionBackground: palette.selection,
    selectionForeground: fg,
    selectionInactiveBackground: palette.selection,
    scrollbarSliderBackground: mixHex(bg, muted, isDark ? 0.55 : 0.38),
    scrollbarSliderHoverBackground: mixHex(bg, muted, isDark ? 0.68 : 0.52),
    scrollbarSliderActiveBackground: mixHex(bg, muted, isDark ? 0.8 : 0.64),
    overviewRulerBorder: border,
    black: makeShade(0.88, 0.22),
    red: isDark ? "#F87171" : "#DC2626",
    green: isDark ? "#34D399" : "#059669",
    yellow: isDark ? "#FBBF24" : "#B45309",
    blue: isDark ? accentHover : "#2563EB",
    magenta: isDark ? "#C084FC" : "#7C3AED",
    cyan: isDark ? "#22D3EE" : "#0891B2",
    white: makeShade(0.18, 0.84),
    brightBlack: makeShade(0.7, 0.4),
    brightRed: isDark ? "#FCA5A5" : "#EF4444",
    brightGreen: isDark ? "#6EE7B7" : "#10B981",
    brightYellow: isDark ? "#FCD34D" : "#F59E0B",
    brightBlue: isDark ? accent : "#3B82F6",
    brightMagenta: isDark ? "#D8B4FE" : "#8B5CF6",
    brightCyan: isDark ? "#67E8F9" : "#06B6D4",
    brightWhite: makeShade(0.06, 0.96),
  };
}
