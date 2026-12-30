const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const postcss = require("postcss");
const tailwind = require("tailwindcss");
const root = path.resolve(__dirname, "..");

function loader(overrides = {}) {
  const cache = new Map();
  function load(file) {
  if (file.endsWith('.css')) return {};
    const filename = path.resolve(root, file);
    if (file.endsWith(".json")) return { default: JSON.parse(fs.readFileSync(filename, "utf8")) };
    if (cache.has(filename)) return cache.get(filename).exports;
    const module = { exports: {} };
    cache.set(filename, module);
    const source = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020,
        jsx: ts.JsxEmit.ReactJSX },
    }).outputText;
    vm.runInNewContext(source, { module, exports: module.exports, require(name) {
      if (Object.hasOwn(overrides, name)) return overrides[name];
      if (!name.startsWith(".")) return require(name);
      const target = path.resolve(path.dirname(filename), name);
      const found = [target, target + ".ts", target + ".tsx"].find(fs.existsSync);
      assert.ok(found, `Unresolved ${name} from ${filename}`);
      return load(found);
    } }, { filename });
    return module.exports;
  }
  return load;
}

const loadTheme = loader();
const { paletteToTokens } = loadTheme("src/theme/themeTokens.ts");
const { BUILTIN_PRESETS } = loadTheme("src/theme/themePresets.ts");
const { contrastRatio } = loadTheme("src/theme/colorUtils.ts");
const surfaces = ["--theme-bg", "--theme-sidebar", "--theme-elevated", "--theme-hover", "--theme-selection"];

test("all bundled palettes keep normal text readable on their surfaces across the contrast slider", () => {
  const failures = [];
  for (const preset of BUILTIN_PRESETS) for (const [variant, palette] of Object.entries(preset.variants)) {
    for (const contrast of [0, 25, 50, 75, 100]) {
      const tokens = paletteToTokens({ ...palette, contrast });
      for (const ink of ["--theme-fg", "--theme-text-secondary"]) for (const surface of surfaces) {
        const ratio = contrastRatio(tokens[ink], tokens[surface]);
        if (ratio < 4.5) failures.push(`${preset.id}/${variant}/${contrast}: ${ink} on ${surface} = ${ratio.toFixed(2)}`);
      }
    }
  }
  assert.deepEqual(failures, []);
});

test("token derivation preserves readable colors and saved palette values", () => {
  const palette = { ...BUILTIN_PRESETS.find(p => p.id === "codex").variants.light };
  const before = JSON.stringify(palette);
  const tokens = paletteToTokens(palette);
  assert.equal(tokens["--theme-fg"], palette.foreground);
  assert.equal(tokens["--theme-text-secondary"], "#696972");
  assert.equal(JSON.stringify(palette), before);
  for (const contrast of [0, 50, 100]) {
    const custom = { ...palette, foreground: "#AAA", foregroundMuted: "#DDD", contrast };
    const result = paletteToTokens(custom);
    assert.ok(contrastRatio(result["--theme-fg"], result["--theme-bg"]) >= 4.5);
    assert.ok(contrastRatio(result["--theme-text-secondary"], result["--theme-bg"]) >= 4.5);
    assert.equal(custom.foreground, "#AAA");
  }
});

test("Tailwind generates tertiary and alpha colors using the live theme variables", async () => {
  const config = loader()("tailwind.config.js").default;
  const result = await postcss([tailwind({ ...config, content: [{ raw:
    '<div class="text-text-base/60 text-text-secondary/60 text-text-tertiary placeholder:text-text-tertiary"></div>',
    extension: "html" }] })]).process("@tailwind utilities;", { from: undefined });
  const colors = new Map();
  result.root.walkRules(rule => rule.walkDecls("color", decl => colors.set(rule.selector, decl.value)));
  for (const selector of [".text-text-base\\/60", ".text-text-secondary\\/60", ".text-text-tertiary", ".placeholder\\:text-text-tertiary::placeholder"]) {
    assert.ok(colors.has(selector), `Missing ${selector}`);
    assert.match(colors.get(selector), /var\(--theme-(?:fg|text-secondary)/);
  }
  assert.match(colors.get(".text-text-secondary\\/60"), /0\.6|60%/);
});

const loadUi = () => loader({
  "react-i18next": { useTranslation: () => ({ t: key => key }) },
  "./i18n": { t: key => key, default: { t: key => key } },
  "../i18n": { t: key => key, default: { t: key => key } },
  "./ui/SlidingPill": { useSlidingIndicator: () => ({ containerProps: {}, indicatorStyle: {} }), SlidingPill: () => null },
  "./settings/settingsCategories": { preloadSettingsCategory: async () => {} },
  "../hooks/usePluginContributions": { usePluginContributions: () => [
    { id: "fixture", enabled: true, available: true, contributions: [
      { id: "options", kind: "page", placement: "settings", title: "Fixture", entry: { kind: "settings_schema" } },
    ] },
  ] },
  "./ui/HoverInfo": { HoverInfo: ({ children }) => children },
  "./plugins/toolIconComponents": { toolIconComponent: () => () => null },
  "../ui/HoverInfo": { HoverInfo: ({ children }) => children },
  "./EditedFilesList": { EditedFilesList: () => null },
  "../api": {},
});

test("ghost text buttons are readable without hover while icon and disabled semantics remain", () => {
  const { Button } = loadUi()("src/components/shadcn/button.tsx");
  const text = renderToStaticMarkup(React.createElement(Button, { variant: "ghost" }, "操作"));
  assert.match(text, /(?: |\")text-text-base(?: |\")/);
  assert.doesNotMatch(text, /(?: |\")text-text-secondary(?: |\")/);
  const icon = renderToStaticMarkup(React.createElement(Button, { variant: "ghost", size: "icon", disabled: true, "aria-label": "图标" }));
  assert.match(icon, /disabled=""/);
  assert.match(icon, /disabled:opacity-50/);
  assert.match(icon, /(?: |\")text-text-secondary(?: |\")/);
});

test("settings return and active row use the primary foreground, tool tabs remain readable", () => {
  const load = loadUi();
  const { SettingsSidebar } = load("src/components/SettingsSidebar.tsx");
  const sidebar = renderToStaticMarkup(React.createElement(SettingsSidebar, {
    activeCategoryId: "general", onBack() {}, onSelectCategory() {},
  }));
  const buttons = sidebar.match(/<button[^>]*>/g);
  // One return button, 19 built-in categories (including system) and the fixture plugin.
  assert.equal(buttons.length, 21);
  assert.equal(buttons.filter(button => button.includes('data-cat="appearance"')).length, 1);
  assert.match(sidebar, /data-cat="system"/);
  assert.match(sidebar, /data-cat="plugin:fixture:options"/);
  assert.doesNotMatch(sidebar, /data-cat="worktree"/);
  assert.match(sidebar, /data-cat="general" aria-current="page"/);
  assert.equal(buttons.filter(button => button.includes("aria-current")).length, 1);
  const settings = fs.readFileSync(path.join(__dirname, "../src/components/settings/SettingsSurface.css"), "utf8");
  assert.match(settings, /\.settings-navigation button:is\(\[aria-current\][^}]*\.settings-navigation \.settings-back \{ color: var\(--theme-fg\)/);
  const { SidebarPluginHeader } = load("src/components/SidebarPluginHeader.tsx");
  const tabs = [{ id: "a", type: "files", title: "文件" }, { id: "b", type: "browser", title: "浏览器" }];
  for (const activeTabId of ["a", "b"]) {
    const markup = renderToStaticMarkup(React.createElement(SidebarPluginHeader, { tabs, activeTabId, onSelectTab() {}, onCloseTab() {} }));
    for (const button of markup.match(/<button[^>]*>/g).slice(0, 2)) {
      assert.match(button, /(?: |\")text-text-base(?: |\")/);
      assert.doesNotMatch(button, /(?: |\")text-text-secondary(?: |\")/);
    }
  }
});

test("turn metrics no longer dim their whole container before hover", () => {
  const { TurnFooter } = loadUi()("src/components/chat-timeline/TurnFooter.tsx");
  const markup = renderToStaticMarkup(React.createElement(TurnFooter, {
    answer: "test", totalMs: 1200, usage: { promptTokens: 100, completionTokens: 20, totalTokens: 120, cacheHitTokens: 0, cacheMissTokens: 100 },
  }));
  assert.doesNotMatch(markup, /opacity-80|group-hover\/message:opacity-100/);
  const { SessionUsageBar } = loadUi()("src/components/SessionUsageBar.tsx");
  const bar = renderToStaticMarkup(React.createElement(SessionUsageBar, { sessionId: "fixture" }));
  assert.match(bar, /text-text-secondary/);
  assert.doesNotMatch(bar, /opacity-80/);
});

test("shared form fields pair theme foreground and placeholder with a theme background", () => {
  const load = loadUi();
  for (const [file, name] of [["input", "Input"], ["textarea", "Textarea"]]) {
    const Field = load(`src/components/shadcn/${file}.tsx`)[name];
    const markup = renderToStaticMarkup(React.createElement(Field, { placeholder: "提示", disabled: true }));
    assert.match(markup, /bg-bg-base/);
    assert.match(markup, /placeholder:text-text-tertiary/);
    assert.match(markup, /disabled:opacity-50/);
  }
});

test("remote workspace selectors cannot rewrite body theme colors or disabled semantics", () => {
  const css = postcss.parse(fs.readFileSync(path.join(root, "src/styles.css"), "utf8"));
  const leaks = [];
  css.walkRules(rule => {
    if (rule.selector.includes("body:has(") && rule.selector.includes('data-active-surface="remote"')) leaks.push(rule.selector);
  });
  assert.deepEqual(leaks, []);
});
