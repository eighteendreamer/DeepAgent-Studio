const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const test = require("node:test");
const ts = require("typescript");

function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}
const settle = () => new Promise(resolve => setImmediate(resolve));
function fixture() {
  return {
    schema_version: 2, strategy: "fallback", ranking: { method: "system", profile: "balanced" },
    engines: [
      { id: "deepseek", enabled: true, base_url: null },
      { id: "anysearch", enabled: false, base_url: "https://api.anysearch.com" },
      { id: "searxng", enabled: true, base_url: null },
      { id: "duckduckgo", enabled: true, base_url: null },
    ],
    engine_statuses: ["deepseek", "anysearch", "searxng", "duckduckgo"].map(id => ({ id, state: "ready" })),
  };
}

// Exercise the production component's actual handlers with controlled hooks and
// IPC promises. This is not DOM/drag acceptance; that is verified separately.
async function mount({ language = "zh", failRead = false, failKeySave = false, anysearchReady = false, missingConfig = null, keySaveGate = null, storedTests = {} } = {}) {
  const i18n = require("i18next").createInstance();
  await i18n.init({ lng: language, resources: { [language]: { translation: require(`../src/locales/${language}.json`) } }, interpolation: { escapeValue: false } });
  const cells = [], effects = [], writes = [], engineTests = [], failures = [], successes = [], externalUrls = [], keyWrites = [];
  let cursor = 0, first = true, tree;
  const useState = initial => {
    const index = cursor++;
    if (!(index in cells)) cells[index] = typeof initial === "function" ? initial() : initial;
    return [cells[index], value => { cells[index] = typeof value === "function" ? value(cells[index]) : value; }];
  };
  const hooks = {
    useContext: () => true,
    useState, useRef: initial => useState(() => ({ current: initial }))[0],
    useMemo: factory => useState(factory)[0], useCallback: callback => callback,
    useEffect: effect => { if (first) effects.push(effect); },
    useSyncExternalStore: (_subscribe, snapshot) => snapshot(),
  };
  const api = new Proxy({
    getSettings: async () => ({}),
    listActiveHarnessModels: async () => [],
    getWebSearchSettings: async () => {
      if (failRead) throw new Error("synthetic read failure");
      const value = fixture(); value.engines[1].enabled = anysearchReady || missingConfig === "anysearch";
      value.engine_statuses.forEach(status => {
        status.last_test = storedTests[status.id] ?? null;
        if (!value.engines.find(engine => engine.id === status.id).enabled) status.state = "disabled";
        else if (status.id === missingConfig || status.id === "searxng") status.state = "needs_configuration";
      });
      return value;
    },
    getAnySearchApiKeyInfo: async () => ({ has_user_key: anysearchReady }),
    setAnySearchApiKey: async key => { keyWrites.push(key); if (keySaveGate) await keySaveGate.promise; if (failKeySave) throw new Error("synthetic credential save failure"); },
    setWebSearchSettings: settings => {
      const gate = deferred(); writes.push({ settings: structuredClone(settings), ...gate }); return gate.promise;
    },
    testWebSearchEngine: async engine => {
      engineTests.push(engine);
      storedTests[engine] = { ok: true, tested_at_ms: 1795651200000 };
      return { ok: true, count: 1, error: null };
    },
    openExternalUrl: async url => { externalUrls.push(url); },
  }, { get: (target, name) => target[name] ?? (async () => null) });
  const components = new Proxy({}, { get: (_, name) => String(name) });
  const filename = path.resolve(__dirname, "../src/components/settings/ConfigSettings.tsx");
  function load(file) {
    const compiled = ts.transpileModule(fs.readFileSync(file, "utf8"), {
      fileName: file, compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX, esModuleInterop: true },
    });
    const loaded = new Module(file, module);
    loaded.filename = file; loaded.paths = Module._nodeModulePaths(path.dirname(file));
    const nativeRequire = loaded.require.bind(loaded);
    loaded.require = specifier => {
      if (specifier === "react") return hooks;
      if (specifier === "react-i18next") return { useTranslation: () => ({ t: i18n.t.bind(i18n), i18n }) };
      if (specifier === "../../api") return api;
      if (specifier === "../message") return { message: { error(value) { failures.push(value); }, success(value) { successes.push(value); } } };
      if (specifier === "@tauri-apps/api/app") return { getVersion: async () => "1.0.0" };
      if (specifier.startsWith("./")) {
        const child = [".ts", ".tsx"].map(extension => path.resolve(path.dirname(file), `${specifier}${extension}`))
          .find(candidate => fs.existsSync(candidate));
        if (child) return load(child);
      }
      if (specifier.startsWith("../shadcn/") || specifier.startsWith("../ui/") || specifier.startsWith("../arc/")) return components;
      return nativeRequire(specifier);
    };
    loaded._compile(compiled.outputText, file); return loaded.exports;
  }
  const { ConfigSettings } = load(filename);
  function render() { cursor = 0; tree = ConfigSettings(); first = false; return tree; }
  function nodes() {
    const output = [];
    function visit(value) {
      if (Array.isArray(value)) { value.forEach(visit); return; }
      if (!value || typeof value !== "object" || !value.props) return;
      output.push(value); visit(value.props.children);
    }
    visit(tree); return output;
  }
  global.window ??= {};
  render(); effects.forEach(effect => effect()); await settle(); render();
  return {
    writes, engineTests, failures, successes, externalUrls, keyWrites, render,
    text: () => nodes().flatMap(({props}) => [props.children, props.title, props["aria-label"], props.placeholder].flat()).filter(v=>typeof v==="string").join("\n"),
    inlineStatuses() { return nodes().filter(node => node.props.role === "status"); },
    status(id) { return nodes().find(node => node.props["data-search-status"] === id)?.props; },
    move(source,target) { nodes().find(node => node.type === "ReorderableList").props.onMove(source,target); },
    labelled(label) { const match = nodes().filter(node => node.props["aria-label"] === label); assert.equal(match.length, 1, label); return match[0].props; },
    blurFieldGroup(label) {
      const group = nodes().find(({ props }) => props.onBlur &&
        [props.children].flat().some(child => child?.props?.["aria-label"] === label));
      assert.ok(group, label);
      group.props.onBlur({ currentTarget: { contains: () => false }, relatedTarget: null });
    },
    labelledOrNull(label) { return nodes().find(node => node.props["aria-label"] === label)?.props ?? null; },
    testButton(id) {
      const handle = nodes().find(node => node.props["aria-label"] === `${id}搜索开关`);
      const all = nodes(); const index = all.indexOf(handle);
      return all.slice(0, index).findLast(node => node.type === "Button" && node.props.children === "测试").props;
    },
    view() { return Object.fromEntries(nodes().filter(node => typeof node.props.checked === "boolean").map(node => [node.props["aria-label"], node.props.checked])); },
  };
}

test("English tool, search and skill settings use translated text and accessible labels", async () => {
  const ui = await mount({language:"en"});
  const text = ui.text();
  assert.match(text, /Load tools on demand/);
  assert.match(text, /Try in order/);
  assert.match(text, /Skill catalog reminder/);
  assert.match(text, /Review model/);
  assert.doesNotMatch(text, /[\u4e00-\u9fff]|advancedConfig\.|settings\.config\./);
  assert.ok(ui.labelled("Toggle AnySearch search"));
});

test("engine test lights restore persisted success and failure when the settings page remounts", async () => {
  const storedTests = { deepseek: { ok: false, tested_at_ms: 1795651200000 } };
  const first = await mount({ storedTests });
  assert.match(first.status("deepseek").className, /bg-red-500/);
  await first.testButton("DuckDuckGo").onClick(); await settle(); first.render();
  assert.match(first.status("duckduckgo").className, /bg-green-500/);
  const reopened = await mount({ storedTests });
  assert.match(reopened.status("deepseek").className, /bg-red-500/);
  assert.match(reopened.status("duckduckgo").className, /bg-green-500/);
  assert.equal(reopened.engineTests.length, 0, "restoring lights must not rerun paid searches");
});

test("search settings serialize successive edits instead of publishing overlapping snapshots", async () => {
  const ui = await mount();
  ui.labelled("AnySearch搜索开关").onChange(); ui.render();
  ui.labelled("DeepSeek Search搜索开关").onChange(); ui.render();
  await settle();
  assert.equal(ui.writes.length, 1, "second edit must wait for the preceding settings commit");
  ui.writes[0].resolve(ui.writes[0].settings); await settle();
  assert.equal(ui.writes.length, 2);
  ui.writes[1].resolve(ui.writes[1].settings); await settle(); ui.render();
  assert.equal(ui.view()["AnySearch搜索开关"], true);
  assert.equal(ui.view()["DeepSeek Search搜索开关"], false);
  assert.equal(ui.failures.length, 0);
});

test("a failed edit is rolled back without replaying it inside a later unrelated edit", async () => {
  const ui = await mount();
  ui.labelled("AnySearch搜索开关").onChange(); ui.render();
  ui.labelled("DeepSeek Search搜索开关").onChange(); ui.render();
  await settle(); ui.writes[0].reject(new Error("synthetic atomic write failure")); await settle();
  assert.equal(ui.writes.length, 2);
  ui.writes[1].resolve(ui.writes[1].settings); await settle(); ui.render();
  assert.equal(ui.view()["AnySearch搜索开关"], false, "failed enable must not be accidentally persisted again");
  assert.equal(ui.view()["DeepSeek Search搜索开关"], false);
  assert.equal(ui.failures.length, 1);
  assert.match(ui.failures[0], /synthetic atomic write failure/);
});

test("single-engine test waits for pending search settings publication", async () => {
  const ui = await mount();
  ui.labelled("AnySearch搜索开关").onChange(); ui.render(); await settle();
  const testing = ui.testButton("DuckDuckGo").onClick(); await settle();
  assert.deepEqual(ui.engineTests, [], "do not test an older settings snapshot");
  ui.writes[0].resolve(ui.writes[0].settings); await settle(); await testing;
  assert.deepEqual(ui.engineTests, ["duckduckgo"]);
});

test("failed initial read never allows default-looking settings to overwrite stored choices", async () => {
  const ui = await mount({ failRead: true });
  const properties = ui.labelledOrNull("AnySearch搜索开关");
  assert.ok(properties === null || properties.disabled === true);
  assert.equal(ui.writes.length, 0);
});

test("failed AnySearch key save never runs the test with the old credential", async () => {
  const ui = await mount({ failKeySave: true, anysearchReady: true });
  ui.labelled("AnySearch API Key").onChange({ target: { value: "synthetic-new-credential" } }); ui.render();
  await ui.testButton("AnySearch").onClick();
  await settle();
  assert.deepEqual(ui.engineTests, []);
  assert.equal(ui.failures.length, 1);
});

test("double activation before React renders admits only one engine test", async () => {
  const ui = await mount();
  const handler = ui.testButton("DuckDuckGo").onClick;
  await Promise.all([handler(), handler()]);
  assert.deepEqual(ui.engineTests, ["duckduckgo"]);
});

test("engine test outcomes use messages without inserting persistent status rows", async () => {
  const ui = await mount();
  await ui.testButton("DuckDuckGo").onClick(); await settle(); ui.render();
  assert.match(ui.successes[0], /测试通过.*1 条结果/);
  assert.equal(ui.inlineStatuses().length, 0);
  await ui.testButton("SearXNG").onClick(); await settle(); ui.render();
  assert.match(ui.failures[0], /实例地址/);
  assert.equal(ui.inlineStatuses().length, 0);
});

test("committed Arc moves persist engine order without changing switches", async () => {
  const ui = await mount();
  ui.move("duckduckgo","searxng");
  await settle();
  assert.deepEqual(ui.writes[0].settings.engines.map(engine => engine.id), ["deepseek", "anysearch", "duckduckgo", "searxng"]);
  ui.writes[0].resolve(ui.writes[0].settings); await settle(); ui.render();
  ui.move("duckduckgo","searxng");
  await settle();
  assert.deepEqual(ui.writes[1].settings.engines.map(engine => engine.id), ["deepseek", "anysearch", "searxng", "duckduckgo"]);
  assert.equal(ui.writes[1].settings.engines.find(engine => engine.id === "anysearch").enabled, false);
  ui.writes[1].resolve(ui.writes[1].settings); await settle();
});

test("a rejected pending settings save cancels testing instead of testing stale config", async () => {
  const ui = await mount();
  ui.labelled("AnySearch搜索开关").onChange(); ui.render(); await settle();
  const testing = ui.testButton("DuckDuckGo").onClick();
  ui.writes[0].reject(new Error("synthetic pending save failure"));
  await testing;
  assert.deepEqual(ui.engineTests, []);
  assert.equal(ui.failures.length, 1);
  assert.match(ui.failures[0], /synthetic pending save failure/);
});

test("two switch activations before rendering invert the latest queued state", async () => {
  const ui = await mount();
  const toggle = ui.labelled("DeepSeek Search搜索开关").onChange;
  toggle(); toggle();
  await settle();
  assert.equal(ui.writes[0].settings.engines[0].enabled, false);
  ui.writes[0].resolve(ui.writes[0].settings); await settle();
  assert.equal(ui.writes[1].settings.engines[0].enabled, true);
  ui.writes[1].resolve(ui.writes[1].settings); await settle(); ui.render();
  assert.equal(ui.view()["DeepSeek Search搜索开关"], true);
});

test("disabled and incomplete engines have clickable tests with actionable feedback", async () => {
  for (const [id, label, hint] of [
    [null, "AnySearch", /请先开启/],
    ["deepseek", "DeepSeek Search", /模型.*DeepSeek/],
    ["anysearch", "AnySearch", /API Key/],
    ["searxng", "SearXNG", /实例地址/],
  ]) {
    const ui = await mount({ missingConfig: id });
    assert.equal(ui.testButton(label).disabled, false, `${label} test must accept activation`);
    await ui.testButton(label).onClick(); await settle();
    assert.deepEqual(ui.engineTests, []);
    assert.match(ui.failures[0], hint);
  }
});

test("AnySearch hides its endpoint and opens the official site through the existing opener", async () => {
  const ui = await mount({ anysearchReady: true });
  assert.equal(ui.labelledOrNull("AnySearch实例地址"), null);
  assert.equal(ui.labelled("AnySearch API Key").type, "password");
  await ui.labelled("访问 AnySearch 官网").onClick();
  assert.deepEqual(ui.externalUrls, ["https://www.anysearch.com/"]);
});

test("a newly entered AnySearch key can be saved and tested while prior status needs configuration", async () => {
  const ui = await mount({ missingConfig: "anysearch" });
  ui.labelled("AnySearch API Key").onChange({ target: { value: "synthetic-new-credential" } }); ui.render();
  await ui.testButton("AnySearch").onClick(); await settle();
  assert.deepEqual(ui.engineTests, ["anysearch"]);
  assert.deepEqual(ui.failures, []);
});

test("clicking test during an API Key blur save shares the pending credential write", async () => {
  const keySaveGate = deferred();
  const ui = await mount({ missingConfig: "anysearch", keySaveGate });
  ui.labelled("AnySearch API Key").onChange({ target: { value: "synthetic-new-credential" } }); ui.render();
  ui.blurFieldGroup("AnySearch API Key");
  assert.equal(ui.keyWrites.length, 1, "leaving the key field starts the save before the test click");
  ui.testButton("AnySearch").onClick(); await settle();
  assert.equal(ui.keyWrites.length, 1);
  assert.deepEqual(ui.engineTests, []);
  keySaveGate.resolve(); await settle(); await settle();
  assert.deepEqual(ui.engineTests, ["anysearch"]);
});
