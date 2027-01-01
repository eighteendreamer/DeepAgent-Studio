const assert = require("node:assert/strict");
const test = require("node:test");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const ts = require("typescript");

function mount(controls, preferencesReady = true, overrides = {}, apiOverrides = {}) {
  const effects = [], calls = [], stateWrites = [], handlers = new Map();
  const hooks = {
    useState: value => [typeof value === "function" ? value() : value, update => { if (typeof update !== "function") stateWrites.push(update); }],
    useRef: value => ({ current: value }), useMemo: fn => fn(), useCallback: fn => fn,
    useId: () => "fixture", useLayoutEffect() {}, useEffect: fn => effects.push(fn),
  };
  const file = path.resolve(__dirname, "../src/components/Composer.tsx");
  function load(file, intercept) {
    const m = new Module(file, module); m.filename = file; m.paths = Module._nodeModulePaths(path.dirname(file));
    const native = m.require.bind(m); m.require = id => intercept(id, native);
    m._compile(ts.transpileModule(fs.readFileSync(file, "utf8"), { compilerOptions: {
      module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX,
    } }).outputText, file);
    return m.exports;
  }
  const components = new Proxy({}, { get: (_, key) => String(key) });
  const model = { id: "deepseek", label: "DeepSeek", thinkingLevels: ["off", "high"] };
  const { Composer } = load(file, (id, native) => {
    if (id === "react") return hooks;
    if (id === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
    if (id === "../api") return new Proxy({ SETTINGS_CHANGED_EVENT: "settings", PLUGINS_CHANGED_EVENT: "plugins", ...apiOverrides }, {
      get: (obj, key) => obj[key] ?? (async () => { calls.push(key); return []; }),
    });
    if (id === "./settings/appearancePreferences") return { useInteractionPreferences: () => ({ spellCheck: true }) };
    if (id === "./UserMarkdown") return { hasUserMarkdown: () => false };
    if (id === "../hooks/useComposerModelSettings") return { useComposerModelSettings: () => ({
      modelOptions: [model], activeModelOptions: [model], selectedModel: "deepseek", selectedThinking: "high",
      switching: false, chooseModel() {}, chooseThinking() {},
    }) };
    if (id === "./composerSlashToken") return load(path.resolve(path.dirname(file), "composerSlashToken.ts"), (_id, require) => require(_id));
    if (id === "./composerSendPolicy") return load(path.resolve(path.dirname(file), "composerSendPolicy.ts"), (_id, require) => require(_id));
    if (id === "./composerPreferences") return {
      useComposerPreferences: () => ({ ready: preferencesReady, preferences: { long_text_protection: false, follow_up_behavior: "queue" } }),
      loadComposerPreferences: async () => {},
    };
    if (id === "../pet/command") return { parsePetCommand: () => null };
    if (id === "./ui/MessageSendMotionContext") return { useMessageSendMotion: () => null };
    if (id === "./ui/motion") return { MOTION: {} };
    if (id === "./shadcn/utils") return { cn: (...items) => items.filter(Boolean).join(" ") };
    if (id === "react/jsx-runtime") return native(id);
    return components;
  });
  global.window = { addEventListener(name, handler) { handlers.set(name, handler); }, removeEventListener() {} };
  global.document = { addEventListener() {}, removeEventListener() {} };
  const tree = Composer({ value: "/tmp/@server", onChange() {}, onSubmit() {}, controls, ...overrides });
  effects.forEach(fn => fn());
  const nodes = [];
  function visit(node) { if (Array.isArray(node)) return node.forEach(visit); if (!node?.props) return; nodes.push(node); visit(node.props.children); }
  visit(tree);
  return { calls, nodes, stateWrites, handlers };
}

test("Appearance uses the real model and context controls without sending, attaching or compacting", () => {
  const { nodes, handlers } = mount("appearance-preview", true, {
    onCompact: assert.fail, onSubmit: assert.fail, value: "preview",
  });
  const control = type => nodes.find(node => node.type === type).props;
  assert.equal(control("ModelThinkingSelector").modelOnly, false);
  assert.equal(control("ContextCapacityIndicator").onCompact, undefined);
  assert.equal(control("ComposerAttachButton").disabled, true);
  assert.equal(handlers.has("deepagent:annotation"), false);
  const send = nodes.find(node => node.props["aria-label"] === "composer.send");
  assert.equal(send.props.disabled, true);
  assert.ok(!nodes.some(node => node.type === "input" && node.props.type === "file"));
});

test("only an idle conversation offers its compact action", () => {
  const onCompact = () => {};
  for (const busy of [false, true]) {
    const { nodes } = mount("full", true, { onCompact, busy });
    const context = nodes.find(node => node.type === "ContextCapacityIndicator");
    assert.equal(context.props.onCompact, busy ? undefined : onCompact);
  }
});

test("full composers keep one microphone with or without text and preserve stop and keyboard follow-ups", async () => {
  for (const value of ["", "draft"]) {
    const { nodes } = mount("full", true, { value });
    assert.equal(nodes.filter(node => node.props["aria-label"] === "composer.voice.start" && !node.props.disabled).length, 1);
    assert.ok(!nodes.some(node => node.props["aria-label"] === "composer.send"));
  }
  const queued = [];
  const { nodes } = mount("full", true, {
    value: "next", busy: true, onStop() {},
    onFollowUp: async (behavior, _a, _s, _m, text) => { queued.push([behavior, text]); return true; },
  });
  assert.equal(nodes.filter(node => node.props["aria-label"] === "composer.stop").length, 1);
  assert.ok(!nodes.some(node => node.props["aria-label"] === "composer.voice.start"));
  const editor = nodes.find(node => node.type === "textarea");
  editor.props.onKeyDown({ key: "Enter", nativeEvent: {}, preventDefault() {} });
  assert.deepEqual(queued, [["queue", "next"]]);
});

test("model-only Composer retains the main editor, model picker and submit but no local tools or scans", () => {
  const { calls, nodes } = mount("model-only");
  assert.deepEqual(calls, [], "remote input must not load local skills, permission menus, plugins or file search");
  assert.ok(nodes.some(node => node.type === "InputSurface"));
  assert.ok(nodes.some(node => node.type === "textarea" && /composer-textarea/.test(node.props.className)));
  assert.ok(nodes.some(node => node.type === "ModelThinkingSelector"));
  assert.ok(nodes.some(node => node.props["aria-label"] === "composer.send"));
  assert.ok(nodes.every(node => !["ComposerAttachButton", "ContextCapacityIndicator", "ComposerSuggestPanel"].includes(node.type)));
  assert.ok(nodes.filter(node => node.type === "textarea").every(node => typeof node.props.onPaste === "function"));
  assert.ok(nodes.some(node => node.type === "ComposerAttachmentList"));
});

test("an unavailable queue host never disables ordinary message submission", () => {
  const { nodes } = mount("model-only", false);
  const send = nodes.find(node => node.type === "button" && node.props["aria-label"] === "composer.send");
  assert.ok(send);
  assert.equal(send.props.disabled, false);
});

test("one primary button switches from stop to send as a running conversation gets a draft", async () => {
  for (const value of ["", "   ", "follow up"]) {
    let stopped = 0, queued = 0;
    const { nodes } = mount("model-only", true, { value, busy: true,
      onStop: () => { stopped++; }, onFollowUp: async () => { queued++; return true; },
    });
    const actions = nodes.filter(node => ["composer.send", "composer.stop"].includes(node.props["aria-label"]));
    assert.equal(actions.length, 1, "there must never be a second stop or send button");
    const action = actions[0];
    assert.equal(action.props["aria-label"], value.trim() ? "composer.send" : "composer.stop");
    assert.equal(action.props.disabled, false);
    await action.props.onClick();
    assert.equal(stopped, value.trim() ? 0 : 1);
    assert.equal(queued, value.trim() ? 1 : 0);
  }
});

test("an empty idle draft disables send; a stopping run does not turn new text back into stop", () => {
  const idle = mount("model-only", true, { value: "" }).nodes;
  assert.equal(idle.find(node => node.props["aria-label"] === "composer.send").props.disabled, true);
  const running = mount("model-only", true, { value: "next", busy: true, stopping: true, onStop() {}, onFollowUp() {} }).nodes;
  const send = running.find(node => node.props["aria-label"] === "composer.send");
  assert.ok(send);
  assert.equal(send.props.disabled, false);
  assert.ok(!running.some(node => node.props["aria-label"] === "composer.stop"));
});

test("permissions only render the three existing approval modes", async () => {
  for (const [preset, expected] of [["auto_review", "auto"], ["full_access", "full"], ["default", "default"]]) {
    const host = mount("full", true, {}, { getActivePermissionPreset: async () => preset });
    await new Promise(setImmediate);
    assert.equal(host.stateWrites.findLast(value => value?.id)?.id, expected);
    assert.ok(!host.calls.includes("getSettings"));
  }
  const source = fs.readFileSync(path.resolve(__dirname, "../src/components/Composer.tsx"), "utf8");
  assert.doesNotMatch(source, /customPermission|effective_permission_preset/);
});
