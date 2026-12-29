const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

const source = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingWizard.tsx"), "utf8");
const ast = ts.createSourceFile("OnboardingWizard.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const wizardHandlers = {};
function visit(node) {
  if (ts.isVariableDeclaration(node) && ["waitConnectMotion", "applyProvider", "handleConnect"].includes(node.name.getText(ast))) {
    wizardHandlers[node.name.getText(ast)] = node.initializer.getText(ast);
  }
  ts.forEachChild(node, visit);
}
visit(ast);
assert.ok(wizardHandlers.waitConnectMotion && wizardHandlers.applyProvider && wizardHandlers.handleConnect);
const compiled = ts.transpileModule(
  `const waitConnectMotion = ${wizardHandlers.waitConnectMotion};
const handleConnect = ${wizardHandlers.handleConnect};
const applyProvider = ${wizardHandlers.applyProvider};
module.exports = { connect: handleConnect, applyProvider };`,
  { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } },
).outputText;

function fixture(overrides = {}) {
  const calls = [], module = { exports: {} };
  const context = {
    module, t: key => require("../src/locales/zh.json").onboarding[key.split(".")[1]], apiKey: " synthetic-key ", providerId: "layso",
    connectPendingRef: { current: false }, connectTimerRef: { current: null },
    movingRef: { current: false }, mountedRef: { current: true },
    reducedMotion: true, ONBOARDING_EASE: [], setTimeout, clearTimeout,
    isTauri: () => true, console: { error() {} },
    message: { error: text => calls.push(["notice", text]) },
    setApiKey: value => calls.push(["apiKey", value]),
    setKeyVisible: value => calls.push(["keyVisible", value]),
    setProviders: updater => calls.push(["providers", typeof updater === "function" ? updater([]) : updater]),
    setProviderId: value => calls.push(["providerId", value]),
    setIsConnecting: value => calls.push(["busy", value]),
    setConnectError: value => calls.push(["error", value]),
    setConnectState: value => calls.push(["state", value]),
    inputRef: { current: { focus() { calls.push(["focus"]); } } },
    goToStep: value => calls.push(["step", value]),
    connectHarnessProvider: async (...args) => { calls.push(["connect", ...args]); },
    ...overrides,
  };
  vm.runInNewContext(compiled, context);
  return { ...module.exports, calls };
}

for (const providerId of ["layso", "deepseek"]) {
  test(`a valid ${providerId} key advances directly to theme setup`, async () => {
    const { connect, calls } = fixture({ providerId });
    await connect();
    assert.deepEqual(calls.filter(call => ["connect", "state", "step"].includes(call[0])), [
      ["connect", providerId, "synthetic-key"],
      ["state", "connecting"],
      ["state", "success"],
      ["step", 1],
    ]);
  });
}

test("onboarding prevents duplicate validation and stays on the API page if it fails", async () => {
  let release, validations = 0;
  const pending = new Promise((_, reject) => { release = () => reject(new Error("fixture key rejected")); });
  const { connect, calls } = fixture({ connectHarnessProvider: () => { validations++; return pending; } });
  const first = connect();
  await connect();
  assert.equal(validations, 1);
  release();
  await first;
  assert.equal(calls.some(call => call[0] === "step"), false);
  assert.equal(calls.some(call => call[0] === "state" && call[1] === "success"), false);
  assert.deepEqual(calls.filter(call => call[0] === "state").slice(-2), [["state", "connecting"], ["state", "error"]]);
  assert.ok(calls.some(call => call[0] === "focus"), "failed validation should return focus to the API key");
  assert.ok(calls.some(call => call[0] === "error" && call[1]));
  assert.ok(calls.some(call => call[0] === "notice" && call[1].includes("连接失败")));
});

test("confirming provider sheet verifies the API key before showing success and advancing", async () => {
  let releaseValidation;
  const timers = [];
  const pendingValidation = new Promise(resolve => { releaseValidation = resolve; });
  const { applyProvider, calls } = fixture({
    reducedMotion: false,
    setTimeout: (fn, ms) => {
      const token = { fn, ms };
      timers.push(token);
      calls.push(["wait", ms]);
      return token;
    },
    clearTimeout() {},
    connectHarnessProvider: (...args) => { calls.push(["connect", ...args]); return pendingValidation; },
  });
  const route = { id: "responses-custom", channel: "responses协议", modelUrl: "https://api.deepseek.com", protocol: "responses", enabled: true, logo: "", websiteUrl: "", balanceKind: "official" };
  applyProvider(route, "sk-valid-key");
  // Backend validation starts immediately. Keep the previous state until the sheet fades out.
  assert.deepEqual(calls.filter(call => ["connect", "wait", "state"].includes(call[0])), [
    ["state", "idle"],
    ["connect", "responses-custom", "sk-valid-key"],
    ["wait", 100],
  ]);
  timers.shift().fn();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.filter(call => ["state", "step"].includes(call[0])), [
    ["state", "idle"],
    ["state", "connecting"],
  ]);
  // Still verifying: must not show success checkmark or advance before backend resolves.
  releaseValidation();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(calls.some(call => call[0] === "state" && call[1] === "success"), true);
  assert.equal(calls.some(call => call[0] === "step"), false, "holds the checkmark briefly before advancing");
  assert.equal(timers[0].ms, 420);
  timers.shift().fn();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.filter(call => call[0] === "step"), [["step", 1]]);
});

test("confirming provider sheet with a rejected API key never shows success or advances", async () => {
  const { applyProvider, calls } = fixture({
    connectHarnessProvider: async (...args) => {
      calls.push(["connect", ...args]);
      throw new Error("401 unauthorized");
    },
  });
  const route = { id: "responses-custom", channel: "responses协议", modelUrl: "https://api.deepseek.com", protocol: "responses", enabled: true, logo: "", websiteUrl: "", balanceKind: "official" };
  applyProvider(route, "sk-bad-key");
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.filter(call => call[0] === "connect"), [["connect", "responses-custom", "sk-bad-key"]]);
  assert.equal(calls.some(call => call[0] === "state" && call[1] === "success"), false);
  assert.equal(calls.some(call => call[0] === "step"), false);
  assert.deepEqual(calls.filter(call => call[0] === "state").slice(-2), [["state", "connecting"], ["state", "error"]]);
  assert.ok(calls.some(call => call[0] === "focus"), "failed validation should return focus to the API key");
  assert.ok(calls.some(call => call[0] === "notice" && call[1].includes("连接失败")));
});

const sheetSource = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingProviderSheet.tsx"), "utf8");
const sheetAst = ts.createSourceFile("sheet.tsx", sheetSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const functions = {};
function visitSheet(node) {
  if (ts.isFunctionDeclaration(node) && ["providerDraft", "validateProviderDraft", "reportError", "apply"].includes(node.name?.text)) {
    functions[node.name.text] = node.getText(sheetAst).replace(/^export /, "");
  }
  ts.forEachChild(node, visitSheet);
}
visitSheet(sheetAst);
const sheetCompiled = ts.transpileModule(`${Object.values(functions).join("\n")}\nmodule.exports = { providerDraft, validateProviderDraft, apply };`, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;
const provider = { id: "deepseek", channel: "DeepSeek", modelUrl: "https://api.deepseek.com", protocol: "responses", enabled: true, logo: "", websiteUrl: "", balanceKind: "official" };
function sheetFixture(overrides = {}) {
  const calls = [], module = { exports: {} };
  const context = {
    module, t: key => require("../src/locales/zh.json").onboarding[key.split(".")[1]], URL, HARNESS_PROTOCOLS: ["responses", "chat_completions", "messages"],
    draft: { ...provider, apiKey: null }, draftKey: " synthetic-sheet-key ", providers: [provider],
    pending: { current: false }, mounted: { current: true }, isTauri: () => true,
    setError: value => calls.push(["error", value]), setSaving() {},
    message: { error: text => calls.push(["notice", text]) },
    setOpen: value => calls.push(["open", value]), onApplied: (value, key) => calls.push(["applied", value, key]),
    saveHarnessProvider: async input => { calls.push(["save", input]); return { ...input, id: input.id ?? "custom-1" }; },
    ...overrides,
  };
  vm.runInNewContext(sheetCompiled, context);
  return { ...module.exports, calls };
}

test("provider drafts preserve configured routes and never copy credentials", () => {
  const { providerDraft } = sheetFixture();
  const draft = providerDraft({ ...provider, protocol: "messages", hasApiKey: true, apiKey: "must-not-copy" });
  assert.equal(draft.protocol, "messages");
  assert.equal(draft.modelUrl, provider.modelUrl);
  assert.equal(draft.apiKey, null);
  assert.equal(providerDraft().id, null);
  assert.equal(providerDraft().channel, "");
});

test("configuration rejects incomplete or credential-bearing routes but permits local HTTP services", () => {
  const { validateProviderDraft } = sheetFixture();
  for (const modelUrl of ["", "api.example.com", "file:///tmp/key", "https://key@example.com", "https://example.com/?api_key=key", "https://example.com/#key"]) {
    assert.ok(validateProviderDraft({ ...provider, modelUrl }), modelUrl);
  }
  assert.ok(validateProviderDraft({ ...provider, channel: " " }));
  assert.ok(validateProviderDraft({ ...provider, protocol: "unknown" }));
  assert.equal(validateProviderDraft({ ...provider, modelUrl: "http://localhost:8080/v1" }), "");
});

test("selecting an existing route applies it without rewriting the registry or authenticating", async () => {
  const { apply, calls } = sheetFixture();
  await apply();
  assert.deepEqual(calls.map(call => call[0]), ["open", "applied"]);
  assert.equal(calls[1][1], provider);
  assert.equal(calls[1][2], "synthetic-sheet-key");
});

test("sheet requires a key before applying or saving a route", async () => {
  const { apply, calls } = sheetFixture({ draftKey: "  " });
  await apply();
  assert.equal(calls.some(call => ["save", "open", "applied"].includes(call[0])), false);
  assert.ok(calls.some(call => call[0] === "error" && call[1].includes("API Key")));
  assert.ok(calls.some(call => call[0] === "notice" && call[1].includes("API Key")));
  await apply();
  assert.equal(calls.filter(call => call[0] === "notice").length, 2, "repeated submissions still show a notification");
});

test("custom configuration waits for persistence and sends no API key", async () => {
  let resolve;
  const pending = new Promise(done => { resolve = done; });
  let input, saves = 0;
  const { apply, calls } = sheetFixture({
    draft: { ...provider, id: null, channel: " Custom ", modelUrl: " https://example.com/v1 " },
    saveHarnessProvider: value => { input = value; saves++; return pending; },
  });
  const first = apply();
  await apply();
  assert.equal(saves, 1);
  assert.equal(calls.some(call => call[0] === "applied"), false);
  assert.equal(input.apiKey, null);
  assert.equal(input.channel, "Custom");
  assert.equal(input.modelUrl, "https://example.com/v1");
  resolve({ ...input, id: "custom-1" });
  await first;
  assert.equal(calls.find(call => call[0] === "applied")[1].id, "custom-1");
  assert.equal(calls.find(call => call[0] === "applied")[2], "synthetic-sheet-key");
});

test("failed configuration persistence keeps the sheet open and does not expose raw errors", async () => {
  const { apply, calls } = sheetFixture({ draft: { ...provider, id: null }, saveHarnessProvider: async () => { throw new Error("secret-key"); } });
  await apply();
  assert.equal(calls.some(call => ["open", "applied"].includes(call[0])), false);
  assert.ok(calls.some(call => call[0] === "error" && call[1]));
  assert.equal(JSON.stringify(calls).includes("secret-key"), false);
  assert.ok(calls.some(call => call[0] === "notice" && call[1].includes("配置保存失败")));
});

test("a completed save cannot apply configuration to an unmounted wizard", async () => {
  const { apply, calls } = sheetFixture({ draft: { ...provider, id: null }, mounted: { current: false } });
  await apply();
  assert.equal(calls.some(call => ["open", "applied"].includes(call[0])), false);
});

test("reloading while onboarding is active covers the workspace and title bar before the wizard chunk loads", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "../src/main.tsx"), "utf8");
  const appSource = fs.readFileSync(path.join(__dirname, "../src/App.tsx"), "utf8");
  const stylesSource = fs.readFileSync(path.join(__dirname, "../src/styles.css"), "utf8");
  assert.match(mainSource, /isOnboardingPending\(/);
  assert.match(mainSource, /onboarding-overlay onboarding-suspense-cover/);
  const onboardingBlock = appSource.slice(appSource.indexOf("{showOnboarding && ("));
  assert.equal(onboardingBlock.includes("fallback={null}"), false, "lazy OnboardingWizard must not leave workspace uncovered");
  assert.match(onboardingBlock, /onboarding-overlay onboarding-suspense-cover/);
  assert.match(appSource, /className="app-workspace"[\s\S]{0,160}inert=\{showOnboarding \|\| undefined\}/);
  assert.match(stylesSource, /\.onboarding-suspense-cover\s*\{[^}]*background-color:\s*var\(--theme-bg\)/);
  assert.match(stylesSource, /body:has\(\.onboarding-overlay\)\s*\.app-titlebar\s*\{[^}]*background-color:\s*var\(--theme-bg\)\s*!important/);
});

test("onboarding uses four local photo backgrounds and the shared Arc CardStack", () => {
  const bannerSource = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingBanner.tsx"), "utf8");
  const styles = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingBanner.css"), "utf8");
  assert.match(source, /<OnboardingBanner\s*\/>/);
  assert.match(bannerSource, /from "\.\/arc\/card-stack\/card-stack"/);
  assert.match(bannerSource, /\bloop\b/);
  assert.match(bannerSource, /\bfullBleed\b/);
  assert.doesNotMatch(bannerSource, /banner-\d+\.svg/);
  const scenes = [...bannerSource.matchAll(/\{ id: "([^"]+)" \}/g)].map(match => match[1]);
  assert.equal(new Set(scenes).size, 4);
  for (const id of scenes) {
    const asset = `/onboarding/${id}.webp`;
    assert.ok(styles.includes(`[data-scene="${id}"]`) && styles.includes(asset), `missing background: ${id}`);
    assert.ok(fs.statSync(path.join(__dirname, "../public", asset)).size > 0);
  }
});

test("the original theme buttons use the shared sweep", () => {
  const appearance = fs.readFileSync(path.join(__dirname, "../src/components/settings/AppearanceThemeSection.tsx"), "utf8");
  assert.match(source, /useThemeSweep\(mode, setMode\)/);
  assert.match(source, /<OnboardingChoices label=\{t\("onboarding\.themeLabel"\)\} value={mode} layout="theme" onChange={selectTheme}/);
  assert.match(appearance, /useThemeSweep\(config\.mode, setMode\)/);
  assert.match(appearance, /onChange={selectTheme}\s+indicatorLayoutId="appearance-theme-mode"/);
});

test("onboarding inserts backend-filtered resource initialization before sandbox permissions", () => {
  const installSource = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingSandboxInstall.tsx"), "utf8");
  const installAst = ts.createSourceFile("OnboardingSandboxInstall.tsx", installSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let phaseFn;
  function findPhaseFn(node) {
    if (ts.isFunctionDeclaration(node) && node.name?.text === "phaseFromSandboxStatus") {
      phaseFn = node.getText(installAst).replace(/^export /, "");
    }
    ts.forEachChild(node, findPhaseFn);
  }
  findPhaseFn(installAst);
  assert.ok(phaseFn, "phaseFromSandboxStatus must exist");
  const phaseMod = { exports: {} };
  vm.runInNewContext(
    ts.transpileModule(`${phaseFn}\nmodule.exports = { phaseFromSandboxStatus };`, {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
    }).outputText,
    { module: phaseMod, exports: phaseMod.exports },
  );
  const { phaseFromSandboxStatus } = phaseMod.exports;
  assert.equal(phaseFromSandboxStatus({ platform: "fixture", backend: "linux_bubblewrap", supported: false, ready: false, message: "" }), "unsupported");
  assert.equal(phaseFromSandboxStatus({ platform: "fixture", backend: "linux_bubblewrap", supported: true, ready: true, message: "" }), "ready");
  assert.equal(phaseFromSandboxStatus({ platform: "fixture", backend: "linux_bubblewrap", supported: true, ready: false, message: "" }), "unavailable");

  assert.match(installSource, /from "\.\/arc\/progress\/progress"/);
  assert.match(installSource, /onboardingResources/);
  assert.match(installSource, /runtimeInstall/);
  assert.match(installSource, /current.kind === "plugin"\)\s*\{\s*await initializePluginDependencies\(current.id\)/);
  const backend = fs.readFileSync(path.join(__dirname, "../src-tauri/src/lib.rs"), "utf8");
  const detection = backend.slice(backend.indexOf("fn onboarding_resources("), backend.indexOf("fn initialize_plugin_dependencies("));
  assert.match(detection, /service\.missing_sdks\(\)[\s\S]*for runtime in missing[\s\S]*pending_builtin_dependencies\(\)[\s\S]*kind: "plugin"/);
  assert.match(installSource, /runtimeProgressSubscribe/);
  assert.doesNotMatch(installSource, /sandboxInitialize/);
  assert.match(installSource, /sandboxUnavailable/);
  assert.match(installSource, /sandboxBackend/);
  assert.doesNotMatch(installSource, /sandboxie/, "onboarding sandbox step must use the native sandbox API");
  assert.doesNotMatch(detection, /kind:\s*"sandbox"/, "the bundled backend is detected, not installed");
  assert.match(installSource, /onboarding-resource-timeline/);
  assert.match(installSource, /resources\.length === 0 \? null :/);
  assert.match(installSource, /onNoResources/);
  assert.match(installSource, /data-status=\{resource\.status\}/);
  assert.match(installSource, /resource\.status === "pending"/);
  const onboardingStyles = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingWizard.css"), "utf8");
  assert.match(onboardingStyles, /\.onboarding-resource-timeline\s*\{[^}]*max-height:\s*248px/);
  assert.doesNotMatch(onboardingStyles, /\.onboarding-resource-timeline\s*\{[^}]*[;\s]height:\s*248px/);
  assert.doesNotMatch(onboardingStyles, /\.onboarding-resource-timeline\s*\{[^}]*[;\s]min-height:\s*248px/);
  assert.match(fs.readFileSync(path.join(__dirname, "../../../crates/deepagent-app-core/src/runtime_service/mod.rs"), "utf8"), /pub fn has_local_capability\(/);
  assert.match(fs.readFileSync(path.join(__dirname, "../../../crates/deepagent-app-core/src/runtime_service/mod.rs"), "utf8"), /self\.has_local_capability\(cap\)/);
  assert.match(source, /title: t\("onboarding\.resourceInit"\)[\s\S]*title: t\("onboarding\.permissions"\)/);
  assert.match(source, /resourceInitSkipped/);
  assert.match(source, /const skipResourceInit = \(\) =>/);
  assert.match(source, /const skipResourceInit = \(\) =>[\s\S]*movingRef\.current = false[\s\S]*setMoving\(false\)[\s\S]*setStep\(4\)/);
  assert.match(source, /onNoResources=\{skipResourceInit\}/);
  assert.match(source, /step === 5 \?/);
});
