const assert = require("node:assert/strict");
const test = require("node:test");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const ts = require("typescript");

function mount(controls, preferencesReady = true) {
  const effects = [], calls = [];
  const hooks = {
    useState: value => [typeof value === "function" ? value() : value, () => {}],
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
    if (id === "../api") return new Proxy({ SETTINGS_CHANGED_EVENT: "settings", PLUGINS_CHANGED_EVENT: "plugins" }, {
      get: (obj, key) => obj[key] ?? (async () => { calls.push(key); return []; }),
    });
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
  global.window = { addEventListener() {}, removeEventListener() {} };
  global.document = { addEventListener() {}, removeEventListener() {} };
  const tree = Composer({ value: "/tmp/@server", onChange() {}, onSubmit() {}, controls });
  effects.forEach(fn => fn());
  const nodes = [];
  function visit(node) { if (Array.isArray(node)) return node.forEach(visit); if (!node?.props) return; nodes.push(node); visit(node.props.children); }
  visit(tree);
  return { calls, nodes };
}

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
