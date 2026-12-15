const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const ts = require("typescript");

function load(name, dependencies = {}) {
  const filename = path.join(__dirname, "../src/components/chat-timeline", name + ".ts");
  const source = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  const module = { exports: {} };
  vm.runInNewContext(source, { module, exports: module.exports, require: key => {
    if (!(key in dependencies)) throw new Error("Unexpected dependency: " + key);
    return dependencies[key];
  }, ...dependencies });
  return module.exports;
}

const { layoutTimeline, timelineIndexAt, timelineReadingPosition, timelineWindow } = load("timelineLayout");
const turns = count => Array.from({ length: count }, (_, index) => ({ key: `turn-${index}`, turn: { blocks: [] } }));

test("streaming reprojects just the tail and invalidates it across history edits", () => {
  const mapper = load("chatMessageMapper");
  const group = load("groupTurns", { "./editedFiles": load("editedFiles") });
  const sizes = [];
  const project = load("timelineProjection", {
    "./groupTurns": group,
    "./chatMessageMapper": { chatMessagesToBlocks(messages, offset) {
      sizes.push(messages.length);
      return mapper.chatMessagesToBlocks(messages, offset);
    } },
  }).createTimelineProjection();
  function check(messages) {
    const actual = project(messages);
    const expected = group.groupTurns(mapper.chatMessagesToBlocks(messages))
      .map((turn, index) => ({ turn, key: group.stableTurnKey(turn, index) }));
    assert.equal(JSON.stringify(actual), JSON.stringify(expected));
    return actual;
  }
  const user = content => ({ role: "user", content });
  const answer = content => ({ role: "assistant", content });
  const history = Array.from({ length: 100 }, (_, i) => [user(String(i)), answer("done")]).flat();
  const before = check(history);
  const live = [...history, user("next"), answer("a")];
  check(live);
  live.forEach((_, index) => {
    const frame = check([...live.slice(0, -1), answer("a".repeat(index + 1))]);
    assert.equal(frame[0], before[0]);
    assert.equal(sizes.at(-1), 2);
  });
  check([user("older"), answer("first"), ...live]);
  check(history.slice(0, 20));
  check([answer("no user")]);
  check([]);
});

test("one prefix layout covers measured, estimated and resized turns without gaps or duplicate offsets", () => {
  const rows = turns(4);
  const sizes = new Map([["turn-0", 100], ["turn-2", 400]]);
  const layout = layoutTimeline(rows, sizes);
  assert.deepEqual(Array.from(layout.items, item => item.top), [0, 132, 424, 856]);
  assert.equal(layout.totalHeight, 1116);
  sizes.set("turn-0", 240);
  assert.equal(layoutTimeline(rows, sizes).items[2].top, 564);
  assert.equal(layoutTimeline([], sizes).totalHeight, 0);
});

test("reading index handles the first turn, inter-turn gaps and the last turn", () => {
  const { items } = layoutTimeline(turns(4), new Map());
  for (const [top, expected] of [[-50, 0], [0, 0], [260, 0], [291, 0], [292, 1], [1e9, 3]]) {
    assert.equal(timelineIndexAt(items, top), expected);
  }
  assert.equal(timelineIndexAt([], 0), 0);
});

test("the rail advances within a turn and reaches the end of a short transcript", () => {
  const { items } = layoutTimeline(turns(4), new Map());
  // The viewport shows the start of several turns at once at the bottom.
  const range = 500;
  assert.equal(timelineReadingPosition(items, 0, range, 16), 0);
  const withinTurn = timelineReadingPosition(items, 100, range, 16);
  assert.ok(withinTurn > 0 && withinTurn < 1);
  assert.equal(timelineReadingPosition(items, 250, range, 16), 1.5);
  assert.equal(timelineReadingPosition(items, range, range, 16), 3);
});

test("a jump to a turn keeps the rail aligned when its start is in the scroll range", () => {
  const { items } = layoutTimeline(turns(4), new Map());
  assert.equal(timelineReadingPosition(items, items[2].top + 4, 1000, 20), 2);
});

test("a thousand-turn jump windows the unmounted target using exactly the navigation prefix", () => {
  const { items } = layoutTimeline(turns(1000), new Map());
  for (const index of [0, 1, 48, 49, 500, 999]) {
    const visible = timelineWindow(items, items[index].top - 16, 600);
    assert.ok(visible.some(item => item.key === `turn-${index}`));
    assert.ok(visible.length < 14, `mounted ${visible.length} at ${index}`);
    assert.equal(timelineIndexAt(items, items[index].top), index);
  }
});

test("index lookup remains logarithmic for very long sessions", () => {
  let reads = 0;
  const rows = Array.from({ length: 10000 }, (_, index) => ({ get top() { reads++; return index * 300; } }));
  assert.equal(timelineIndexAt(rows, 1734567), 5781);
  assert.ok(reads <= 15, `${reads} offset reads`);
});

function scrollHarness() {
  const listeners = new Map();
  const nodes = [];
  const container = {
    scrollTop: 0, scrollHeight: 5000, clientHeight: 500,
    getBoundingClientRect: () => ({ top: 0, bottom: 500 }),
    querySelectorAll: () => nodes,
    addEventListener: (name, handler) => listeners.set(name, handler),
    removeEventListener: name => listeners.delete(name),
  };
  const slots = [];
  let slot = 0;
  let effects = [];
  let resize;
  const same = (left, right) => left?.length === right?.length && left.every((value, index) => value === right[index]);
  const react = {
    useRef(value) { const index = slot++; return slots[index] ??= { current: value }; },
    useCallback(value, deps) {
      const index = slot++;
      if (!slots[index] || !same(slots[index].deps, deps)) slots[index] = { value, deps };
      return slots[index].value;
    },
    useLayoutEffect(callback, deps) {
      const index = slot++;
      if (!slots[index] || !same(slots[index].deps, deps)) effects.push(() => {
        slots[index]?.cleanup?.();
        slots[index] = { deps, cleanup: callback() };
      });
    },
  };
  const { useTimelineScroll } = load("useTimelineScroll", {
    react, ResizeObserver: class { constructor(callback) { resize = callback; } observe() {} disconnect() {} },
  });
  const containerRef = { current: container }, contentRef = { current: {} };
  let version = 0;
  const render = (session = "one") => {
    slot = 0; effects = [];
    const navigate = useTimelineScroll(containerRef, contentRef, version++, 176, session);
    effects.forEach(effect => effect());
    return navigate;
  };
  const navigate = render();
  return { container, nodes, listeners, navigate, render, resize: () => resize() };
}

test("click navigation disables tail following and corrects newly measured unmounted targets", () => {
  const h = scrollHarness();
  assert.equal(h.container.scrollTop, 4500);
  let targetTop = 1700;
  h.navigate({ key: "old", offset: 16, getTop: () => targetTop });
  assert.equal(h.container.scrollTop, 1684);
  h.listeners.get("scroll")();
  assert.equal(h.container.scrollTop, 1684);
  targetTop += 350;
  h.navigate(); // Layout changed before paint.
  assert.equal(h.container.scrollTop, 2034);
  h.container.scrollHeight += 700;
  h.resize(); // Streamed output below the target must not pull the reader down.
  assert.equal(h.container.scrollTop, 2034);
});

test("a second click replaces pending navigation; actual scrolling releases it and restores tail following", () => {
  const h = scrollHarness();
  h.navigate({ key: "a", offset: 16, getTop: () => 1000 });
  h.navigate({ key: "b", offset: 16, getTop: () => 3000 });
  h.resize();
  assert.equal(h.container.scrollTop, 2984);
  h.listeners.get("wheel")();
  h.container.scrollTop = 4500;
  h.listeners.get("scroll")();
  h.listeners.get("scrollend")();
  h.container.scrollHeight = 6000;
  h.resize();
  assert.equal(h.container.scrollTop, 5500);
});

test("session changes discard old navigation closures and resume following the new conversation", () => {
  const h = scrollHarness();
  h.navigate({ key: "old", offset: 16, getTop: () => 1000 });
  h.container.scrollHeight = 9000;
  h.render("two");
  assert.equal(h.container.scrollTop, 8500);
  h.container.scrollHeight += 100;
  h.resize();
  assert.equal(h.container.scrollTop, 8600);
});

test("short conversations clamp navigation to the browser's actual scroll range", () => {
  const h = scrollHarness();
  h.container.scrollHeight = 800;
  h.navigate({ key: "last", offset: 16, getTop: () => 700 });
  assert.equal(h.container.scrollTop, 300);
  h.navigate({ key: "first", offset: 16, getTop: () => 0 });
  assert.equal(h.container.scrollTop, 0);
});

test("wheel input at an already-clamped tail restores following even without a scroll event", () => {
  const h = scrollHarness();
  h.container.scrollHeight = 800;
  h.navigate({ key: "last", offset: 16, getTop: () => 700 });
  assert.equal(h.container.scrollTop, 300);
  h.listeners.get("wheel")(); // A downward wheel cannot move an already-bottomed viewport.
  h.container.scrollHeight += 100;
  h.resize();
  assert.equal(h.container.scrollTop, 400);
});

test("removing the target on rewind releases navigation without jumping to an unrelated turn", () => {
  const h = scrollHarness();
  let targetTop = 1700;
  h.navigate({ key: "removed", offset: 16, getTop: () => targetTop });
  targetTop = null;
  h.navigate();
  assert.equal(h.container.scrollTop, 1684);
  h.container.scrollHeight += 500;
  h.resize();
  assert.equal(h.container.scrollTop, 1684);
});
