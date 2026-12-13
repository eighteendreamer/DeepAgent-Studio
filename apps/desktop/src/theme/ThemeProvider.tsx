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
import { flushSync } from "react-dom";
import { BUILTIN_PRESETS, getPresetById } from "./themePresets";
import { loadThemeState, migrateThemeState, saveThemeState } from "./themeStorage";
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
  exportTheme: (variant: ThemeVariant) => string;
  importTheme: (value: string) => ThemeImportResult;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

const THEME_COLOR_FADE_DURATION_MS = 180;
let activeThemeColorFadeTimer: number | null = null;

// Liquid Glass theme demo: https://liquidglass.onemorethink.dev/docs/sweep
const THEME_SWEEP = {
  look: "band" as const,
  gather: 620, hold: 1, strike: 1, snap: 440, release: 220, run: 2700,
  tight: 28, curve: 0.12, alpha: 1.1, brightness: 1.15, dim: 1.15,
  swell: 0.15, tones: 0, soft: 1.2, dusk: 0.09,
};
const THEME_SWEEP_PALETTES = {
  dark: { a: [0.6845, 0.4668, 0.5485], b: [0.3523, 0.3275, 0.4449], c: [0.5, 0.5, 0.5], d: [0.8777, 0.2144, 0.525] },
  light: { a: [0.2145, 0.5587, 0.8347], b: [0.258, 0.2285, 0.173], c: [0.5, 0.5, 0.5], d: [0.3511, 0.9302, 0.6401] },
};

function beginColorFade() {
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

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<PersistedThemeStateV2>(() => loadThemeState());
  const stateRef = useRef(state);
  const modeRequest = useRef(0);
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

  const { uiFont, codeFont, translucentSidebar } = resolveThemeAppearance(activePalette, state.preferences);

  useEffect(() => {
    applyTokens(paletteToTokens(activePalette), { uiFont, codeFont }, activeVariant === "dark");
  }, [activePalette, activeVariant, uiFont, codeFont]);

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
      const request = ++modeRequest.current;
      const current = stateRef.current;
      if (current.mode === mode) return;
      const system = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
      const previous = current.mode === "system" ? system : current.mode;
      const next = mode === "system" ? system : mode;
      const apply = () => {
        if (request === modeRequest.current) commit({ ...stateRef.current, mode });
      };
      if (!origin || previous === next || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        apply();
        return;
      }
      void import("../components/liquid-glass/glass-sweep").then(({ sweepPage }) => {
        if (request !== modeRequest.current) return;
        if (!sweepPage({
          at: origin,
          from: "top",
          colors: null,
          tune: { ...THEME_SWEEP, palette: THEME_SWEEP_PALETTES[next] },
          work: Promise.resolve(),
          change: () => flushSync(apply),
        })) apply();
      }).catch(apply);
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
      // Only run the color fade when the visible variant is affected.
      const currentVariant: ThemeVariant =
        current.mode === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : current.mode;
      if (currentVariant === variant) {
        beginColorFade();
      }
      commit(next);
    },
    [commit],
  );

  const updateWorkingPalette = useCallback(
    (variant: ThemeVariant, patch: Partial<ThemePalette>) => {
      const current = stateRef.current;
      const nextPalette = { ...current.workingPalettes[variant], ...patch };
      const currentId = current.selectedPresetIds[variant];
      const preset =
        getPresetById(currentId) ??
        current.customPresets.find((p) => p.id === currentId);
      const source = preset?.variants[variant];
      const isSame =
        source &&
        (Object.keys(nextPalette) as Array<keyof ThemePalette>).every(
          (k) => nextPalette[k] === source[k],
        );
      const nextId = isSame ? currentId : `custom-${variant}`;
      const next: PersistedThemeStateV2 = {
        ...current,
        workingPalettes: { ...current.workingPalettes, [variant]: nextPalette },
        selectedPresetIds: {
          ...current.selectedPresetIds,
          [variant]: nextId,
        },
      };
      commit(next);
    },
    [commit],
  );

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
    exportTheme,
    importTheme,
  };

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useThemeContext(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useThemeContext must be used within ThemeProvider");
  return ctx;
}
