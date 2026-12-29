import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { BUILTIN_PRESETS, getPresetById } from "./themePresets";
import { shouldReduceMotion } from "../components/settings/interactionPreferences";
import { defaultV2State, loadThemeState, migrateThemeState, saveThemeState } from "./themeStorage";
import { applyThemeBackground } from "./themeBackground";
import "./themeBackground.css";
import { applyTokens, paletteToTokens, resolveThemeAppearance } from "./themeTokens";
import { decodeThemeShare, encodeThemeShare } from "./themeShare";
import { setWindowTranslucent } from "../api";
import type {
  PersistedThemeStateV2,
  ThemeImportResult,
  ThemeMode,
  ThemePalette,
  ThemePreferences,
  ThemePreset,
  ThemeSwitchOrigin,
  ThemeVariant,
} from "./themeTypes";
import { THEME_BROADCAST_CHANNEL, THEME_STORAGE_KEY } from "./themeTypes";

interface ThemeContextValue {
  state: PersistedThemeStateV2;
  activeVariant: ThemeVariant;
  activeIsDark: boolean;
  activePalette: ThemePalette;
  availablePresets: ThemePreset[];
  currentPresetId: string;
  isCustom: boolean;
  setMode: (mode: ThemeMode, origin?: ThemeSwitchOrigin) => void;
  selectPreset: (variant: ThemeVariant, presetId: string) => void;
  updateWorkingPalette: (variant: ThemeVariant, patch: Partial<ThemePalette>) => void;
  saveWorkingPalette: (variant: ThemeVariant, name: string) => string;
  renameCustomPreset: (id: string, name: string) => void;
  deleteCustomPreset: (id: string) => void;
  updatePreferences: (patch: Partial<ThemePreferences>) => void;
  resetAdvanced: () => void;
  exportTheme: (variant: ThemeVariant) => string;
  importTheme: (value: string) => ThemeImportResult;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

const THEME_REVEAL_DURATION_MS = 480;
const THEME_COLOR_FADE_DURATION_MS = 180;
let activeThemeRevealRaf: number | null = null;
let activeThemeRevealOverlay: HTMLDivElement | null = null;
let activeThemeColorFadeTimer: number | null = null;

function cancelActiveThemeReveal() {
  if (activeThemeRevealRaf !== null) {
    cancelAnimationFrame(activeThemeRevealRaf);
    activeThemeRevealRaf = null;
  }
  activeThemeRevealOverlay?.remove();
  activeThemeRevealOverlay = null;
}

/** 从点击处向外「挖洞」露出已切换的新主题，而非实心色块盖屏后再切换 */
function playThemeReveal(
  origin: ThemeSwitchOrigin,
  previousBackground: string,
  onCommit: () => void,
) {
  cancelActiveThemeReveal();

  if (shouldReduceMotion()) {
    onCommit();
    return;
  }

  onCommit();

  const viewportWidth = window.visualViewport?.width ?? window.innerWidth;
  const viewportHeight = window.visualViewport?.height ?? window.innerHeight;
  const x = Number.isFinite(origin.x) ? origin.x : viewportWidth / 2;
  const y = Number.isFinite(origin.y) ? origin.y : viewportHeight / 2;
  const maxRadius =
    Math.hypot(Math.max(x, viewportWidth - x), Math.max(y, viewportHeight - y)) + 2;

  const overlay = document.createElement("div");
  overlay.className = "theme-switch-reveal-overlay";
  overlay.style.backgroundColor = previousBackground;
  document.body.appendChild(overlay);
  activeThemeRevealOverlay = overlay;

  const applyMask = (radius: number) => {
    const mask = `radial-gradient(circle ${radius}px at ${x}px ${y}px, transparent ${radius}px, #000 ${radius}px)`;
    overlay.style.maskImage = mask;
    overlay.style.webkitMaskImage = mask;
  };

  applyMask(0);
  const start = performance.now();

  const frame = (now: number) => {
    if (!activeThemeRevealOverlay) return;
    const t = Math.min(1, (now - start) / THEME_REVEAL_DURATION_MS);
    const eased = 1 - (1 - t) ** 3;
    applyMask(eased * maxRadius);
    if (t < 1) {
      activeThemeRevealRaf = requestAnimationFrame(frame);
    } else {
      cancelActiveThemeReveal();
    }
  };

  activeThemeRevealRaf = requestAnimationFrame(frame);
}

function beginColorFade() {
  if (shouldReduceMotion()) return;
  const root = document.documentElement;
  if (activeThemeColorFadeTimer !== null) {
    window.clearTimeout(activeThemeColorFadeTimer);
  }
  root.classList.add("theme-color-transition");
  activeThemeColorFadeTimer = window.setTimeout(() => {
    root.classList.remove("theme-color-transition");
    activeThemeColorFadeTimer = null;
  }, THEME_COLOR_FADE_DURATION_MS);
}

function isCustomPresetId(id: string): boolean {
  return id.startsWith("custom-");
}

function editPalette(state: PersistedThemeStateV2, variant: ThemeVariant, patch: Partial<ThemePalette>): PersistedThemeStateV2 {
  const current = state.workingPalettes[variant];
  if ((Object.keys(patch) as (keyof ThemePalette)[]).every(key => current[key] === patch[key])) return state;
  const palette = { ...current, ...patch };
  const match = [...BUILTIN_PRESETS, ...state.customPresets].find(preset => {
    const source = preset.variants[variant];
    if (!source) return false;
    const keys = Object.keys({ ...palette, ...source }) as (keyof ThemePalette)[];
    return keys.every(key => palette[key] === source[key]);
  });
  return {
    ...state,
    workingPalettes: { ...state.workingPalettes, [variant]: palette },
    selectedPresetIds: { ...state.selectedPresetIds, [variant]: match?.id ?? `custom-${variant}` },
  };
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<PersistedThemeStateV2>(() => loadThemeState());
  const stateRef = useRef(state);
  const [systemIsDark, setSystemIsDark] = useState<boolean>(
    () => window.matchMedia("(prefers-color-scheme: dark)").matches,
  );
  const channelRef = useRef<BroadcastChannel | null>(null);

  useEffect(() => {
    stateRef.current = state;
  }, [state]);

  const activeVariant: ThemeVariant = useMemo(() => {
    if (state.mode === "light") return "light";
    if (state.mode === "dark") return "dark";
    return systemIsDark ? "dark" : "light";
  }, [state.mode, systemIsDark]);

  const activePalette = state.workingPalettes[activeVariant];

  const appearance = useMemo(
    () => resolveThemeAppearance(activePalette, state.preferences),
    [activePalette, state.preferences],
  );
  const { translucentSidebar } = appearance;
  useEffect(() => {
    applyTokens(paletteToTokens(activePalette), appearance, activeVariant === "dark");
  }, [activePalette, activeVariant, appearance]);

  useEffect(() => {
    const translucentWindow = applyThemeBackground({ ...state.preferences, translucentSidebar }, activePalette);
    void setWindowTranslucent(translucentWindow);
  }, [state.preferences.backgroundImage, state.preferences.backgroundStrength, translucentSidebar, activePalette]);

  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const handler = (e: MediaQueryListEvent) => setSystemIsDark(e.matches);
    mq.addEventListener("change", handler);
    return () => mq.removeEventListener("change", handler);
  }, []);

  useEffect(() => {
    if (typeof BroadcastChannel === "undefined") return;
    const ch = new BroadcastChannel(THEME_BROADCAST_CHANNEL);
    channelRef.current = ch;
    ch.onmessage = (ev) => {
      const incoming = ev.data as PersistedThemeStateV2 | undefined;
      if (
        incoming &&
        incoming.schemaVersion === 2 &&
        (incoming.revision ?? 0) > (stateRef.current.revision ?? 0)
      ) {
        setState(migrateThemeState(incoming));
      }
    };
    return () => {
      ch.close();
      channelRef.current = null;
    };
  }, []);

  useEffect(() => {
    const handler = (e: StorageEvent) => {
      if (e.key !== THEME_STORAGE_KEY || !e.newValue) return;
      try {
        const next = JSON.parse(e.newValue) as PersistedThemeStateV2;
        if (
          next.schemaVersion === 2 &&
          (next.revision ?? 0) > (stateRef.current.revision ?? 0)
        ) {
          setState(migrateThemeState(next));
        }
      } catch {
        // ignore
      }
    };
    window.addEventListener("storage", handler);
    return () => window.removeEventListener("storage", handler);
  }, []);

  const commit = useCallback((next: PersistedThemeStateV2) => {
    const withRevision: PersistedThemeStateV2 = {
      ...next,
      revision: (stateRef.current.revision ?? 0) + 1,
    };
    saveThemeState(withRevision);
    stateRef.current = withRevision;
    setState(withRevision);
    channelRef.current?.postMessage(withRevision);
  }, []);

  const setMode = useCallback(
    (mode: ThemeMode, origin?: ThemeSwitchOrigin) => {
      const current = stateRef.current;
      if (current.mode === mode) return;
      const prevVariant: ThemeVariant =
        current.mode === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : current.mode;
      const nextVariant: ThemeVariant =
        mode === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : mode;
      const next = { ...current, mode };
      if (origin && prevVariant !== nextVariant) {
        const previousBackground = current.workingPalettes[prevVariant].background;
        playThemeReveal(origin, previousBackground, () => {
          beginColorFade();
          commit(next);
        });
      } else {
        commit(next);
      }
    },
    [commit],
  );

  const selectPreset = useCallback(
    (variant: ThemeVariant, presetId: string) => {
      const current = stateRef.current;
      const preset =
        getPresetById(presetId) ??
        current.customPresets.find((p) => p.id === presetId);
      if (!preset) return;
      const palette = preset.variants[variant];
      if (!palette) return;
      const next: PersistedThemeStateV2 = {
        ...current,
        selectedPresetIds: { ...current.selectedPresetIds, [variant]: presetId },
        workingPalettes: {
          ...current.workingPalettes,
          [variant]: { ...palette },
        },
      };
      const other = variant === "dark" ? "light" : "dark";
      if (!current.preferences.separateThemeModes && preset.variants[other]) {
        next.selectedPresetIds[other] = presetId;
        next.workingPalettes[other] = { ...preset.variants[other] };
      }
      // Only run the color fade when the visible variant is affected.
      const currentVariant: ThemeVariant =
        current.mode === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : current.mode;
      if (currentVariant === variant || next.workingPalettes[currentVariant] !== current.workingPalettes[currentVariant]) {
        beginColorFade();
      }
      commit(next);
    },
    [commit],
  );

  const updateWorkingPalette = useCallback(
    (variant: ThemeVariant, patch: Partial<ThemePalette>) => {
      const current = stateRef.current;
      let next = editPalette(current, variant, patch);
      if (!current.preferences.separateThemeModes) {
        // Keep light and dark surfaces readable. Only share edits that make sense in both.
        const linked = { ...patch };
        delete linked.foreground;
        delete linked.background;
        next = editPalette(next, variant === "light" ? "dark" : "light", linked);
      }
      if (next !== current) commit(next);
    },
    [commit],
  );

  const resetAdvanced = useCallback(() => {
    const current = stateRef.current;
    const defaults = defaultV2State();
    const { backgroundImage, backgroundStrength, uiFont, composerGarden } = current.preferences;
    let next = { ...current, preferences: { ...defaults.preferences, backgroundImage, backgroundStrength, uiFont, composerGarden } };
    for (const variant of ["light", "dark"] as const) {
      const { contrast, opaqueWindows, codeFont } = defaults.workingPalettes[variant];
      next = editPalette(next, variant, { contrast, opaqueWindows, codeFont });
    }
    commit(next);
  }, [commit]);

  const saveWorkingPalette = useCallback(
    (variant: ThemeVariant, name: string): string => {
      const current = stateRef.current;
      const id = `custom-${variant}-${Date.now().toString(36)}`;
      const now = new Date().toISOString();
      const newPreset: ThemePreset = {
        id,
        name: name.trim() || `Custom ${variant}`,
        source: "custom",
        variants: { [variant]: { ...current.workingPalettes[variant] } },
        createdAt: now,
        updatedAt: now,
      };
      const next: PersistedThemeStateV2 = {
        ...current,
        customPresets: [...current.customPresets, newPreset],
        selectedPresetIds: { ...current.selectedPresetIds, [variant]: id },
      };
      commit(next);
      return id;
    },
    [commit],
  );

  const renameCustomPreset = useCallback(
    (id: string, name: string) => {
      const current = stateRef.current;
      const trimmed = name.trim();
      if (!trimmed) return;
      const next: PersistedThemeStateV2 = {
        ...current,
        customPresets: current.customPresets.map((p) =>
          p.id === id
            ? { ...p, name: trimmed, updatedAt: new Date().toISOString() }
            : p,
        ),
      };
      commit(next);
    },
    [commit],
  );

  const deleteCustomPreset = useCallback(
    (id: string) => {
      const current = stateRef.current;
      const next: PersistedThemeStateV2 = {
        ...current,
        customPresets: current.customPresets.filter((p) => p.id !== id),
      };
      // If the deleted preset was selected, fall back to codex default.
      (["light", "dark"] as ThemeVariant[]).forEach((v) => {
        if (next.selectedPresetIds[v] === id) {
          next.selectedPresetIds = { ...next.selectedPresetIds, [v]: "codex" };
          const codex = getPresetById("codex")!;
          next.workingPalettes = {
            ...next.workingPalettes,
            [v]: { ...codex.variants[v]! },
          };
        }
      });
      commit(next);
    },
    [commit],
  );

  const updatePreferences = useCallback(
    (patch: Partial<ThemePreferences>) => {
      const current = stateRef.current;
      const next: PersistedThemeStateV2 = {
        ...current,
        preferences: { ...current.preferences, ...patch },
      };
      commit(next);
    },
    [commit],
  );

  const exportTheme = useCallback((variant: ThemeVariant): string => {
    const current = stateRef.current;
    const palette = current.workingPalettes[variant];
    const selectedId = current.selectedPresetIds[variant];
    const presetName =
      getPresetById(selectedId)?.name ??
      current.customPresets.find((p) => p.id === selectedId)?.name ??
      (variant === "dark" ? "Dark Theme" : "Light Theme");
    return encodeThemeShare({
      schemaVersion: 1,
      name: presetName,
      variant,
      palette,
    });
  }, []);

  const importTheme = useCallback(
    (value: string): ThemeImportResult => {
      const parsed = decodeThemeShare(value);
      if (!parsed.ok || !parsed.payload) {
        return { ok: false, error: parsed.error };
      }
      const current = stateRef.current;
      const existingNames = new Set(
        current.customPresets.map((p) => p.name.toLowerCase()),
      );
      let name = parsed.payload.name;
      let suffix = 2;
      while (existingNames.has(name.toLowerCase())) {
        name = `${parsed.payload.name} ${suffix++}`;
      }
      const id = `custom-${parsed.payload.variant}-${Date.now().toString(36)}`;
      const now = new Date().toISOString();
      const preset: ThemePreset = {
        id,
        name,
        source: "imported",
        variants: { [parsed.payload.variant]: { ...parsed.payload.palette } },
        createdAt: now,
        updatedAt: now,
      };
      const next: PersistedThemeStateV2 = {
        ...current,
        customPresets: [...current.customPresets, preset],
      };
      commit(next);
      return { ok: true, presetId: id, variant: parsed.payload.variant };
    },
    [commit],
  );

  const availablePresets = useMemo<ThemePreset[]>(() => {
    const all = [...BUILTIN_PRESETS, ...state.customPresets];
    return all.filter((p) => p.variants[activeVariant]);
  }, [state.customPresets, activeVariant]);

  const currentPresetId = state.selectedPresetIds[activeVariant];
  const isCustom = isCustomPresetId(currentPresetId);

  const value: ThemeContextValue = {
    state,
    activeVariant,
    activeIsDark: activeVariant === "dark",
    activePalette,
    availablePresets,
    currentPresetId,
    isCustom,
    setMode,
    selectPreset,
    updateWorkingPalette,
    saveWorkingPalette,
    renameCustomPreset,
    deleteCustomPreset,
    updatePreferences,
    resetAdvanced,
    exportTheme,
    importTheme,
  };

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

// Standalone composers outside the desktop theme provider retain the usage ring.
export function useComposerGarden() {
  const theme = useContext(ThemeContext);
  return { garden: theme?.state.preferences.composerGarden ?? "off", dark: theme?.activeIsDark ?? false };
}

export function useThemeContext(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useThemeContext must be used within ThemeProvider");
  return ctx;
}
