const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

const source = fs.readFileSync(path.join(__dirname, "../src/components/OnboardingWizard.tsx"), "utf8");
const ast = ts.createSourceFile("OnboardingWizard.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
let handler;
function visit(node) {
  if (ts.isVariableDeclaration(node) && node.name.getText(ast) === "handleConnect") handler = node.initializer.getText(ast);
  ts.forEachChild(node, visit);
}
visit(ast);
assert.ok(handler);
const compiled = ts.transpileModule(`module.exports = ${handler};`, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;

function fixture(overrides = {}) {
  const calls = [], module = { exports: {} };
  const context = {
    module, apiKey: " synthetic-key ", providerId: "layso",
    connectPendingRef: { current: false }, movingRef: { current: false },
    mountedRef: { current: true }, reducedMotion: true, ONBOARDING_EASE: [],
    isTauri: () => true, console: { error() {} },
    message: { error: text => calls.push(["notice", text]) },
    setIsConnecting: value => calls.push(["busy", value]),
    setConnectError: value => calls.push(["error", value]),
    setConnectState() {}, connectAnimation: { start: async () => {} },
    inputRef: { current: { focus() {} } }, goToStep: value => calls.push(["step", value]),
    connectHarnessProvider: async (...args) => { calls.push(["connect", ...args]); },
    ...overrides,
  };
  vm.runInNewContext(compiled, context);
  return { connect: module.exports, calls };
}

for (const providerId of ["layso", "deepseek"]) {
  test(`a valid ${providerId} key advances directly to theme setup`, async () => {
    const { connect, calls } = fixture({ providerId });
    await connect();
    assert.deepEqual(calls.filter(call => ["connect", "step"].includes(call[0])), [
      ["connect", providerId, "synthetic-key"], ["step", 1],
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
  assert.ok(calls.some(call => call[0] === "error" && call[1]));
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
    module, URL, HARNESS_PROTOCOLS: ["responses", "chat_completions", "messages"],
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
