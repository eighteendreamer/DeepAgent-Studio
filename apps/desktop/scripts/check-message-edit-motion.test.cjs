const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

const root = path.join(__dirname, "../src/components/ui");
function load(file, environment, importer = require) {
  const module = { exports: {} };
  const code = ts.transpileModule(fs.readFileSync(path.join(root, file), "utf8"), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports, require: importer, ...environment });
  return module.exports;
}

function fixture(width = 896) {
  const cells = [], pending = [], sets = [], timelines = [], observers = [];
  let editorMeasurements = 0, draftHeight = 24;
  const media = { matches: false, addEventListener() {}, removeEventListener() {} };
  const environment = { window: { matchMedia: () => media, addEventListener() {}, removeEventListener() {} },
    getComputedStyle: node => ({ opacity: String(node.style.opacity ?? 0), backgroundColor: "rgb(243,244,246)" }),
    ResizeObserver: class { constructor(callback) { this.callback = callback; observers.push(this); } observe() {} disconnect() {} },
  };
  const motion = load("springMotion.ts", environment, (name) => {
    if (name === "../settings/interactionPreferences") return load(name + ".ts", environment);
    throw Error(`unexpected import: ${name}`);
  });
  const curves = load("messageMotion.ts", environment, name => name === "./springMotion" ? motion : require(name));
  const element = () => ({ style: {}, dataset: {}, inert: false });
  const textarea = { ...element(), value: "你是谁", focusCount: 0,
    get scrollHeight() { editorMeasurements++; return draftHeight; },
    set scrollHeight(value) { draftHeight = value; },
    focus() { this.focusCount++; }, setSelectionRange() {} };
  const editButton = { ...element(), focusCount: 0, focus() { this.focusCount++; } };
  const nodes = {
    slotRef: { ...element(), clientWidth: width }, shellRef: element(),
    compactRef: { ...element(), offsetWidth: 100, offsetHeight: 48 },
    editorRef: { ...element(), get offsetHeight() { return parseFloat(textarea.style.height || "48") + 70; }, querySelector: () => ({ parentElement: element() }) },
    textareaRef: textarea, actionsRef: { ...element(), offsetHeight: 28 }, editButtonRef: editButton,
  };
  const gsap = { set(target, vars) { sets.push({ target, vars }); Object.assign(target.style, vars); },
    timeline(options) {
      // Pause the real interpolator so each assertion selects an exact frame.
      const timeline = require("gsap").gsap.timeline({ ...options, paused: true });
      const kill = timeline.kill.bind(timeline);
      timeline.kill = () => { timeline.killed = true; return kill(); };
      timelines.push(timeline);
      return timeline;
    },
  };
  let cursor = 0;
  const react = { useRef(initial) { return cells[cursor++] ??= { current: initial }; },
    useLayoutEffect(effect, deps) {
      const cell = cells[cursor++] ??= {};
      if (!cell.deps || deps.some((value, index) => value !== cell.deps[index])) pending.push({ cell, effect, deps });
    },
  };
  const { useMessageEditMotion } = load("useMessageEditMotion.ts", environment, name => {
    if (name === "react") return react;
    if (name === "gsap") return { __esModule: true, default: gsap };
    if (name === "./springMotion") return motion;
    if (name === "./messageMotion") return curves;
    if (name === "../../theme/continuousCorners") return { continuousRadius: value => value };
    throw Error(`unexpected import: ${name}`);
  });
  const render = (open, draft = "你是谁") => {
    cursor = 0;
    const refs = useMessageEditMotion(open, draft);
    for (const [key, node] of Object.entries(nodes)) refs[key].current = node;
    for (const { cell, effect, deps } of pending.splice(0)) {
      cell.cleanup?.(); cell.deps = deps; cell.cleanup = effect();
    }
  };
  render(false);
  return { nodes, sets, timelines, curves, media, render,
    replayEffects() {
      for (const cell of cells) if (cell?.deps) { cell.cleanup?.(); cell.deps = undefined; cell.cleanup = undefined; }
      render(false);
    },
    resize: () => observers.at(-1).callback(), get editorMeasurements() { return editorMeasurements; } };
}

test("a resting message never measures its hidden editor", () => {
  const f = fixture();
  assert.equal(f.editorMeasurements, 0);
  f.render(true);
  assert.ok(f.editorMeasurements > 0);
});

test("streaming parent renders never restart the resting bubble morph", () => {
  const f = fixture();
  const before = f.sets.length;
  for (let chunk = 0; chunk < 100; chunk++) f.render(false);
  assert.equal(f.timelines.length, 0);
  assert.equal(f.sets.length, before);
  assert.equal(f.editorMeasurements, 0);
});

test("development StrictMode effect replay does not animate a resting bubble", () => {
  const f = fixture();
  f.replayEffects();
  assert.equal(f.timelines.length, 0);
  assert.equal(f.nodes.shellRef.dataset.editAnimating, "false");
  f.nodes.compactRef.offsetHeight = 200; f.resize();
  assert.equal(f.nodes.shellRef.style.height, 200);
});

test("expanding or collapsing a resting message resizes its shell and timeline slot", () => {
  const f = fixture();
  for (const height of [720, 4000, 280]) {
    f.nodes.compactRef.offsetHeight = height; f.resize();
    assert.equal(f.nodes.shellRef.style.height, height);
    assert.equal(f.nodes.slotRef.style.height, height + f.nodes.actionsRef.offsetHeight + 3);
  }
  assert.equal(f.editorMeasurements, 0);
});

test("E width stays compact on desktop and fits narrow containers", () => {
  for (const [available, expected] of [[896, 582.4], [512, 332.8], [274, 274]]) {
    const f = fixture(available); f.render(true);
    assert.equal(parseFloat(f.nodes.editorRef.style.width), expected);
    assert.ok(expected <= available);
  }
});

test("the editor focuses immediately, accelerates, and only its outer edges rebound", () => {
  const f = fixture(); f.render(true);
  const animation = f.timelines.at(-1);
  assert.equal(animation.duration(), .47);
  assert.equal(f.nodes.textareaRef.focusCount, 1);
  assert.equal(f.nodes.editorRef.style.opacity, "1");
  const frames = Array.from({ length: 41 }, (_, i) => {
    animation.progress(i / 40);
    const width = parseFloat(f.nodes.shellRef.style.width);
    return { width, text: width - parseFloat(f.nodes.editorRef.style.left || 0),
      height: parseFloat(f.nodes.slotRef.style.height) };
  });
  assert.ok(frames[16].width - frames[12].width > frames[4].width - frames[0].width);
  const end = frames.at(-1);
  const overshoot = Math.max(...frames.map(s => s.width)) - end.width;
  assert.ok(overshoot > 5 && overshoot <= 8.01);
  assert.ok(frames.every(s => s.height <= end.height && s.text <= end.width + .01));
  assert.ok(!f.nodes.editorRef.style.transform);
});

test("wrapping a draft during expansion retargets height without finishing the animation", () => {
  const f = fixture(); f.render(true);
  const animation = f.timelines.at(-1);
  animation.progress(.35);
  const before = f.nodes.shellRef.style.width;
  f.nodes.textareaRef.scrollHeight = 96;
  f.render(true, "more lines");
  assert.equal(f.nodes.shellRef.style.width, before);
  assert.equal(f.timelines.length, 1);
  animation.progress(1);
  assert.equal(f.nodes.slotRef.style.height, 174);
});

test("send accelerates along a curved path, eases out and reaches its actual endpoint", () => {
  const { curves } = fixture();
  for (const [dx, dy] of [[610, -470], [80, -360], [300, 240], [0, 0]]) {
    const path = curves.messagePath(dx, dy);
    const points = Array.from({length: 11}, (_, i) => path.at(path.duration * i / 10));
    assert.equal(points[0].x, 0);
    assert.equal(points.at(-1).x, dx);
    assert.equal(points.at(-1).y, dy);
    if (!dx) continue;
    assert.ok(points[3].x / dx > points[3].y / dy);
    const d = points.slice(1).map((v, i) => Math.hypot(v.x - points[i].x, v.y - points[i].y));
    assert.ok(d[2] > d[0] * 3 && d[2] > d[7] * 3);
  }
});

test("canceling an edited draft retains the full return morph instead of snapping closed", () => {
  const f = fixture(); f.render(true); f.timelines.at(-1).progress(1);
  f.render(true, "修改后的消息");
  const before = f.sets.length;
  f.render(false, "你是谁");
  assert.equal(f.nodes.shellRef.dataset.editAnimating, "true");
  assert.ok(!f.sets.slice(before).some(({ target, vars }) =>
    (target === f.nodes.shellRef || target === f.nodes.slotRef) && ("width" in vars || "height" in vars)));
  const close = f.timelines.at(-1);
  assert.equal(close.duration(), .175);
  close.progress(.5);
  assert.ok(parseFloat(f.nodes.shellRef.style.width) > 100);
  close.progress(1);
  assert.equal(f.nodes.shellRef.dataset.editAnimating, "false");
  assert.equal(f.nodes.editButtonRef.focusCount, 1);
});

test("rapid reopen cancels the previous return and leaves a usable editor", () => {
  const f = fixture(); f.render(true); f.timelines.at(-1).progress(1);
  f.render(false); const closing = f.timelines.at(-1);
  f.render(true); assert.equal(closing.killed, true);
  f.timelines.at(-1).progress(1);
  assert.equal(f.nodes.editorRef.inert, false);
  assert.equal(f.nodes.actionsRef.inert, true);
  assert.equal(f.nodes.shellRef.dataset.editAnimating, "false");
});

test("long drafts resize within E's height and reduced motion skips animation", () => {
  const f = fixture(); f.media.matches = true;
  f.nodes.textareaRef.scrollHeight = 800; f.render(true);
  assert.equal(f.nodes.textareaRef.style.height, "144px");
  assert.equal(f.timelines.length, 0);
  assert.equal(f.nodes.shellRef.dataset.editAnimating, "false");
});

test("editing a tall history bubble also shrinks its slot so the editor stays reachable", () => {
  const f = fixture();
  f.nodes.compactRef.offsetHeight = 720;
  f.nodes.textareaRef.scrollHeight = 800;
  f.render(true);
  f.timelines.at(-1).progress(1);
  assert.equal(f.nodes.slotRef.style.height, 222);
});
