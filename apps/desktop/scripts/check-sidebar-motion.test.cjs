const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const ts = require("typescript");

const source = ts.createSourceFile("App.tsx", readFileSync(join(__dirname, "../src/App.tsx"), "utf8"),
  ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);

function callback(name, environment) {
  let body;
  function visit(node, inDirectoryFrame) {
    const inside = inDirectoryFrame || (ts.isFunctionDeclaration(node) && node.name?.text === "DirectoryFrame");
    if (inside && ts.isVariableDeclaration(node) && node.name.getText(source) === name) {
      assert.ok(ts.isCallExpression(node.initializer));
      body = node.initializer.arguments[0];
    }
    ts.forEachChild(node, child => visit(child, inside));
  }
  visit(source, false);
  assert.ok(body, `missing ${name}`);
  const code = ts.transpileModule(`exports.action = ${body.getText(source)};`, {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const context = { exports: {}, ...environment };
  vm.runInNewContext(code, context);
  return context.exports.action;
}

function fixture() {
  const state = { open: true, focus: 0 };
  return { state, environment: {
    setIsSidebarOpen(next) { state.open = typeof next === "function" ? next(state.open) : next; },
    runUiTransition() { assert.fail("sidebar resizing must not create top-layer snapshots outside the rounded frame"); },
    requestAnimationFrame(fn) { fn(); },
    document: { querySelector(selector) {
      assert.equal(selector, '[data-sidebar-toggle="titlebar"]');
      return { focus() { state.focus++; } };
    } },
  } };
}

test("rapid sidebar toggles update synchronously without a page screenshot transition", () => {
  const { state, environment } = fixture();
  const toggle = callback("toggle", environment);
  for (const expected of [false, true, false, true, false]) {
    toggle();
    assert.equal(state.open, expected);
  }
});

test("sidebar dismissal retains focus return without starting a page screenshot transition", () => {
  const { state, environment } = fixture();
  const dismiss = callback("dismiss", environment);
  dismiss(); dismiss();
  assert.equal(state.open, false);
  assert.equal(state.focus, 2);
});

function viewport({ native = true, open = true } = {}) {
  let effect;
  function visit(node) {
    if (ts.isCallExpression(node) && node.expression.getText(source) === "useEffect"
      && node.arguments[0]?.getText(source).includes('const media = window.matchMedia')) effect = node.arguments[0].getText(source);
    ts.forEachChild(node, visit);
  }
  visit(source); assert.ok(effect, 'test the actual directory breakpoint subscription');
  const listeners = new Map(), pending = [];
  const state = { open, customizeOpen: true, compact: false, writes: 0 };
  const compactRef = { current: false };
  const media = { matches: false, addEventListener: (key, fn) => listeners.set(key, fn), removeEventListener: key => listeners.delete(key) };
  const context = {
    document: { addEventListener: (key, fn) => listeners.set(key, fn), removeEventListener: key => listeners.delete(key) },
    window: { ...(native ? { __TAURI_INTERNALS__: {} } : {}), matchMedia: () => media,
      addEventListener: (key, fn) => listeners.set(key, fn), removeEventListener: key => listeners.delete(key) },
    require: () => ({ getCurrentWindow: () => ({ isMinimized: () => new Promise(resolve => pending.push(resolve)) }) }),
    readLeftSidebarOpen: () => open, compactRef, console,
    setIsCompactLayout: value => { state.compact = value; compactRef.current = value; state.writes++; },
    setDirectoryOpen: value => { state.open = value; state.writes++; },
    setCustomizeOpen: value => { state.customizeOpen = value; state.writes++; },
  };
  const cleanup = vm.runInNewContext(ts.transpileModule(`(${effect})()`, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  }).outputText, context);
  return { state, pending, cleanup, change(matches) { media.matches = matches; (listeners.get('change') ?? listeners.get('resize'))(); } };
}
const tick = () => new Promise(setImmediate);

test('minimize and restore preserve both expanded and collapsed sidebar intent', async () => {
  for (const open of [true, false]) {
    const h = viewport({ open }); h.change(true); await tick();
    assert.equal(h.state.open, open, 'minimized metrics must not close the directory');
    assert.equal(h.state.compact, false);
    h.pending.splice(0).forEach(resolve => resolve(true)); await tick();
    h.change(false); await tick(); h.pending.splice(0).forEach(resolve => resolve(false)); await tick();
    assert.equal(h.state.open, open); assert.equal(h.state.compact, false);
    h.cleanup();
  }
});

test('late native resize replies cannot replay a compact transition after restore or unmount', async () => {
  const h = viewport(); h.change(true); await tick();
  h.change(false); h.pending.splice(0).forEach(resolve => resolve(false)); await tick();
  assert.equal(h.state.open, true); assert.equal(h.state.compact, false);
  h.change(true); await tick(); h.cleanup();const before=h.state.writes;
  h.pending.splice(0).forEach(resolve => resolve(false));await tick();assert.equal(h.state.writes,before);
});

test('genuine compact browser layouts still close and restore the directory', () => {
  const h = viewport({ native: false }); h.change(true);
  assert.equal(h.state.open, false); assert.equal(h.state.compact, true);
  h.change(false); assert.equal(h.state.open, true);assert.equal(h.state.compact,false);h.cleanup();
});

test('customize routes remain available when the conversation directory was collapsed', () => {
  const h = viewport({ native: false, open: false });
  h.change(true);
  assert.equal(h.state.customizeOpen, false);
  h.change(false);
  assert.equal(h.state.customizeOpen, true);
  assert.equal(h.state.open, false);
  h.cleanup();
});

test('a non-minimized native window can still enter a genuine compact layout', async () => {
  const h=viewport();h.change(true);await tick();
  assert.equal(h.pending.length,1);h.pending[0](false);await tick();
  assert.equal(h.state.compact,true);assert.equal(h.state.open,false);h.cleanup();
});
