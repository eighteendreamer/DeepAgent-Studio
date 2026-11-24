const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

// Exercise the actual Arc event handlers, with deterministic motion values.
// Browser acceptance separately checks layout, pointer capture and mounted drafts.
const source = ts.createSourceFile("resizable-panels.tsx", readFileSync(join(__dirname,
  "../src/components/arc/resizable-panels/resizable-panels.tsx"), "utf8"),
ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const names = ["resolve", "limits", "remember", "updateCollapsed", "setCollapsedPair", "modeOf",
  "finish", "restore", "collapse", "restoreTo", "onKeyDown", "velocityOf", "axisPosition"];
const functions = new Map();
function visit(node) {
  if (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) functions.set(node.name.text, node.getText(source));
  ts.forEachChild(node, visit);
}
visit(source);
for (const name of names) assert.ok(functions.has(name), `missing production handler ${name}`);
const code = ts.transpileModule([...functions.values()].join("\n") + `\nexports.handlers = {${names.join(",")}};`, {
  compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS },
}).outputText;

function fixture(side = "left") {
  const calls = [], values = side === "left" ? [256, 944] : [800, 400];
  const configs = side === "left"
    ? [{ minSize: 200, maxSize: 360, collapsible: true }, { minSize: 500 }]
    : [{ minSize: 500 }, { minSize: 280, collapsible: true }];
  configs.forEach((config, index) => { config.onCollapsedChange = value => calls.push(["collapsed", index, value]); });
  const collapsedRef = { current: [false, false] }, drag = { current: null };
  const target = { captured: true, hasPointerCapture: () => target.captured,
    releasePointerCapture() { target.captured = false; } };
  const state = { vertical: side === "bottom", configs, configsRef: { current: configs }, collapsedRef, drag, calls, values, target,
    restoreSizes: { current: [256, 400] }, goals: { current: null }, motionTokens: { spring: { snappy: {}, smooth: {} } },
    STEP: 16, BIG_STEP: 64,
    clamp: (value, min, max) => Math.min(max, Math.max(min, value)),
    collapseAt: min => min - Math.max(min * .5, 40),
    band: (value, lo, hi) => Math.min(hi, Math.max(lo, value)),
    project: velocity => velocity * .099,
    minOf: index => configs[index].minSize,
    maxOf: index => configs[index].maxSize ?? Infinity,
    sizes: values.map((_, index) => ({ get: () => values[index], isAnimating: () => false })),
    begin: () => [...values],
    glide(targets) { targets.forEach((value, index) => { if (value !== null) values[index] = value; }); calls.push(["glide", ...values]); },
    setCollapsed: value => calls.push(["state", ...value]),
    setResizing: value => calls.push(["resizing", value]),
    commit: () => calls.push(["commit"]),
    exports: {},
  };
  vm.runInNewContext(code, state);
  const event = (position = 0) => ({ clientX: side === "bottom" ? 99 : position, clientY: side === "bottom" ? position : 99, pointerId: 1, timeStamp: 200, currentTarget: target, preventDefault() {} });
  const startDrag = () => { drag.current = { handle: 0, pointer: 1, startX: 0, a0: values[0], b0: values[1],
    pair: 1200, lo: configs[0].minSize, hi: 1200 - configs[1].minSize,
    mode: "open", startMode: "open", moved: true, samples: [] }; };
  return { ...state, ...state.exports.handlers, event, startDrag };
}

test("leftward drag closes the directory and notifies its toolbar exactly once", () => {
  const h = fixture(); h.startDrag();
  h.finish(h.event(-400), false);
  assert.deepEqual(h.values, [0, 1200]);
  assert.equal(h.collapsedRef.current[0], true);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), [["collapsed", 0, true]]);
  assert.equal(h.target.captured, false);
});

test("rightward drag closes the workbench and gives its width back to the conversation", () => {
  const h = fixture("right"); h.startDrag();
  h.finish(h.event(500), false);
  assert.deepEqual(h.values, [1200, 0]);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), [["collapsed", 1, true]]);
});

test("a cancelled pointer drag restores both widths and leaves toolbar state unchanged", () => {
  const h = fixture(); h.startDrag();
  h.finish(h.event(-700), true);
  assert.deepEqual(h.values, [256, 944]);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), []);
  assert.equal(h.drag.current, null);
});

test("reversing a collapse gesture before release leaves the directory open", () => {
  const h = fixture(); h.startDrag(); h.drag.current.mode = "before";
  h.finish(h.event(30), false);
  assert.deepEqual(h.values, [286, 914]);
  assert.equal(h.collapsedRef.current[0], false);
});

test("the toolbar restores the previous directory width after collapse", () => {
  const h = fixture(); h.collapse(0, "before");
  h.restore(0, "before");
  assert.deepEqual(h.values, [256, 944]);
  assert.equal(h.collapsedRef.current[0], false);
});

test("external toolbar toggles and repeated gestures use the same collapse state", () => {
  const h = fixture("right");
  h.collapse(0, "after"); h.setCollapsedPair(0, "after");
  h.restore(0, "after");
  assert.deepEqual(h.values, [800, 400]);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), [["collapsed", 1, true], ["collapsed", 1, false]]);
});

test("keyboard resizing and Enter retain the same directional collapse/restore behavior", () => {
  const h = fixture("right");
  h.onKeyDown(0, { ...h.event(), key: "ArrowLeft", shiftKey: true });
  assert.deepEqual(h.values, [736, 464]);
  h.onKeyDown(0, { ...h.event(), key: "Enter" });
  assert.equal(h.collapsedRef.current[1], true);
  h.onKeyDown(0, { ...h.event(), key: "Enter" });
  assert.deepEqual(h.values, [736, 464]);
});

test("Escape aborts an active drag instead of collapsing its sidebar", () => {
  const h = fixture(); h.startDrag();
  h.values[0] = 100; h.values[1] = 1100;
  h.onKeyDown(0, { ...h.event(), key: "Escape" });
  assert.deepEqual(h.values, [256, 944]);
  assert.equal(h.drag.current, null);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), []);
});

test("downward drag collapses the bottom terminal using Y and reopening restores its height", () => {
  const h = fixture("bottom"); h.startDrag();
  h.finish(h.event(500), false);
  assert.deepEqual(h.values, [1200, 0]);
  assert.deepEqual(h.calls.filter(c => c[0] === "collapsed"), [["collapsed", 1, true]]);
  h.restore(0, "after");
  assert.deepEqual(h.values, [800, 400]);
});

test("vertical keyboard resizing uses Up/Down and cancelled drags retain the terminal height", () => {
  const h = fixture("bottom");
  h.onKeyDown(0, { ...h.event(), key: "ArrowLeft" });
  assert.deepEqual(h.values, [800, 400]);
  h.onKeyDown(0, { ...h.event(), key: "ArrowUp", shiftKey: true });
  assert.deepEqual(h.values, [736, 464]);
  h.startDrag(); h.finish(h.event(500), true);
  assert.deepEqual(h.values, [736, 464]);
  assert.equal(h.collapsedRef.current[1], false);
});
