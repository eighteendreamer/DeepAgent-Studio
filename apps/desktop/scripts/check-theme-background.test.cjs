const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

const image = { dataUrl: "data:image/webp;base64,UklGRg==", name: "wallpaper.webp" };
const plain = value => JSON.parse(JSON.stringify(value));

test("the main native window permits the sidebar material to show through the webview", () => {
  const config = JSON.parse(fs.readFileSync(
    path.resolve(__dirname, "../src-tauri/tauri.conf.json"), "utf8",
  ));
  const main = config.app.windows.find(window => window.label === "main");
  assert.equal(main.transparent, true,
    "Mica requires a transparent native window, even when CSS backgrounds are transparent");
});

test("wallpaper translations coexist with the theme background color label", () => {
  for (const language of ["zh", "en"]) {
    const appearance = JSON.parse(fs.readFileSync(
      path.resolve(__dirname, `../src/locales/${language}.json`), "utf8",
    )).settings.appearance;
    assert.equal(typeof appearance.background, "string");
    for (const key of ["title", "description", "empty", "upload", "replace", "remove", "strength", "strengthHint"]) {
      assert.equal(typeof appearance.wallpaper[key], "string", `${language}: ${key}`);
    }
  }
});

function host(options = {}) {
  const values = new Map(), properties = new Map(), classes = new Set();
  const revoked = [], dimensions = [], states = [], posted = [], effects = [], listeners = {};
  let urls = 0, encodes = 0, quotaFailure = false;
  const root = {
    style: { getPropertyValue: key => properties.get(key) ?? "", setProperty: (key, value) => properties.set(key, value), removeProperty: key => properties.delete(key) },
    classList: {
      add: key => classes.add(key), remove: key => classes.delete(key), contains: key => classes.has(key),
      toggle(key, enabled) { if (enabled) classes.add(key); else classes.delete(key); },
    },
  };
  const createCanvas = () => {
    const canvas = { width: 0, height: 0,
      getContext: () => ({
        drawImage() { dimensions.push([canvas.width, canvas.height]); },
        getImageData(x, y, w, h) {
          assert.deepEqual([x, y, w, h], [0, 0, 64, 64]);
          return { data: options.samplePixels ?? new Uint8ClampedArray([0, 0, 0, 255, 255, 255, 255, 255]) };
        },
      }),
      toDataURL() { return ++encodes < (options.fitsOnAttempt ?? 1) ? image.dataUrl + "A".repeat(1_048_576) : image.dataUrl; },
    };
    return canvas;
  };
  const globals = {
    console, TextEncoder, TextDecoder, btoa, atob, URLSearchParams,
    localStorage: {
      getItem: key => values.get(key) ?? null,
      setItem(key, value) { if (quotaFailure) throw new Error("QuotaExceededError"); values.set(key, value); },
    },
    document: { documentElement: root, createElement: tag => {
      assert.equal(tag, "canvas"); return createCanvas();
    } },
    window: {
      location: { hash: options.hash ?? "" },
      matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
      addEventListener: (name, handler) => { listeners[name] = handler; }, removeEventListener() {},
      setTimeout: () => 1, clearTimeout() {},
    },
    BroadcastChannel: class {
      constructor() { channels.push(this); }
      postMessage(value) { posted.push(value); }
      close() {}
    },
    URL: { createObjectURL() { urls++; return "blob:fixture"; }, revokeObjectURL(url) { revoked.push(url); } },
    Image: class {
      naturalWidth = options.width ?? 3200;
      naturalHeight = options.height ?? 1800;
      set src(_value) { if (options.decodeFailure) this.onerror(); else this.onload(); }
    },
  };
  const channels = [], cache = new Map(), nativeMaterial = [];
  const react = {
    createContext: () => ({ Provider: "Provider" }),
    useState(value) { return [typeof value === "function" ? value() : value, value => states.push(value)]; },
    useRef: value => ({ current: value }), useMemo: fn => fn(), useCallback: fn => fn,
    useEffect: fn => effects.push(fn),
  };
  function load(relative) {
    const filename = path.resolve(__dirname, "../src/theme", relative);
    if (cache.has(filename)) return cache.get(filename).exports;
    const module = { exports: {} }; cache.set(filename, module);
    const source = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
    }).outputText;
    vm.runInNewContext(source, { ...globals, module, exports: module.exports, require(name) {
      if (name === "react") return react;
      if (name === "react/jsx-runtime") return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
      if (name.endsWith(".css")) return {};
      if (name === "../components/settings/interactionPreferences") return load(name + ".ts");
      if (name === "../api") return { setWindowTranslucent: async enable => { nativeMaterial.push(enable); } };
      assert.ok(name.startsWith("./"), `Unexpected dependency: ${name}`);
      return load(name.replace("./", "") + ".ts");
    } }, { filename });
    return module.exports;
  }
  return { load, values, properties, classes, dimensions, revoked, states, posted, channels, listeners, nativeMaterial,
    flushEffects: () => effects.splice(0).map(fn => fn()),
    get urls() { return urls; }, set quotaFailure(value) { quotaFailure = value; },
  };
}

test("old theme preferences gain background defaults without losing palettes or changing the input", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const old = plain(storage.defaultV2State());
  delete old.preferences.backgroundImage; delete old.preferences.backgroundStrength;
  old.preferences.uiFont = "Inter";
  const next = storage.migrateThemeState(old);
  assert.equal(next.preferences.backgroundImage, null);
  assert.equal(next.preferences.backgroundStrength, 15);
  assert.equal(next.preferences.uiFont, "inter");
  assert.deepEqual(plain(next.workingPalettes), old.workingPalettes);
  assert.equal("backgroundImage" in old.preferences, false);
});

test("old font lists migrate to bundled choices and unknown fonts fall back to System", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const old = plain(storage.defaultV2State());
  old.preferences.uiFont = 'Inter, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto';
  old.preferences.codeFont = '"JetBrains Mono", Consolas, monospace';
  assert.equal(storage.migrateThemeState(old).preferences.uiFont, "system");
  assert.equal(storage.migrateThemeState(old).preferences.codeFont, "jetbrains-mono");

  old.preferences.uiFont = "Local Font That Is Not Bundled";
  old.preferences.codeFont = { unexpected: true };
  assert.equal(storage.migrateThemeState(old).preferences.uiFont, "system");
  assert.equal(storage.migrateThemeState(old).preferences.codeFont, "system");

  h.values.set("codex-theme-config", JSON.stringify({ light: { uiFont: "Source Han Sans SC", codeFont: "Fira Code" } }));
  assert.equal(storage.loadThemeState().preferences.uiFont, "source-han-sans");
  assert.equal(storage.loadThemeState().preferences.codeFont, "fira-code");
});

test("saved font selections are reapplied at startup without changing the active palette", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const initial = storage.defaultV2State();
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  context.updatePreferences({ uiFont: "source-han-sans", codeFont: "cascadia-mono" });
  assert.deepEqual(plain(storage.loadThemeState().workingPalettes), plain(initial.workingPalettes));
  h.load("themeBootstrap.ts").bootstrapTheme();
  assert.match(h.properties.get("--ui-font"), /^"DeepAgent Source Han Sans CN",/);
  assert.match(h.properties.get("--code-font"), /^"DeepAgent Cascadia Mono",/);
});

const oldCodexPalettes = {
  light: { accent: "#339CFF", accentHover: "#2563EB", background: "#FFFFFF",
    sidebar: "#F9F8F6", elevated: "#FFFFFF", foreground: "#1F2937",
    foregroundMuted: "#6B7280", border: "#E5E7EB", hover: "#F3F4F6",
    selection: "#DBEAFE", contrast: 45 },
  dark: { accent: "#339CFF", accentHover: "#60A5FA", background: "#000000",
    sidebar: "#121212", elevated: "#1A1A1A", foreground: "#F9FAFB",
    foregroundMuted: "#9CA3AF", border: "#27272A", hover: "#1F1F23",
    selection: "#1E3A8A", contrast: 50 },
};

const codexReference = {
  light: { accent: "#339CFF", background: "#FFFFFF", foreground: "#1A1C1F",
    contrast: 45, opaqueWindows: false, codeThemeId: "codex",
    diffAdded: "#00A240", diffRemoved: "#BA2623", skill: "#924FF7" },
  dark: { accent: "#0485F7", background: "#18181B", foreground: "#FCFCFC",
    contrast: 50, opaqueWindows: true, codeThemeId: "vercel", uiFont: "geist",
    codeFont: "geist-mono", diffAdded: "#00AD3A", diffRemoved: "#F13342", skill: "#AD7BF9" },
};

test("fresh and previously saved Codex selections use the requested colors and appearance", () => {
  for (const variant of ["light", "dark"]) {
    const h = host(), storage = h.load("themeStorage.ts");
    const fresh = storage.defaultV2State();
    assert.equal(fresh.selectedPresetIds[variant], "codex");
    storage.saveThemeState({ ...fresh, mode: variant, workingPalettes: oldCodexPalettes });
    const loaded = storage.loadThemeState();
    assert.deepEqual(plain(loaded.workingPalettes), plain(fresh.workingPalettes));
    for (const [key, value] of Object.entries(codexReference[variant])) {
      assert.equal(loaded.workingPalettes[variant][key], value, `${variant}: ${key}`);
    }
    h.load("themeBootstrap.ts").bootstrapTheme();
    assert.equal(h.classes.has("theme-translucent-sidebar"), variant === "light");
    assert.equal(h.properties.get("--theme-bg"), codexReference[variant].background);
    assert.equal(h.properties.get("--theme-diff-added"), codexReference[variant].diffAdded);
    assert.equal(h.properties.get("--theme-skill"), codexReference[variant].skill);
    if (variant === "dark") {
      assert.match(h.properties.get("--ui-font"), /^"DeepAgent Geist", "DeepAgent Inter",/);
      assert.match(h.properties.get("--code-font"), /^"DeepAgent Geist Mono",/);
    } else {
      const { fontStack } = h.load("themeFonts.ts");
      assert.equal(h.properties.get("--ui-font"), fontStack("ui", "system"));
      assert.equal(h.properties.get("--code-font"), fontStack("code", "system"));
    }
    h.load("ThemeProvider.tsx").ThemeProvider({ children: null });
    h.flushEffects();
    assert.deepEqual(h.nativeMaterial, [variant === "light"]);
  }
});

test("Codex refresh preserves custom selections, font preferences and wallpaper", () => {
  const h = host(), storage = h.load("themeStorage.ts"), old = storage.defaultV2State();
  const custom = { ...oldCodexPalettes.dark, background: "#1F1F1F" };
  old.workingPalettes = { ...oldCodexPalettes, dark: custom };
  old.selectedPresetIds.dark = "custom-dark";
  old.preferences.backgroundImage = image;
  old.preferences.uiFont = "inter";
  storage.saveThemeState(old);
  const loaded = storage.loadThemeState();
  assert.deepEqual(plain(loaded.workingPalettes.dark), custom);
  assert.equal(loaded.selectedPresetIds.dark, "custom-dark");
  assert.deepEqual(plain(loaded.preferences), plain(old.preferences));
  assert.equal(loaded.workingPalettes.light.foreground, codexReference.light.foreground);
});

test("shared custom palettes retain the Codex appearance they were based on", () => {
  const h = host(), { encodeThemeShare, decodeThemeShare } = h.load("themeShare.ts");
  const palette = h.load("themeStorage.ts").defaultV2State().workingPalettes.dark;
  const share = { schemaVersion: 1, name: "My dark theme", variant: "dark", palette };
  assert.deepEqual(plain(decodeThemeShare(encodeThemeShare(share))), { ok: true, payload: plain(share) });
});

test("Codex keeps its dark surfaces distinct and full-access warnings readable in both modes", () => {
  const h = host();
  const { workingPalettes } = h.load("themeStorage.ts").defaultV2State();
  const { paletteToTokens } = h.load("themeTokens.ts");
  const { contrastRatio, mixHex } = h.load("colorUtils.ts");
  const { sidebar, background, elevated } = workingPalettes.dark;
  assert.deepEqual([sidebar, background, elevated], ["#060607", "#18181B", "#232325"]);
  for (const mode of ["dark", "light"]) {
    const t = paletteToTokens(workingPalettes[mode]);
    assert.equal(t["--theme-warning-text"], mode === "dark" ? "#FF9F43" : "#AD4200");
    const menuHover = mixHex(t["--theme-elevated"], t["--theme-fg"], 0.05);
    for (const surface of [t["--theme-bg"], t["--theme-elevated"], t["--theme-hover"], menuHover]) {
      for (const ink of ["--theme-fg", "--theme-text-secondary", "--theme-warning-text"]) {
        assert.ok(contrastRatio(t[ink], surface) >= 4.5, `${mode} ${ink} on ${surface}`);
      }
    }
  }
});

test("additional palettes have distinct surfaces and readable text after token derivation", () => {
  const h = host(), presets = h.load("themePresets.ts");
  const { paletteToTokens } = h.load("themeTokens.ts");
  const { contrastRatio } = h.load("colorUtils.ts");
  const ids = ["graphite", "paper", "mist-blue", "pine", "dusk-violet", "amber"];
  const lowContrast = [];
  for (const variant of ["light", "dark"]) {
    const backgrounds = new Set();
    for (const id of ids) {
      const preset = presets.getPresetById(id);
      assert.ok(preset?.variants[variant], `${id}/${variant}`);
      const tokens = paletteToTokens(preset.variants[variant]);
      backgrounds.add(tokens["--theme-bg"]);
      assert.equal(new Set([tokens["--theme-bg"], tokens["--theme-sidebar"], tokens["--theme-elevated"]]).size, 3);
      for (const surface of ["--theme-bg", "--theme-sidebar", "--theme-elevated", "--theme-selection"]) {
        for (const foreground of ["--theme-fg", "--theme-text-secondary"]) {
          const ratio = contrastRatio(tokens[foreground], tokens[surface]);
          if (ratio < 4.5) lowContrast.push(`${id}/${variant}: ${foreground} on ${surface} (${ratio.toFixed(2)})`);
        }
      }
      assert.ok(contrastRatio(tokens["--theme-accent"], tokens["--theme-selection"]) >= 4.5,
        `${id}/${variant}: selected text`);
    }
    assert.equal(backgrounds.size, ids.length);
  }
  assert.deepEqual(lowContrast, []);
  for (const id of ["absolutely", "ayu", "catppuccin", "dracula", "everforest", "github", "gruvbox", "linear", "notion", "one"]) {
    assert.ok(presets.getPresetById(id), `${id} is still available`);
  }
});

test("selecting an additional preset persists per mode and returns to Codex without migration", () => {
  const h = host(), storage = h.load("themeStorage.ts"), presets = h.load("themePresets.ts");
  const initial = storage.defaultV2State();
  initial.customPresets = [{ id: "custom-existing", name: "Existing", source: "custom",
    variants: { light: { ...initial.workingPalettes.light, accent: "#123456" } } }];
  storage.saveThemeState(initial);
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  context.selectPreset("light", "paper");
  context.selectPreset("dark", "mist-blue");
  let loaded = storage.loadThemeState();
  assert.deepEqual(plain(loaded.selectedPresetIds), { light: "paper", dark: "mist-blue" });
  assert.deepEqual(plain(loaded.workingPalettes.light), plain(presets.getPresetById("paper").variants.light));
  assert.deepEqual(plain(loaded.workingPalettes.dark), plain(presets.getPresetById("mist-blue").variants.dark));
  assert.deepEqual(plain(loaded.preferences), plain(initial.preferences));
  assert.deepEqual(plain(loaded.customPresets), plain(initial.customPresets));
  context.selectPreset("light", "codex");
  loaded = storage.loadThemeState();
  assert.deepEqual(plain(loaded.workingPalettes.light), plain(initial.workingPalettes.light));
  assert.equal(loaded.selectedPresetIds.dark, "mist-blue");
});

test("persisted images admit bounded raster data only and strength has a finite range", () => {
  const background = host().load("themeBackground.ts");
  for (const value of [null, {}, { dataUrl: "https://example.com/image.png" },
    { dataUrl: 'data:image/svg+xml;base64,PHN2Zz4=' },
    { dataUrl: image.dataUrl + 'A'.repeat(background.MAX_BACKGROUND_DATA_URL_LENGTH) }]) {
    assert.equal(background.normalizeBackgroundImage(value), null);
  }
  assert.deepEqual(plain(background.normalizeBackgroundImage(image)), image);
  assert.equal(background.normalizeBackgroundStrength(-12), 0);
  assert.equal(background.normalizeBackgroundStrength(150), 100);
  assert.equal(background.normalizeBackgroundStrength(NaN), 15);
});

test("the legacy transparency field inverts once, clamps, and preserves the stored image", () => {
  const storage = host().load("themeStorage.ts");
  const old = storage.defaultV2State();
  delete old.preferences.backgroundStrength;
  old.preferences.backgroundImage = image;
  for (const [transparency, strength] of [[75, 25], [0, 100], [100, 0]]) {
    old.preferences.backgroundTransparency = transparency;
    const next = storage.migrateThemeState(old);
    assert.equal(next.preferences.backgroundStrength, strength);
    assert.equal("backgroundTransparency" in next.preferences, false);
    assert.deepEqual(plain(next.preferences.backgroundImage), image);
    assert.deepEqual(plain(storage.migrateThemeState(next)), plain(next));
  }
});

test("full wallpaper opacity leaves contrast protection on text surfaces only", () => {
  const h = host(), background = h.load("themeBackground.ts");
  const state = h.load("themeStorage.ts").defaultV2State();
  const preferences = { ...state.preferences, backgroundImage: image, backgroundStrength: 100 };
  for (const palette of Object.values(state.workingPalettes)) {
    assert.equal(background.applyThemeBackground(preferences, palette), false);
    assert.ok(h.classes.has("theme-custom-background"));
    assert.equal(h.properties.get("--app-wallpaper-opacity"), "1");
    assert.equal(h.properties.has("opacity"), false);
    assert.ok(Number(h.properties.get("--app-wallpaper-text-shade")) > 0);
  }
  const palette = state.workingPalettes.light;
  assert.equal(background.applyThemeBackground({ ...preferences, backgroundStrength: 0 }, palette), true);
  assert.equal(h.properties.get("--app-wallpaper-opacity"), "0");
  assert.ok(!h.classes.has("theme-custom-background"));
  assert.ok(h.classes.has("theme-translucent-sidebar"));
  assert.ok(h.properties.has("--app-background-image"), "zero strength keeps the selected image");
  background.previewWallpaperOpacity(0.15, background.wallpaperTextExposure(image, palette));
  assert.ok(h.classes.has("theme-custom-background"));
  assert.equal(h.properties.get("--app-wallpaper-opacity"), "0.15");
  assert.equal(background.applyThemeBackground({ ...preferences, backgroundImage: null }, palette), true);
  background.previewWallpaperOpacity(1, 1);
  assert.ok(!h.classes.has("theme-custom-background"));
  assert.equal(h.properties.has("--app-background-image"), false);
});

test("sampled extreme pixels determine the minimum local shade in light and dark themes", async () => {
  const h = host({ samplePixels: new Uint8ClampedArray([0, 0, 0, 255, 255, 255, 255, 0]) });
  const background = h.load("themeBackground.ts");
  const { relativeLuminance } = h.load("colorUtils.ts");
  const sampled = await background.prepareBackgroundImage({ type: "image/png", size: 100 });
  assert.equal(sampled.contrastSample.maxLuminance, 0, "transparent white does not contribute");
  assert.equal(background.wallpaperTextExposure(sampled, { background: "#000", foreground: "#fff" }), 1);
  assert.equal(background.wallpaperTextExposure(sampled, { background: "#fff", foreground: "#888" }), 0);
  for (const dark of [false, true]) {
    const palette = dark ? { background: "#000", foreground: "#fff" } : { background: "#fff", foreground: "#000" };
    const limit = background.wallpaperTextExposure(image, palette);
    assert.ok(limit > 0 && limit < 1);
    for (const opacity of [0.15, 0.75, 1]) {
      const exposed = opacity * (1 - background.wallpaperTextShade(opacity, limit));
      const c = (dark ? exposed : 1 - exposed) * 255;
      const luminance = relativeLuminance({ r: c, g: c, b: c });
      const contrast = dark ? 1.05 / (luminance + 0.05) : (luminance + 0.05) / 0.05;
      assert.ok(contrast >= 4.5, `contrast ${contrast} at opacity ${opacity} in ${dark ? "dark" : "light"}`);
    }
  }
});

test("dimmed wallpaper retains readable text even when the original image is entirely bright", () => {
  const h = host(), background = h.load("themeBackground.ts");
  const { relativeLuminance } = h.load("colorUtils.ts");
  const bright = { ...image, contrastSample: { minLuminance: 1, maxLuminance: 1,
    minRgb: { r: 255, g: 255, b: 255 }, maxRgb: { r: 255, g: 255, b: 255 } } };
  const light = { background: "#fff", foreground: "#000" };
  assert.equal(background.wallpaperTextExposure(bright, light, 1), 1);
  assert.ok(background.wallpaperTextExposure(bright, light, 0.29) < 1,
    "dimming can turn a safe white image into an unsafe dark backdrop for black text");
  for (const dark of [false, true]) {
    const palette = dark ? { background: "#000", foreground: "#fff" } : light;
    for (const opacity of [0, 0.15, 0.29, 0.5, 0.75, 1]) {
      const exposure = background.wallpaperTextExposure(bright, palette, opacity);
      const shade = background.wallpaperTextShade(opacity, exposure);
      const base = dark ? 0 : 255;
      const value = base + (255 * opacity - base) * opacity * (1 - shade);
      const luminance = relativeLuminance({ r: value, g: value, b: value });
      const contrast = dark ? 1.05 / (luminance + 0.05) : (luminance + 0.05) / 0.05;
      assert.ok(contrast >= 4.5, `dimmed contrast ${contrast} at strength ${opacity}`);
      const preferences = { ...h.load("themeStorage.ts").defaultV2State().preferences,
        backgroundImage: bright, backgroundStrength: opacity * 100 };
      background.applyThemeBackground(preferences, palette);
      assert.equal(Number(h.properties.get("--app-wallpaper-text-shade")), shade);
    }
  }
});

test("the canvas window ignores wallpaper without changing the shared saved preference", () => {
  const h = host({ hash: "#window=canvas" });
  const preferences = { ...h.load("themeStorage.ts").defaultV2State().preferences, backgroundImage: image };
  assert.equal(h.load("themeBackground.ts").applyThemeBackground(preferences, h.load("themeStorage.ts").defaultV2State().workingPalettes.light), false);
  assert.ok(!h.classes.has("theme-custom-background"));
  assert.ok(!h.classes.has("theme-translucent-sidebar"));
  assert.equal(h.properties.has("--app-background-image"), false);
  assert.deepEqual(plain(preferences.backgroundImage), image);
});

test("unsupported and oversized files are rejected before decoding or allocating an object URL", async () => {
  const h = host(), background = h.load("themeBackground.ts");
  await assert.rejects(background.prepareBackgroundImage({ type: "image/svg+xml", size: 20 }), error => error.code === "unsupported");
  await assert.rejects(background.prepareBackgroundImage({ type: "image/png", size: 11 * 1024 * 1024 }), error => error.code === "tooLarge");
  assert.equal(h.urls, 0);
});

test("decoding failure releases the image URL and never produces an accepted background", async () => {
  const h = host({ decodeFailure: true });
  await assert.rejects(h.load("themeBackground.ts").prepareBackgroundImage({ type: "image/png", size: 100 }), error => error.code === "decode");
  assert.deepEqual(h.revoked, ["blob:fixture"]);
  assert.deepEqual(h.dimensions, []);
});

test("large images are resized until the stored data fits and decoded URLs are always released", async () => {
  const h = host({ fitsOnAttempt: 2 });
  const result = await h.load("themeBackground.ts").prepareBackgroundImage({ type: "image/png", size: 200, name: "large.png" });
  assert.equal(result.dataUrl, image.dataUrl);
  assert.equal(result.name, "large.png");
  assert.deepEqual(plain(result.contrastSample), { minLuminance: 0, maxLuminance: 1, minRgb: { r: 0, g: 0, b: 0 }, maxRgb: { r: 255, g: 255, b: 255 } });
  assert.deepEqual(h.dimensions, [[2560, 1440], [1920, 1080], [64, 64]]);
  assert.deepEqual(h.revoked, ["blob:fixture"]);
});

test("reload and startup restore the same wallpaper, requested intensity and theme variant", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const state = storage.defaultV2State(); state.mode = "dark";
  state.preferences.backgroundImage = image; state.preferences.backgroundStrength = 40;
  storage.saveThemeState(state);
  assert.deepEqual(plain(storage.loadThemeState()), plain(state));
  h.load("themeBootstrap.ts").bootstrapTheme();
  assert.ok(h.classes.has("dark")); assert.ok(h.classes.has("theme-custom-background"));
  assert.equal(h.properties.get("--app-wallpaper-opacity"), "0.4");
  assert.ok(h.properties.get("--app-background-image").includes(image.dataUrl));
});

test("failed persistence changes neither provider state nor the saved background or revision", () => {
  const h = host();
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  context.updatePreferences({ backgroundImage: image });
  const saved = h.values.get("deepagent:theme:v2"), count = h.states.length;
  h.quotaFailure = true;
  assert.throws(() => context.updatePreferences({ backgroundImage: null }), /QuotaExceededError/);
  assert.equal(h.states.length, count); assert.equal(h.values.get("deepagent:theme:v2"), saved);
  h.quotaFailure = false;
  context.updatePreferences({ backgroundStrength: 15 });
  const next = JSON.parse(h.values.get("deepagent:theme:v2"));
  assert.deepEqual(next.preferences.backgroundImage, image);
  assert.equal(next.revision, 2);
});

test("multi-window broadcasts and storage updates normalize incoming background preferences", () => {
  const h = host();
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  h.flushEffects();
  context.updatePreferences({ backgroundImage: image, backgroundStrength: 30 });
  assert.deepEqual(plain(h.posted[0].preferences.backgroundImage), image);
  const incoming = plain(h.posted[0]); incoming.revision++;
  incoming.preferences.backgroundImage = { dataUrl: "https://example.com/tracker.png" };
  h.channels[0].onmessage({ data: incoming });
  assert.equal(h.states.at(-1).preferences.backgroundImage, null);
  incoming.revision++; incoming.preferences.backgroundImage = image;
  h.listeners.storage({ key: "deepagent:theme:v2", newValue: JSON.stringify(incoming) });
  assert.deepEqual(plain(h.states.at(-1).preferences.backgroundImage), image);
});

test("linking variants shares future presets and font edits without copying light surfaces to dark", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  context.updatePreferences({ separateThemeModes: false });
  context.selectPreset("light", "paper");
  const paired = storage.loadThemeState();
  assert.deepEqual(plain(paired.selectedPresetIds), { light: "paper", dark: "paper" });
  context.updateWorkingPalette("light", { background: "#FEFDFD", accent: "#FF3377", codeFont: "fira-code" });
  context.updatePreferences({ separateThemeModes: true });
  context.updateWorkingPalette("light", { codeFont: "cascadia-mono" });
  const { light, dark } = storage.loadThemeState().workingPalettes;
  assert.equal(dark.background, paired.workingPalettes.dark.background);
  assert.equal(dark.accent, light.accent);
  assert.equal(dark.codeFont, "fira-code");
  assert.equal(light.codeFont, "cascadia-mono");
});

test("advanced reset preserves the wallpaper, scheme, interface font and saved palettes", () => {
  const h = host(), storage = h.load("themeStorage.ts");
  const context = h.load("ThemeProvider.tsx").ThemeProvider({ children: null }).props.value;
  context.setMode("dark");
  context.updatePreferences({ backgroundImage: image, backgroundStrength: 17, uiFontSize: 18, codeFontStyle: "italic" });
  context.updateWorkingPalette("dark", { background: "#010101", uiFont: "inter", contrast: 80 });
  context.saveWorkingPalette("dark", "Fixture");
  context.resetAdvanced();
  const state = storage.loadThemeState();
  assert.equal(state.mode, "dark");
  assert.equal(state.preferences.backgroundStrength, 17);
  assert.equal(state.preferences.backgroundImage.dataUrl, image.dataUrl);
  assert.equal(state.preferences.uiFontSize, 14);
  assert.equal(state.preferences.codeFontStyle, "normal");
  assert.equal(state.workingPalettes.dark.background, "#010101");
  assert.equal(state.workingPalettes.dark.uiFont, "inter");
  assert.equal(state.workingPalettes.dark.contrast, 50);
  assert.equal(state.customPresets[0].variants.dark.contrast, 80);
});
