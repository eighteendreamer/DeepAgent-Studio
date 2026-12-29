import {
  BUILTIN_PRESETS,
  DEFAULT_DARK_PRESET_ID,
  DEFAULT_LIGHT_PRESET_ID,
} from "./themePresets";
import {
  DEFAULT_BACKGROUND_STRENGTH,
  normalizeBackgroundImage,
  normalizeBackgroundStrength,
} from "./themeBackground";
import { resolveFont } from "./themeFonts";
import type {
  PersistedThemeStateV2,
  ThemePalette,
  ThemePreferences,
  ThemeVariant,
} from "./themeTypes";
import {
  LEGACY_THEME_STORAGE_KEY,
  THEME_STORAGE_KEY,
  composerGardens,
} from "./themeTypes";

function defaultPalette(variant: ThemeVariant): ThemePalette {
  const preset = BUILTIN_PRESETS.find((p) => p.id === "codex")!;
  return { ...preset.variants[variant]! };
}

function defaultPreferences(): ThemePreferences {
  return {
    composerGarden: "off",
    separateThemeModes: true,
    uiFont: "system",
    uiFontStyle: "normal",
    contentFont: "system",
    contentFontSameAsUi: true,
    contentFontStyle: "normal",
    codeFont: "system",
    codeFontStyle: "normal",
    uiFontSize: 14,
    codeFontSize: 12,
    translucentSidebar: true,
    backgroundImage: null,
    backgroundStrength: DEFAULT_BACKGROUND_STRENGTH,
  };
}

export function defaultV2State(): PersistedThemeStateV2 {
  return {
    schemaVersion: 2,
    mode: "system",
    selectedPresetIds: {
      light: DEFAULT_LIGHT_PRESET_ID,
      dark: DEFAULT_DARK_PRESET_ID,
    },
    workingPalettes: {
      light: defaultPalette("light"),
      dark: defaultPalette("dark"),
    },
    preferences: defaultPreferences(),
    customPresets: [],
    revision: 0,
  };
}

function isValidHex(v: unknown): boolean {
  return typeof v === "string" && /^#[0-9A-Fa-f]{3,8}$/.test(v);
}

export const FONT_SIZE_LIMITS = {
  uiFontSize: { min: 12, max: 20 },
  codeFontSize: { min: 10, max: 24 },
};

function normalizeFontSize(value: unknown, key: keyof typeof FONT_SIZE_LIMITS): number {
  const { min, max } = FONT_SIZE_LIMITS[key];
  const fallback = defaultPreferences()[key];
  const parsed = typeof value === "number" ? value : NaN;
  return Number.isFinite(parsed) ? Math.min(max, Math.max(min, Math.round(parsed))) : fallback;
}

function normalizeFontStyle(value: unknown): ThemePreferences["uiFontStyle"] {
  return value === "medium" || value === "semibold" || value === "bold" || value === "italic"
    ? value
    : "normal";
}

function isValidPalette(p: unknown): p is ThemePalette {
  if (!p || typeof p !== "object") return false;
  const o = p as Record<string, unknown>;
  return (
    isValidHex(o.accent) &&
    isValidHex(o.accentHover) &&
    isValidHex(o.background) &&
    isValidHex(o.sidebar) &&
    isValidHex(o.elevated) &&
    isValidHex(o.foreground) &&
    isValidHex(o.foregroundMuted) &&
    isValidHex(o.border) &&
    isValidHex(o.hover) &&
    isValidHex(o.selection) &&
    typeof o.contrast === "number"
  );
}

function isValidV2(raw: unknown): raw is PersistedThemeStateV2 {
  if (!raw || typeof raw !== "object") return false;
  const o = raw as Record<string, unknown>;
  return (
    o.schemaVersion === 2 &&
    (o.mode === "light" || o.mode === "dark" || o.mode === "system") &&
    isValidPalette((o.workingPalettes as any)?.light) &&
    isValidPalette((o.workingPalettes as any)?.dark)
  );
}

function migrateFromLegacy(): PersistedThemeStateV2 | null {
  try {
    const raw = localStorage.getItem(LEGACY_THEME_STORAGE_KEY);
    if (!raw) return null;
    const old = JSON.parse(raw);
    const state = defaultV2State();
    if (old.mode === "light" || old.mode === "dark" || old.mode === "system") {
      state.mode = old.mode;
    }
    state.preferences.uiFont = resolveFont("ui", old.light?.uiFont).id;
    state.preferences.contentFont = resolveFont("ui", old.light?.contentFont ?? old.light?.uiFont).id;
    state.preferences.codeFont = resolveFont("code", old.light?.codeFont).id;
    if (typeof old.light?.translucentSidebar === "boolean") {
      state.preferences.translucentSidebar = old.light.translucentSidebar;
    }
    for (const variant of ["light", "dark"] as const) {
      const legacy = old[variant];
      const palette = state.workingPalettes[variant];
      if (isValidHex(legacy?.accent) || isValidHex(legacy?.bg) || isValidHex(legacy?.fg)) {
        state.selectedPresetIds[variant] = `custom-migrated-${variant}`;
        delete palette.opaqueWindows;
        delete palette.uiFont;
        delete palette.codeFont;
        delete palette.codeThemeId;
        delete palette.diffAdded;
        delete palette.diffRemoved;
        delete palette.skill;
      }
      if (isValidHex(legacy?.accent)) palette.accent = palette.accentHover = legacy.accent;
      if (isValidHex(legacy?.bg)) palette.background = legacy.bg;
      if (isValidHex(legacy?.fg)) palette.foreground = legacy.fg;
    }
    return state;
  } catch {
    return null;
  }
}

export function migrateThemeState(input: unknown): PersistedThemeStateV2 {
  if (isValidV2(input)) {
    const state = input as PersistedThemeStateV2;
    const { backgroundTransparency: legacyTransparency, ...preferences } =
      (state.preferences ?? {}) as Partial<ThemePreferences> & { backgroundTransparency?: unknown };
    const legacyStrength = typeof legacyTransparency === "number" && Number.isFinite(legacyTransparency)
      ? 100 - legacyTransparency : undefined;
    const workingPalettes = { ...state.workingPalettes };
    // Stock Codex selections follow the installed preset. Edits already get a
    // custom ID, so only obsolete snapshots of the built-in are replaced.
    for (const variant of ["light", "dark"] as const) {
      if (state.selectedPresetIds?.[variant] === "codex") {
        workingPalettes[variant] = defaultPalette(variant);
      }
    }
    return {
      ...state,
      workingPalettes,
      preferences: {
        ...defaultPreferences(),
        ...preferences,
        composerGarden: composerGardens.find(id => id === preferences.composerGarden) ?? "off",
        uiFont: resolveFont("ui", state.preferences?.uiFont).id,
        contentFont: resolveFont("ui", state.preferences?.contentFont).id,
        codeFont: resolveFont("code", state.preferences?.codeFont).id,
        separateThemeModes: preferences.separateThemeModes !== false,
        uiFontStyle: normalizeFontStyle(state.preferences?.uiFontStyle),
        contentFontSameAsUi: state.preferences?.contentFontSameAsUi !== false,
        contentFontStyle: normalizeFontStyle(state.preferences?.contentFontStyle),
        codeFontStyle: normalizeFontStyle(state.preferences?.codeFontStyle),
        uiFontSize: normalizeFontSize(state.preferences?.uiFontSize, "uiFontSize"),
        codeFontSize: normalizeFontSize(state.preferences?.codeFontSize, "codeFontSize"),
        backgroundImage: normalizeBackgroundImage(state.preferences?.backgroundImage),
        backgroundStrength: normalizeBackgroundStrength(preferences.backgroundStrength ?? legacyStrength),
      },
    };
  }
  const migrated = migrateFromLegacy();
  if (migrated) return migrated;
  return defaultV2State();
}

export function loadThemeState(): PersistedThemeStateV2 {
  try {
    const raw = localStorage.getItem(THEME_STORAGE_KEY);
    if (raw) {
      return migrateThemeState(JSON.parse(raw));
    }
  } catch {
    // fall through
  }
  return migrateThemeState(null);
}

export function saveThemeState(state: PersistedThemeStateV2): void {
  localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(state));
}
