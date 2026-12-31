import type { Rgb } from "./colorUtils";
import type { FontId } from "./themeFonts";

export type ThemeMode = "light" | "dark" | "system";
export type ThemeVariant = "light" | "dark";
export type ThemePresetSource = "builtin" | "custom" | "imported";
export type ThemeFontStyle = "normal" | "medium" | "semibold" | "bold" | "italic";

export interface ThemeSwitchOrigin {
  x: number;
  y: number;
}

export interface ThemePalette {
  accent: string;
  accentHover: string;
  background: string;
  sidebar: string;
  elevated: string;
  foreground: string;
  foregroundMuted: string;
  border: string;
  hover: string;
  selection: string;
  contrast: number;
  opaqueWindows?: boolean;
  codeThemeId?: "codex" | "vercel";
  uiFont?: FontId<"ui">;
  codeFont?: FontId<"code">;
  diffAdded?: string;
  diffRemoved?: string;
  skill?: string;
}

export interface ThemePreset {
  id: string;
  name: string;
  nameKey?: string;
  source: ThemePresetSource;
  variants: Partial<Record<ThemeVariant, ThemePalette>>;
  createdAt?: string;
  updatedAt?: string;
}

export interface WallpaperContrastSample {
  minLuminance: number;
  maxLuminance: number;
  minRgb: Rgb;
  maxRgb: Rgb;
}

export interface ThemeBackgroundImage {
  dataUrl: string;
  name: string;
  contrastSample?: WallpaperContrastSample;
}

export const composerGardens = ["meadow", "sakura", "lotus", "wheat", "maple", "plum"] as const;
export type ComposerGardenId = (typeof composerGardens)[number] | "off";

export interface ThemePreferences {
  composerGarden: ComposerGardenId;
  separateThemeModes: boolean;
  uiFont: FontId<"ui">;
  uiFontStyle: ThemeFontStyle;
  contentFont: FontId<"ui">;
  contentFontSameAsUi: boolean;
  contentFontStyle: ThemeFontStyle;
  codeFont: FontId<"code">;
  codeFontStyle: ThemeFontStyle;
  uiFontSize: number;
  codeFontSize: number;
  translucentSidebar: boolean;
  backgroundImage: ThemeBackgroundImage | null;
  /** Requested wallpaper strength, before the active palette’s contrast limit. */
  backgroundStrength: number;
}

export interface PersistedThemeStateV2 {
  schemaVersion: 2;
  mode: ThemeMode;
  selectedPresetIds: Record<ThemeVariant, string>;
  workingPalettes: Record<ThemeVariant, ThemePalette>;
  preferences: ThemePreferences;
  customPresets: ThemePreset[];
  revision: number;
}

export interface ThemeImportResult {
  ok: boolean;
  presetId?: string;
  variant?: ThemeVariant;
  error?: string;
}

export const THEME_STORAGE_KEY = "deepagent:theme:v2";
export const LEGACY_THEME_STORAGE_KEY = "codex-theme-config";
export const THEME_BROADCAST_CHANNEL = "deepagent-theme";
