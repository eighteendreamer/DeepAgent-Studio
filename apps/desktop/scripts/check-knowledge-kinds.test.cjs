// Gate: the desktop's knowledge-kind vocabularies must cover every kind the
// Rust kernel can emit.
//
// Why this exists: `EntryKind` is an exhaustive Rust enum, but the frontend
// stores `kind` as a plain string and keys its filter chips, badge visuals,
// legend dots, graph colors and i18n labels off hard-coded maps. Adding a kind
// in Rust therefore compiles and runs fine while the new entries silently get no
// filter chip, no color and an untranslated label. That failure is invisible
// until a user notices entries missing from a panel, so it is checked here.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.resolve(__dirname, "..");
const ENTRY_RS = path.resolve(ROOT, "../../crates/deepagent-knowledge/src/entry.rs");
const VIEW_TSX = path.resolve(ROOT, "src/components/KnowledgeView.tsx");
const GRAPH_TSX = path.resolve(ROOT, "src/components/KnowledgeGraph.tsx");
const ZH = path.resolve(ROOT, "src/locales/zh.json");
const EN = path.resolve(ROOT, "src/locales/en.json");

/** Every `EntryKind` label the kernel can write to a vault file. */
function rustKindLabels() {
  const source = fs.readFileSync(ENTRY_RS, "utf8");
  const enumBody = /enum EntryKind \{([\s\S]*?)\n\}/.exec(source);
  assert.ok(enumBody, "could not locate `enum EntryKind` in entry.rs");
  const variants = [...enumBody[1].matchAll(/^\s{4}([A-Z][A-Za-z]+),$/gm)].map((m) => m[1]);
  assert.ok(variants.length >= 5, `expected the full variant list, got ${variants}`);

  const labels = variants.map((variant) => {
    const arm = new RegExp(`EntryKind::${variant} => "([a-z-]+)"`).exec(source);
    assert.ok(arm, `EntryKind::${variant} has no label() arm in entry.rs`);
    return arm[1];
  });
  assert.equal(new Set(labels).size, labels.length, "kind labels must be unique");
  return labels;
}

/** Keys of a `const NAME: Record<string, ...> = { ... }` literal. */
function recordKeys(source, name) {
  const body = new RegExp(`const ${name}[^=]*= \\{([\\s\\S]*?)\\n\\};`).exec(source);
  assert.ok(body, `could not locate record \`${name}\``);
  return [...body[1].matchAll(/^\s*([a-z-]+):/gm)].map((m) => m[1]);
}

/** Members of a `const NAME = [...] as const` literal. */
function arrayMembers(source, name) {
  const body = new RegExp(`const ${name} = \\[([^\\]]*)\\]`).exec(source);
  assert.ok(body, `could not locate array \`${name}\``);
  return [...body[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

function kindSection(file) {
  const json = JSON.parse(fs.readFileSync(file, "utf8"));
  const section = json.knowledgeView && json.knowledgeView.kind;
  assert.ok(section, `${path.basename(file)} has no knowledgeView.kind section`);
  return section;
}

test("knowledge kind vocabularies cover every Rust EntryKind", () => {
  const labels = rustKindLabels();
  const view = fs.readFileSync(VIEW_TSX, "utf8");
  const graph = fs.readFileSync(GRAPH_TSX, "utf8");

  const kinds = arrayMembers(view, "KINDS");
  const visuals = recordKeys(view, "map"); // visualFor()'s per-kind icon+color table
  const dots = recordKeys(view, "KIND_DOT");
  const colors = recordKeys(graph, "KIND_COLOR");
  const zh = kindSection(ZH);
  const en = kindSection(EN);

  for (const label of labels) {
    // A missing filter chip means the user cannot list those entries at all.
    assert.ok(kinds.includes(label), `KnowledgeView KINDS is missing "${label}"`);
    // Missing visuals fall back to the generic note badge — wrong color, but
    // silent, so pin them here instead of letting the fallback absorb them.
    assert.ok(visuals.includes(label), `visualFor() has no entry for "${label}"`);
    assert.ok(dots.includes(label), `KIND_DOT has no entry for "${label}"`);
    assert.ok(colors.includes(label), `KnowledgeGraph KIND_COLOR has no entry for "${label}"`);
    assert.ok(zh[label], `zh.json knowledgeView.kind is missing "${label}"`);
    assert.ok(en[label], `en.json knowledgeView.kind is missing "${label}"`);
  }

  // The reverse direction matters too: a stale frontend entry (e.g. a removed
  // kind) would render a filter chip that can never match anything.
  for (const kind of kinds) {
    assert.ok(labels.includes(kind), `KnowledgeView offers unknown kind "${kind}"`);
  }
});

function loadProjection(name = "knowledgeGraphData") {
  const ts = require("typescript");
  const file = path.resolve(ROOT, `src/components/knowledge-graph/${name}.ts`);
  const { outputText } = ts.transpileModule(fs.readFileSync(file, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 }, fileName: file,
  });
  const module = { exports: {} };
  new Function("exports", outputText)(module.exports);
  return module.exports;
}

const { ALL_KNOWLEDGE, GRAPH_LIMITS, indexKnowledge, projectKnowledge, projectGraphPage } = loadProjection();
const note = (id, kind, tags) => ({ id, kind, title: id, tags });
const { buildFullGraph } = loadProjection("fullGraphData");
const { createGraphPicker } = loadProjection("graphPicking");

test("orthographic grid matches exhaustive picking across viewport and camera changes", () => {
  const positions = new Float32Array([0, 0, 0, 0, 0, 0, -1.02, 0, 0, 0.91, 0.5, 0.2, 0.1, -0.6, 0]);
  const picker = createGraphPicker(positions);
  for (const [width, height, scale] of [[120, 100, 1], [77, 131, -0.7], [120, 100, 2]]) {
    picker.project([scale,0,0,0, 0,scale,0,0, 0.5,0,1,0, 0,0,0,1], width, height);
    for (let x = 0; x <= width; x += 2) for (let y = 0; y <= height; y += 2) {
      let expected = -1, best = 36;
      for (let i = 0; i < positions.length; i += 3) {
        const dx = (1 + (positions[i] * scale + positions[i + 2] * 0.5)) * width / 2 - x;
        const dy = (1 - positions[i + 1] * scale) * height / 2 - y;
        const d = dx * dx + dy * dy;
        if (d < best) { best = d; expected = i / 3; }
      }
      assert.equal(picker.nearest(x, y), expected);
    }
  }
});

test("full graph retains isolated entries, unique memberships and finite positions", () => {
  const graph = buildFullGraph([{ tags: ["x", "x", "y"] }, { tags: [] }, { tags: ["y"] }]);
  assert.deepEqual(graph.tags, ["x", "y"]);
  assert.deepEqual([...graph.edges], [0, 3, 0, 4, 2, 4]);
  assert.deepEqual([...graph.offsets], [0, 2, 2, 3, 4, 6]);
  assert.deepEqual([...graph.neighbors], [3, 4, 4, 0, 0, 2]);
  assert.equal(graph.positions.length, 15);
  assert.ok(graph.positions.every(Number.isFinite));
  assert.equal(buildFullGraph([{tags:[]}]).edges.length, 0);
});

test("full graph keeps all 30000 entries and tags without the paged projection limits", () => {
  const graph = buildFullGraph(Array.from({length:30000}, (_, i) =>
    ({ tags: ["common", `team-${i%37}`, `topic-${i%15}`, `item-${i}`] })));
  assert.equal(graph.positions.length, 60053 * 3);
  assert.equal(graph.edges.length, 120000 * 2);
  assert.ok(graph.positions.every(Number.isFinite));
  assert.ok(graph.edges.every(id => id < 60053));
});

test("metadata-only graph overviews do not require an entry per item", () => {
  const { index, topology } = projectGraphPage({
    entries: [], kinds: { note: 9400, config: 600 }, has_tags: true,
    scoped_total: 10000, page: 0, page_count: 1,
  }, ALL_KNOWLEDGE);
  assert.equal(index.byId.size, 0);
  assert.deepEqual(topology.nodes.map(n => [n.id, n.count]), [["kind:note", 9400], ["kind:config", 600]]);
  assert.equal(topology.links.length, 0);
});

test("a server-sliced last page keeps its global page number and cross-kind tag edges", () => {
  const entries = [note("a", "note", ["shared"]), note("b", "config", ["shared", "shared"])];
  const { topology, index } = projectGraphPage({
    entries, kinds: { note: 100, config: 30 }, has_tags: true, scoped_total: 130, page: 2, page_count: 3,
  }, { type: "tag", value: "shared" });
  assert.deepEqual([topology.page, topology.pageCount], [2, 3]);
  assert.deepEqual(topology.links.map(link => link.source), ["entry:a", "entry:b"]);
  assert.equal(index.byId.get("b"), entries[1]);
});

test("small knowledge graphs show untagged entries and deduplicate shared links", () => {
  const index = indexKnowledge([note("one", "note", ["db", "db"]), note("two", "config", ["db"]), note("three", "memory", [])]);
  const page = projectKnowledge(index, ALL_KNOWLEDGE, 0);
  assert.deepEqual(page.nodes.map(node => node.id), ["entry:one", "entry:two", "entry:three", "tag:db"]);
  assert.deepEqual(page.links, [{ source: "entry:one", target: "tag:db" }, { source: "entry:two", target: "tag:db" }]);
});

test("dense knowledge graphs group by kind, budget each page and keep focused tags", () => {
  const entries = Array.from({ length: 320 }, (_, i) => note(String(i), i % 2 ? "config" : "note", ["shared", "group", `solo-${i}`, ...Array.from({ length: 12 }, (_, j) => `wide-${j}`)]));
  const index = indexKnowledge(entries);
  const summary = projectKnowledge(index, ALL_KNOWLEDGE, 0);
  assert.equal(summary.links.length, 0);
  assert.deepEqual(summary.nodes.map(node => [node.id, node.count]), [["kind:note", 160], ["kind:config", 160]]);
  const group = projectKnowledge(index, { type: "kind", value: "note" }, 50);
  assert.equal(group.pageCount, 3);
  assert.equal(group.page, 2);
  assert.equal(group.nodes.filter(node => node.type === "entry").length, 32);
  const focus = projectKnowledge(index, { type: "tag", value: "shared" }, 0);
  assert.equal(focus.nodes.filter(node => node.type === "entry").length, GRAPH_LIMITS.pageSize);
  assert.equal(focus.links.filter(link => link.target === "tag:shared").length, GRAPH_LIMITS.pageSize);
  assert.ok(focus.nodes.length <= GRAPH_LIMITS.nodes);
  assert.ok(focus.links.length <= GRAPH_LIMITS.links);
  const nodeIds = new Set(focus.nodes.map(node => node.id));
  assert.ok(focus.links.every(link => nodeIds.has(link.source) && nodeIds.has(link.target)));
});
