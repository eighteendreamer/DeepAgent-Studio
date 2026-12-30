const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const root = path.resolve(__dirname, "..");
const tick = () => new Promise(resolve => setImmediate(resolve));

function sessionLoader() {
  const source = fs.readFileSync(path.join(root, "src/App.tsx"), "utf8");
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let effect, visibility;
  function visit(node) {
    if (ts.isVariableDeclaration(node) && node.name.getText(ast) === "chatVisible") visibility = node.initializer.getText(ast);
    if (ts.isCallExpression(node) && node.expression.getText(ast) === "useEffect"
      && node.arguments[0]?.getText(ast).includes("sessionPrefetch.take(activeId")) {
      effect = node.arguments[0].getText(ast);
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.ok(effect);
  assert.ok(visibility);
  return (overrides = {}) => {
    const calls = [], errors = [];
    let planMode;
    const cleanup = vm.runInNewContext(`(${effect})()`, {
      activeId: "legacy", view: "start", activePendingRunKey: null,
      chatVisible: vm.runInNewContext(visibility, { view: "start", taskChatReady: false, ...overrides }),
      activePendingRunKeyRef: { current: overrides.activePendingRunKey ?? null },
      liveTranscripts: { current: new Map() }, mapConversationToChatMessages: rows => rows, setMessages() {},
      activeIdRef: { current: null },
      activeRunIdsRef: { current: new Map() },
      activeSessionRevision: 1, historyEpoch: { current: 0 }, setHistoryOpen() {},
      sessionPrefetch: { peek: () => undefined, take: async id => { calls.push(["detail", id]); return { summary: { id } }; } },
      getPlanReview: async id => { calls.push(["plan", id]); throw new Error("unknown legacy mode"); },
      setDetail() {}, setContextUsageByKey() {},
      setPlanMode(value) { planMode = value; },
      message: { error(error) { errors.push(error); } },
      ...overrides,
    });
    return { calls, errors, cleanup, mode: () => planMode };
  };
}

test("home and non-chat pages do not read the remembered legacy session's mode", async () => {
  for (const view of ["start", "settings", "skills"]) {
    const host = sessionLoader()({ view });
    await tick();
    assert.deepEqual(host.calls, []);
    assert.deepEqual(host.errors, []);
    assert.equal(host.mode(), false);
  }
});

test("a new pending chat never loads the previous session or resets its requested plan mode", async () => {
  for (const activeId of ["legacy", null]) {
    let mode = true;
    const host = sessionLoader()({ activeId, view: "chat", activePendingRunKey: "__pending__:new", setPlanMode: v => { mode = v; } });
    await tick();
    assert.deepEqual(host.calls, []);
    assert.equal(mode, true);
  }
});

test("failed auxiliary state is discarded without treating unknown mode as normal", async () => {
  const load = sessionLoader();
  const opened = load({ view: "chat" });
  await tick();
  assert.deepEqual(opened.calls, [["detail", "legacy"], ["plan", "legacy"]]);
  assert.equal(opened.mode(), null);
  assert.equal(opened.errors.length, 0);
  const left = load({ view: "chat" });
  left.cleanup();
  await tick();
  assert.deepEqual(left.errors, []);
});

test("h029 automatic and five manual thinking levels have distinct labels and icons", () => {
  const source = fs.readFileSync(path.join(root, "src/components/Composer.tsx"), "utf8");
  const text = source.match(/const THINKING_OPTIONS = (\[[\s\S]*?\]) as const/)?.[1];
  assert.ok(text);
  const options = vm.runInNewContext(text, { Feather: 0, Zap: 5, Lightbulb: 1, Brain: 2, BrainCircuit: 3, Flame: 6, Sparkles: 4 });
  const zh = JSON.parse(fs.readFileSync(path.join(root, "src/locales/zh.json"), "utf8"));
  assert.deepEqual(Array.from(options, o => o.id), ["auto", "off", "low", "medium", "high", "max"]);
  assert.deepEqual(Array.from(options, o => zh.composer[o.label.split(".")[1]]), ["自动", "关闭", "低", "中", "高", "很高"]);
  assert.equal(new Set(Array.from(options, o => o.icon)).size, 6, "each level needs a distinct icon");
});

test("permission and session title controls use transient hover surfaces", () => {
  const composer = fs.readFileSync(path.join(root, "src/components/Composer.tsx"), "utf8");
  const session = fs.readFileSync(path.join(root, "src/components/ChatSessionMenu.tsx"), "utf8");
  const workspace = fs.readFileSync(path.join(root, "src/components/ConversationWorkspace.css"), "utf8");
  assert.match(composer, /studio-composer-permission text-text-base/);
  assert.doesNotMatch(composer, /studio-composer-pill text-text-base/);
  assert.match(session, /app-chat-session-trigger h-9/);
  assert.match(workspace, /\.studio-composer \.studio-composer-permission \{/);
  assert.match(workspace, /\.app-chat-session-trigger:is\(.*:hover/);
});

test("thinking suggestions emit canonical backend efforts while displaying off", () => {
  const source = fs.readFileSync(path.join(root, "src/components/Composer.tsx"), "utf8");
  const ast = ts.createSourceFile("Composer.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let effect;
  function visit(node) {
    if (ts.isCallExpression(node) && node.expression.getText(ast) === "useEffect"
      && node.arguments[0]?.getText(ast).includes('commandName === "thinking"')) {
      effect = node.arguments[0].getText(ast);
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.ok(effect, "exercise the composer's actual suggestion effect");
  let suggestions;
  const script = ts.transpileModule(`(${effect})()`, {
    compilerOptions: { target: ts.ScriptTarget.ES2020 },
  }).outputText;
  for (const defaultThinking of ["default", "high"]) {
    vm.runInNewContext(script, {
      draftValue: "/thinking ", toolsPage: null,
      activeModelOptions: [{ id: "chosen", defaultThinking, thinkingLevels: ["off", "minimal", "low", "medium", "high", "xhigh", "max"] }],
      selectedModel: "chosen",
      setSlashResults(value) { suggestions = value; },
      setSlashSelected() {},
      t: require("./test-i18n.cjs").t,
    });
    const expected = ["off", "low", "medium", "high", "max"];
    assert.deepEqual(Array.from(suggestions, option => option.title), expected);
    assert.deepEqual(Array.from(suggestions, option => option.insertText.trim()),
      expected.map(level => `/thinking ${level === "off" ? "none" : level}`));
  }
});

function deferred() {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

function settingsHost(apiOverrides = {}) {
  const slots = [], effects = [], listeners = new Set(), reads = [], writes = [], errors = [];
  let savedSelection = { ...activeModel("flash", "deepseek"), reasoningEffort: "high" };
  let cursor = 0;
  const hooks = {
    useRef(value) { const i = cursor++; return slots[i] ??= { current: value }; },
    useMemo(factory, dependencies) {
      const i = cursor++;
      if (!(i in slots) || dependencies.some((value, index) => !Object.is(value, slots[i].dependencies[index]))) {
        slots[i] = { dependencies, value: factory() };
      }
      return slots[i].value;
    },
    useState(value) {
      const i = cursor++;
      if (!(i in slots)) slots[i] = value;
      return [slots[i], next => { slots[i] = typeof next === "function" ? next(slots[i]) : next; }];
    },
    useEffect(fn) { const i = cursor++; if (!(i in slots)) { slots[i] = {}; effects.push(() => { slots[i].cleanup = fn(); }); } },
  };
  const api = {
    SETTINGS_CHANGED_EVENT: "settings",
    getSettings() { const d = deferred(); reads.push(d); return d.promise; },
    listActiveHarnessModels: async () => [activeModel("flash", "deepseek"), activeModel("pro", "deepseek")],
    getHarnessModelSelection: async () => savedSelection,
    selectHarnessModel(providerId, modelName, affectsBalance, reasoningEffort = null) {
      const d = deferred(); writes.push({ ...d, field: reasoningEffort === null ? "chat_model" : "reasoning_effort",
        value: reasoningEffort ?? modelName, modelName, reasoningEffort, providerId });
      return d.promise.then(() => (savedSelection = { ...activeModel(modelName, providerId), reasoningEffort }));
    },
    setReasoningEffort(value) { const d = deferred(); writes.push({ ...d, field: "reasoning_effort", value }); return d.promise; },
    ...apiOverrides,
  };
  const module = { exports: {} };
  const code = ts.transpileModule(fs.readFileSync(path.join(root, "src/hooks/useComposerModelSettings.ts"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports,
    window: { addEventListener: (_, fn) => listeners.add(fn), removeEventListener: (_, fn) => listeners.delete(fn) },
    console: { error() {} },
    require(name) {
      if (name === "react") return hooks;
      if (name === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
      if (name === "../api") return api;
      if (name === "../components/message") return { message: { success() {}, error: e => errors.push(e) } };
      throw new Error(`Unexpected import: ${name}`);
    },
  });
  return {
    reads, writes, errors,
    render() { cursor = 0; const result = module.exports.useComposerModelSettings(); effects.splice(0).forEach(fn => fn()); return result; },
    changed(detail) { listeners.forEach(fn => fn({ detail })); },
    unmount() { slots.forEach(slot => slot?.cleanup?.()); },
  };
}
const settings = { configured: true, reasoning_effort: "high" };

function activeModel(modelName, providerId = "provider") {
  return {
    providerId, modelName, displayName: `Saved ${modelName}`, providerChannel: "Provider",
    contextWindow: 128000, thinkingLevels: ["off", "minimal", "low", "medium", "high", "xhigh", "max"],
    thinkingDistinct: [], thinkingDisable: true,
    reasoningEffort: null, defaultReasoningEffort: null,
  };
}
const modelId = model => JSON.stringify([model.providerId, model.modelName]);

test("missing credentials keep the selected route visible but cannot change model or effort", async () => {
  const chosen = { ...activeModel("same", "a"), hasApiKey: false };
  const missing = { ...activeModel("same", "b"), hasApiKey: false };
  const available = { ...activeModel("same", "c"), hasApiKey: true };
  const host = settingsHost({
    getHarnessModelSelection: async () => chosen,
    listActiveHarnessModels: async () => [chosen, missing, available],
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, modelId(chosen));
  assert.equal(host.render().modelOptions[0].hasApiKey, false);
  host.render().chooseThinking("high");
  host.render().chooseModel(modelId(missing));
  await tick();
  assert.equal(host.writes.length, 0);
  host.render().chooseModel(modelId(available));
  assert.equal(host.writes.length, 1);
});

for (const count of [2, 200, 2000]) {
  test(`saved model restores independently of a delayed ${count}-model catalog, without writes`, async () => {
    const catalog = deferred(), selection = deferred();
    const selected = activeModel(`model-${count - 1}`);
    let catalogReads = 0, selectionReads = 0, modelWrites = 0;
    const host = settingsHost({
      listActiveHarnessModels() { catalogReads++; return catalog.promise; },
      getHarnessModelSelection() { selectionReads++; return selection.promise; },
      selectHarnessModel() { modelWrites++; throw new Error("restoring must never select"); },
    });
    host.render();
    host.reads[0].resolve(settings);
    await tick();
    assert.equal(host.render().selectedModel, "", "legacy settings must not be shown as the saved selection");
    selection.resolve(selected);
    await tick();
    const restored = host.render();
    assert.equal(restored.selectedModel, modelId(selected));
    assert.equal(restored.modelOptions.find(option => option.id === restored.selectedModel).label, selected.displayName);
    assert.equal(restored.switching, false);
    catalog.resolve(Array.from({ length: count }, (_, i) => activeModel(`model-${i}`)));
    await tick();
    assert.equal(host.render().selectedModel, modelId(selected));
    assert.equal(host.render().modelOptions.length, count);
    assert.deepEqual([host.reads.length, catalogReads, selectionReads, modelWrites, host.writes.length], [1, 1, 1, 0, 0]);
    host.unmount();
  });
}

test("saved selection and its label remain usable when settings or the catalog cannot load", async () => {
  const catalog = deferred();
  const selected = activeModel("chosen");
  const host = settingsHost({
    listActiveHarnessModels: () => catalog.promise,
    getHarnessModelSelection: async () => selected,
  });
  host.render();
  await tick();
  assert.equal(host.render().selectedModel, modelId(selected), "settings must not block selection restoration");
  catalog.reject(new Error("catalog unavailable"));
  host.reads[0].reject(new Error("settings unavailable"));
  await tick();
  assert.equal(host.render().selectedModel, modelId(selected));
  assert.equal(host.render().modelOptions[0].label, selected.displayName);
  assert.equal(host.errors.length, 1, "a failed load must be reported once, without a misleading switch error");
  assert.deepEqual(host.writes, []);
  host.unmount();
});

test("a failed saved-selection read never falls back to the legacy model", async () => {
  const legacy = activeModel("flash", "deepseek");
  const host = settingsHost({
    listActiveHarnessModels: async () => [legacy],
    getHarnessModelSelection: async () => { throw new Error("selection unavailable"); },
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, "");
  assert.equal(host.errors.length, 1);
  assert.deepEqual(host.writes, []);
  host.unmount();
});

test("a loaded catalog never supplies a provisional model before the saved selection", async () => {
  const selection = deferred(), selected = activeModel("chosen");
  const host = settingsHost({
    listActiveHarnessModels: async () => [activeModel("flash", "deepseek"), selected],
    getHarnessModelSelection: () => selection.promise,
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().modelOptions.length, 2);
  assert.equal(host.render().selectedModel, "");
  selection.resolve(selected); await tick();
  assert.equal(host.render().selectedModel, modelId(selected));
  assert.deepEqual(host.writes, []);
  host.unmount();
});

test("an empty selection never substitutes a default DeepSeek model", async () => {
  const legacy = activeModel("flash", "deepseek");
  const host = settingsHost({
    listActiveHarnessModels: async () => [activeModel("other"), legacy],
    getHarnessModelSelection: async () => null,
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, "");
  assert.deepEqual(host.writes, []);
  host.unmount();
});

test("a late saved-selection read cannot replace a newer manual model choice", async () => {
  const staleSelection = deferred(), first = activeModel("flash", "deepseek"), next = activeModel("pro", "deepseek");
  let selectionReads = 0;
  const host = settingsHost({
    getHarnessModelSelection: () => {
      selectionReads++;
      return selectionReads === 2 ? staleSelection.promise : Promise.resolve(selectionReads === 1 ? first : next);
    },
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.changed({ reason: "chat_model" });
  host.render().chooseModel(modelId(next));
  staleSelection.resolve(first); host.reads[1].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, modelId(next));
  assert.equal(host.writes.length, 1);
  host.writes[0].resolve(next); await tick();
  host.reads[2].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, modelId(next));
  assert.equal(host.render().switching, false);
  host.unmount();
});

test("related refreshes retain the last saved selection while unrelated settings do not reload", async () => {
  const nextSelection = deferred();
  const selected = activeModel("chosen");
  let selectionReads = 0;
  const host = settingsHost({
    listActiveHarnessModels: async () => [selected],
    getHarnessModelSelection: () => ++selectionReads === 1 ? Promise.resolve(selected) : nextSelection.promise,
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  for (const reason of ["sandbox", "terminal_shell", "web_search", "output_style"]) host.changed({ reason });
  assert.equal(host.reads.length, 1);
  assert.equal(selectionReads, 1);
  host.changed({ reason: "models" });
  host.reads[1].resolve(settings); await tick();
  assert.equal(host.render().selectedModel, modelId(selected));
  nextSelection.reject(new Error("selection refresh failed")); await tick();
  assert.equal(host.render().selectedModel, modelId(selected));
  assert.equal(host.render().modelOptions[0].label, selected.displayName);
  assert.equal(host.errors.length, 1);
  host.unmount();
});

test("startup keeps completed onboarding without a model but reopens when the key is missing", async () => {
  const source = fs.readFileSync(path.join(root, "src/App.tsx"), "utf8");
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let effect;
  function visit(node) {
    if (ts.isCallExpression(node) && node.expression.getText(ast) === "useEffect"
      && node.arguments[0]?.getText(ast).includes("listHarnessProviders()")) effect = node.arguments[0].getText(ast);
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.ok(effect);
  for (const [complete, providers, opens, reads] of [
    ["true", [{ enabled: true, hasApiKey: true }], false, 1],
    ["true", [{ enabled: true, hasApiKey: false }], true, 1],
    ["true", [{ enabled: false, hasApiKey: true }], true, 1],
    [undefined, [{ enabled: true, hasApiKey: true }], false, 0],
  ]) {
    const onboarding = [], local = new Map([["onboarding_complete", complete]]);
    let providerReads = 0;
    vm.runInNewContext(`(${effect})()`, {
      listHarnessProviders: async () => { providerReads++; return providers; },
      setShowOnboarding: value => onboarding.push(value),
      localStorage: { getItem: key => local.get(key), removeItem: key => local.delete(key) },
    });
    await tick();
    assert.equal(providerReads, reads);
    assert.deepEqual(onboarding, opens ? [true] : []);
    assert.equal(local.get("onboarding_complete"), opens ? undefined : complete);
  }
});

test("idle composer renders keep the model list stable for suggestion effects", async () => {
  const host = settingsHost();
  const initial = host.render();
  assert.strictEqual(host.render().models, initial.models, "idle renders must not retrigger model-dependent effects");
  host.reads[0].resolve(settings);
  await tick();
  const loaded = host.render();
  assert.deepEqual(Array.from(loaded.models), ["flash", "pro"]);
  assert.notStrictEqual(loaded.models, initial.models, "a real list change must update consumers");
  assert.strictEqual(host.render().models, loaded.models);
});

test("the thinking preset preserves initial and saved selections without writing off", async () => {
  for (const effort of ["none", "low", "medium", "high", "max"]) {
    const host = settingsHost({ getHarnessModelSelection: async () => ({ ...activeModel("flash", "deepseek"), reasoningEffort: effort }) });
    host.render();
    host.reads[0].resolve({ ...settings, reasoning_effort: effort });
    await tick();
    assert.equal(host.render().selectedThinking, effort === "none" ? "off" : effort);
    assert.deepEqual(host.writes, []);
    host.unmount();
  }
});

test("an empty active registry never revives inactive models from legacy settings", async () => {
  const host = settingsHost({ listActiveHarnessModels: async () => [], getHarnessModelSelection: async () => null });
  host.render();
  host.reads[0].resolve(settings);
  await tick();
  assert.equal(host.render().modelOptions.length, 0);
  assert.equal(host.render().selectedModel, "");
  assert.deepEqual(host.writes, []);
  host.unmount();
});

test("slash candidates exclude a retained selection absent from the active registry", async () => {
  const selected = {
    providerId: "retired", modelName: "retained-model", displayName: "Retained",
    providerChannel: "Retired provider", contextWindow: 1000,
    thinkingLevels: ["off", "high"], thinkingDistinct: [], thinkingDisable: true,
  };
  const host = settingsHost({ listActiveHarnessModels: async () => [], getHarnessModelSelection: async () => selected });
  host.render();
  host.reads[0].resolve(settings);
  await tick();
  assert.equal(host.render().modelOptions.length, 1, "capsule can retain its pending selection");
  assert.equal(host.render().activeModelOptions.length, 0, "slash uses only activated routes");
  host.unmount();
});

test("unselected active models are listed without claiming the runtime selected the first one", async () => {
  const host = settingsHost({ listActiveHarnessModels: async () => [{
    providerId: "other", modelName: "other-model", displayName: "Other", providerChannel: "Other provider",
    contextWindow: 1000, thinkingLevels: ["off", "high"], thinkingDistinct: [], thinkingDisable: true,
  }], getHarnessModelSelection: async () => null });
  host.render();
  host.reads[0].resolve(settings);
  await tick();
  assert.equal(host.render().modelOptions.length, 1);
  assert.equal(host.render().selectedModel, "");
  assert.deepEqual(host.writes, []);
  host.unmount();
});

function thinkingSlider(props = {}) {
  const module = { exports: {} };
  const code = ts.transpileModule(fs.readFileSync(path.join(root, "src/components/ModelThinkingSelector.tsx"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(code, {
    module, exports: module.exports,
    require(name) {
      if (name === "react") return {
        useId: () => "thinking-selector",
        useLayoutEffect() {},
        useState: initial => [typeof initial === "function" ? initial() : initial, () => {}],
        useEffect() {},
      };
      if (name === "framer-motion") return {
        AnimatePresence: "AnimatePresence",
        motion: { span: "motion.span" },
        useReducedMotion: () => false,
      };
      if (name === "react-i18next") return { useTranslation: () => ({ t: (key, options) =>
        key === "composer.thinkingEquivalent" ? `${options.level}·等价` : key }) };
      if (name === "react/jsx-runtime") return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
      if (name === "lucide-react") return { Check: "Check", ChevronDown: "ChevronDown", CircleHelp: "CircleHelp" };
      if (name === "./shadcn/utils") return { cn: (...values) => values.filter(Boolean).join(" ") };
      const component = name.split("/").at(-1);
      return { [component]: component, MENU_ITEM_ATTR: "data-menu-item" };
    },
  });
  const element = module.exports.ModelThinkingSelector({
    open: true, models: [], selectedModel: "", selectedThinking: "high",
    thinkingOptions: ["auto", "off", "low", "medium", "high", "max"].map(id => ({ id, label: id })),
    selectModelLabel: "model", noModelsLabel: "empty", onOpenChange() {}, onChooseModel() {}, onChooseThinking() {},
    ...props,
  });
  function find(node) {
    if (Array.isArray(node)) return node.map(find).find(Boolean);
    if (!node || typeof node !== "object") return undefined;
    return node.type === "EffortSlider" ? node.props : find(node.props?.children);
  }
  const slider = find(element);
  return slider;
}

async function sliderForModel(fields, props = {}) {
  const model = { ...activeModel("chosen"), ...fields };
  const host = settingsHost({
    getHarnessModelSelection: async () => model,
    listActiveHarnessModels: async () => [model],
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  const { modelOptions, selectedModel, selectedThinking } = host.render();
  const slider = thinkingSlider({ models: modelOptions, selectedModel, selectedThinking, ...props });
  host.unmount();
  return slider;
}

test("the open picker exposes only this model's supported stops and respects disabling", async () => {
  for (const thinkingDisable of [true, false]) {
    const slider = await sliderForModel({ thinkingLevels: ["off", "low", "high"], thinkingDisable });
    assert.deepEqual(Array.from(slider.stops, stop => stop.value),
      thinkingDisable ? ["auto", "off", "low", "high"] : ["auto", "low", "high"]);
    assert.equal(slider.value, "auto");
  }
});

test("unselected, non-reasoning and model-only pickers have no draggable effort control", async () => {
  assert.equal(thinkingSlider(), undefined);
  assert.equal(await sliderForModel({ thinkingLevels: [] }), undefined);
  assert.equal(await sliderForModel({ thinkingLevels: ["off"] }), undefined);
  assert.equal(await sliderForModel({ thinkingLevels: ["high"], defaultReasoningEffort: "high" }), undefined);
  assert.equal(await sliderForModel({}, { modelOnly: true }), undefined);
});

test("missing keys and in-flight model switches lock the previous model's slider", async () => {
  assert.equal((await sliderForModel({ hasApiKey: false })).disabled, true);
  assert.equal((await sliderForModel({}, { switchingTo: "other" })).disabled, true);
});

test("effort slider can omit the redundant stop labels while retaining its draggable track", () => {
  const slider = fs.readFileSync(path.join(root, "src/components/ui/EffortSlider.tsx"), "utf8");
  assert.match(slider, /showStops\?: boolean/);
  assert.match(slider, /showStops = true/);
  assert.match(slider, /showStops && \(/);
  assert.match(slider, /<SliderPrimitive[\s\S]*onValueCommit=\{\(\[next\]\) => commit\(next\)\}/);
});

test("effort follows a drag, settles with a small rebound and respects reduced motion", () => {
  let now = 0, frame, preferencesChanged, reduced = false;
  let thumb, fill;
  const preferences = {
    shouldReduceMotion: () => reduced,
    subscribeInteractionPreferences(listener) {
      preferencesChanged = listener;
      return () => { preferencesChanged = undefined; };
    },
  };
  function load(name) {
    const module = { exports: {} };
    const source = fs.readFileSync(path.join(root, "src/components/ui", name + ".ts"), "utf8");
    const { outputText } = ts.transpileModule(source, {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
    });
    vm.runInNewContext(outputText, {
      module, exports: module.exports, performance: { now: () => now },
      requestAnimationFrame(fn) { frame = fn; return 1; },
      cancelAnimationFrame() { frame = undefined; },
      require(id) {
        if (id === "./springMotion") return load("springMotion");
        if (id === "../settings/interactionPreferences") return preferences;
        if (id === "./effortField") return { createEffortField: (_, ratio) => ({
          draw() { fill = ratio(); }, dispose() {},
        }) };
        throw new Error(id);
      },
    });
    return module.exports;
  }
  const rail = { style: { setProperty(key, value) { if (key === "--effort-ratio") thumb = Number(value); } } };
  const motion = load("effortMotion").createEffortMotion(rail, {}, 0.2);
  motion.moveTo(0.42, true);
  assert.equal(thumb, 0.42);
  motion.moveTo(0.5, false);
  const samples = [];
  for (now = 0; now <= 320; now += 8) {
    frame(now);
    assert.equal(fill, thumb);
    samples.push(thumb);
  }
  assert.ok(samples.some(x => x > 0.42 && x < 0.5));
  assert.ok(Math.max(...samples) > 0.5 && Math.max(...samples) < 0.51);
  assert.equal(samples[30], 0.5, "short releases settle by 240 ms");
  assert.equal(thumb, 0.5);
  motion.moveTo(1, false);
  frame(now + 32);
  assert.equal(motion.getRatio(), thumb, "a new gesture grabs the visible thumb");
  motion.moveTo(0.35, true);
  frame(now + 64);
  assert.equal(thumb, 0.35, "a new drag interrupts the spring");
  reduced = true;
  preferencesChanged();
  motion.moveTo(0.8, false);
  assert.equal(thumb, 0.8);
  assert.equal(fill, thumb);
  assert.equal(frame, undefined);
  reduced = false;
  preferencesChanged();
  assert.equal(typeof frame, "function");
  motion.dispose();
  assert.equal(frame, undefined);
  assert.equal(preferencesChanged, undefined);
});

test("equivalent levels are merged in the same panel and the selected value stays valid", async () => {
  const slider = await sliderForModel({
    thinkingLevels: ["off", "low", "medium", "high", "max"],
    thinkingDistinct: ["off", "low", "high", "max"], reasoningEffort: "high",
  });
  assert.deepEqual(Array.from(slider.stops, stop => stop.value), ["auto", "off", "low", "high", "max"]);
  assert.equal(slider.value, "high");
});

test("an entirely disabled thinking slider rejects keyboard and pointer commits", () => {
  const module = { exports: {} };
  const element = (type, props) => ({ type, props });
  const hooks = {
    useState: initial => [typeof initial === "function" ? initial() : initial, () => {}],
    useRef: current => ({ current }), useEffect() {}, useLayoutEffect() {},
  };
  const code = ts.transpileModule(fs.readFileSync(path.join(root, "src/components/ui/EffortSlider.tsx"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports,
    window: { matchMedia: () => ({ matches: false }) },
    require(name) {
      if (name === "react") return hooks;
      if (name === "react/jsx-runtime") return { jsx: element, jsxs: element };
      if (name === "../shadcn/slider") return { Slider: "Slider" };
      if (name === "../shadcn/button") return { Button: "Button" };
      if (name === "./effortMotion") return { createEffortMotion() {} };
      throw new Error(`Unexpected import: ${name}`);
    },
  });
  const writes = [];
  const rendered = module.exports.EffortSlider({
    stops: ["off", "low", "high"].map(value => ({ value, label: value, disabled: true })),
    value: "off", onChange: value => writes.push(value), ariaLabel: "thinking",
  });
  const slider = rendered.props.children.find(child => child.type === "Slider").props;
  slider.onKeyDownCapture({ key: "ArrowRight", preventDefault() {}, stopPropagation() {} });
  slider.onValueCommit([2]);
  assert.deepEqual(writes, []);
  assert.equal(slider.disabled, true);
});

test("rapid choices are optimistic, serialized and coalesced; stale saves never rewind the UI", async () => {
  const host = settingsHost();
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseThinking("low");
  host.render().chooseThinking("none");
  host.render().chooseThinking("max");
  assert.equal(host.render().selectedThinking, "max");
  assert.equal(host.writes.length, 1);
  host.changed(); // the API emits before returning its receipt
  assert.equal(host.reads.length, 1);
  host.writes[0].resolve({ ...settings, reasoning_effort: "low" }); await tick();
  assert.equal(host.render().selectedThinking, "max");
  assert.deepEqual(host.writes.map(w => w.value), ["low", "max"]);
  host.writes[1].resolve({ ...settings, reasoning_effort: "max" }); await tick();
  assert.equal(host.render().selectedThinking, "max");
  assert.equal(host.reads.length, 2, "only one reconciliation after draining");
  host.unmount();
});

test("a failed save rolls back to the saved value, not an earlier optimistic choice", async () => {
  const host = settingsHost();
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseThinking("low");
  host.render().chooseThinking("max");
  host.writes[0].reject(new Error("first write failed")); await tick();
  assert.equal(host.render().selectedThinking, "max");
  host.writes[1].reject(new Error("second write failed")); await tick();
  assert.equal(host.render().selectedThinking, "high");
  assert.equal(host.errors.length, 2);
  host.unmount();
});

test("old reads cannot replace newer selections; external updates still refresh when idle", async () => {
  let selection = { ...activeModel("flash", "deepseek"), reasoningEffort: "high" };
  const host = settingsHost({ getHarnessModelSelection: async () => selection });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.changed();
  host.render().chooseThinking("max");
  selection = { ...activeModel("flash", "deepseek"), reasoningEffort: "max" };
  host.writes[0].resolve({ ...settings, reasoning_effort: "max" }); await tick();
  host.reads[1].resolve(settings); await tick();
  assert.equal(host.render().selectedThinking, "max");
  host.reads[2].resolve({ ...settings, reasoning_effort: "max" }); await tick();
  selection = { ...activeModel("pro", "deepseek"), reasoningEffort: "low" };
  host.changed(); host.reads[3].resolve({ ...settings, chat_model: "pro", reasoning_effort: "low" }); await tick();
  assert.equal(host.render().selectedModel, modelId(activeModel("pro", "deepseek")));
  assert.equal(host.render().selectedThinking, "low");
  host.unmount();
});

test("model and effort writes share a queue and navigation does not discard an accepted choice", async () => {
  const host = settingsHost();
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseModel(modelId(activeModel("pro", "deepseek")));
  host.render().chooseThinking("max");
  assert.equal(host.writes.length, 1);
  assert.equal(host.render().selectedModel, modelId(activeModel("pro", "deepseek")));
  assert.equal(host.render().selectedThinking, "max");
  host.unmount();
  host.writes[0].resolve({ ...settings, chat_model: "pro" }); await tick();
  assert.equal(host.writes[1].value, "max");
  host.writes[1].resolve({ ...settings, chat_model: "pro", reasoning_effort: "max" }); await tick();
  assert.equal(host.reads.length, 1, "no reads after unmount");
});

test("medium is persisted without changing it into high", async () => {
  const host = settingsHost();
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseThinking("medium");
  assert.equal(host.writes[0].value, "medium");
  host.writes[0].resolve({ ...settings, reasoning_effort: "medium" }); await tick();
  assert.equal(host.render().selectedThinking, "medium");
  host.unmount();
});

test("switching models drops the old effort and unsupported choices never write", async () => {
  const first = { ...activeModel("flash", "deepseek"), reasoningEffort: "max" };
  const next = { ...activeModel("pro", "deepseek"), thinkingLevels: ["low"], thinkingDisable: false };
  const host = settingsHost({ listActiveHarnessModels: async () => [first, next], getHarnessModelSelection: async () => first });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().selectedThinking, "max");
  host.render().chooseModel(modelId(next));
  assert.equal(host.render().selectedThinking, "auto", "pending model switches without a default must use automatic effort");
  host.render().chooseThinking("high");
  assert.equal(host.writes.length, 1);
  assert.equal(host.writes[0].reasoningEffort, null);
  host.unmount();
});

test("an explicitly disabled model displays off and never inherits a legacy global high", async () => {
  const selection = { ...activeModel("unknown"), thinkingLevels: [], reasoningEffort: null };
  const host = settingsHost({ getHarnessModelSelection: async () => selection });
  host.render(); await tick();
  assert.equal(host.render().selectedThinking, "off");
  host.reads[0].resolve({ ...settings, reasoning_effort: "high" }); await tick();
  assert.equal(host.render().selectedThinking, "off");
  host.render().chooseThinking("none");
  assert.equal(host.writes.length, 0);
  host.unmount();
});

test("h029 discarded provider default cannot be selected or persisted", async () => {
  const selected = { ...activeModel("flash", "deepseek"), reasoningEffort: "max" };
  const host = settingsHost({ getHarnessModelSelection: async () => selected });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseThinking("default");
  assert.deepEqual(host.writes, []);
  assert.equal(host.render().selectedThinking, "max");
  host.unmount();
});

test("switching to a declared high default selects high immediately and still accepts another level", async () => {
  const first = { ...activeModel("flash", "deepseek"), reasoningEffort: "max" };
  const next = { ...activeModel("qwen-4", "custom"), defaultReasoningEffort: "high", reasoningEffort: null };
  const host = settingsHost({ listActiveHarnessModels: async () => [first, next], getHarnessModelSelection: async () => first });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseModel(modelId(next));
  assert.equal(host.render().selectedThinking, "high", "the capsule and slider must select the target model default before the response");
  host.render().chooseThinking("low");
  assert.equal(host.render().selectedThinking, "low", "model default must not make the control read-only");
  host.unmount();
});

test("a pending switch compares new effort with the target model rather than the old choice", async () => {
  const first = { ...activeModel("same", "a"), reasoningEffort: "high" };
  const next = { ...activeModel("same", "b"), defaultReasoningEffort: "low" };
  const host = settingsHost({
    listActiveHarnessModels: async () => [first, next],
    getHarnessModelSelection: async () => first,
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseModel(modelId(next));
  const pending = host.render();
  assert.equal(pending.modelSwitch.target, modelId(next));
  assert.equal(pending.modelSwitch.previous, modelId(first));
  assert.equal(pending.modelSwitch.previousThinking, "high");
  assert.equal(pending.selectedThinking, "low");
  pending.chooseThinking("high");
  assert.equal(host.render().selectedThinking, "high");
  host.writes[0].resolve(); await tick();
  assert.equal(host.render().modelSwitch, null);
  assert.equal(host.render().switching, true);
  assert.deepEqual(host.writes.map(w => [w.providerId, w.reasoningEffort]), [["b", null], ["b", "high"]]);
  host.unmount();
  host.writes[1].resolve(); await tick();
});

test("failed model switch discards its queued effort and keeps the committed checkmark", async () => {
  const host = settingsHost();
  host.render(); host.reads[0].resolve(settings); await tick();
  const original = host.render().selectedModel;
  const next = modelId(activeModel("pro", "deepseek"));
  host.render().chooseModel(next);
  host.render().chooseThinking("low");
  host.writes[0].reject(new Error("unavailable")); await tick();
  assert.equal(host.render().modelSwitchFailed, true);
  assert.equal(host.render().modelSwitch, null);
  assert.equal(host.render().selectedModel, original);
  assert.equal(host.render().selectedThinking, "high");
  assert.deepEqual(host.errors, ["composer.modelSwitchFailed"]);
  assert.equal(host.writes.length, 1);
  host.render().chooseModel(next);
  assert.equal(host.render().modelSwitchFailed, false);
  host.writes[1].resolve(); await tick();
  assert.equal(host.render().selectedModel, next);
  host.unmount();
});

test("a stale selection and a disabled off setting cannot override the model's distinct stops", async () => {
  const model = { ...activeModel("limited"), thinkingDistinct: ["off", "low", "high"],
    thinkingDisable: false, reasoningEffort: "medium", defaultReasoningEffort: "high" };
  const host = settingsHost({ listActiveHarnessModels: async () => [model], getHarnessModelSelection: async () => model });
  host.render(); host.reads[0].resolve(settings); await tick();
  assert.equal(host.render().selectedThinking, "auto");
  host.render().chooseThinking("off");
  host.render().chooseThinking("medium");
  assert.equal(host.writes.length, 0);
  host.unmount();
});

test("a refreshed switch receipt replaces stale stops and drops a queued unsupported level", async () => {
  const first = activeModel("first");
  const next = activeModel("next");
  const receipt = { ...next, thinkingDistinct: ["high"], thinkingDisable: false, reasoningEffort: "high" };
  const selection = deferred();
  let calls = 0;
  const host = settingsHost({
    listActiveHarnessModels: async () => [first, next],
    getHarnessModelSelection: async () => calls ? receipt : first,
    selectHarnessModel: () => { calls++; return selection.promise; },
  });
  host.render(); host.reads[0].resolve(settings); await tick();
  host.render().chooseModel(modelId(next));
  host.render().chooseThinking("medium");
  assert.equal(host.render().selectedThinking, "medium");
  selection.resolve(receipt); await tick();
  assert.equal(calls, 1);
  assert.equal(host.render().selectedThinking, "high");
  assert.deepEqual(Array.from(host.render().modelOptions[1].thinkingLevels), ["high"]);
  host.unmount();
});
