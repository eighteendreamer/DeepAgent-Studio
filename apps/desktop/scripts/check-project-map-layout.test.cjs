const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const ts = require("typescript");

function loadLayout() {
  const file = path.resolve(__dirname, "../src/components/project-map/forceAtlas2Layout.ts");
  const source = fs.readFileSync(file, "utf8");
  const js = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
    fileName: file,
  }).outputText;
  const module = { exports: {} };
  vm.runInNewContext(js, { exports: module.exports, module, require, console }, { filename: file });
  return module.exports.layoutForceAtlas2;
}

function clique(prefix, size) {
  const nodes = [];
  const edges = [];
  for (let i = 0; i < size; i += 1) nodes.push(`${prefix}${i}`);
  for (let i = 0; i < size; i += 1) {
    for (let j = i + 1; j < size; j += 1) edges.push([nodes[i], nodes[j]]);
  }
  return { nodes, edges };
}

function meanDistance(positions, left, right) {
  let total = 0;
  let count = 0;
  for (const a of left) {
    for (const b of right) {
      if (a === b) continue;
      const pa = positions.get(a);
      const pb = positions.get(b);
      total += Math.hypot(pa.x - pb.x, pa.y - pb.y);
      count += 1;
    }
  }
  return total / count;
}

test("force layout keeps connected groups together instead of a ring", () => {
  const layoutForceAtlas2 = loadLayout();
  const groupA = clique("A", 8);
  const groupB = clique("B", 8);
  const nodes = [];
  for (let i = 0; i < 8; i += 1) nodes.push(groupA.nodes[i], groupB.nodes[i]);
  const edges = [...groupA.edges, ...groupB.edges, ["A0", "B0"]].map(([source, target]) => ({
    source,
    target,
    weight: 1,
  }));
  const laid = layoutForceAtlas2(nodes.map((node_id) => ({ node_id })), edges);
  const same = meanDistance(laid.positions, groupA.nodes, groupA.nodes);
  const other = meanDistance(laid.positions, groupA.nodes, groupB.nodes);
  assert.ok(same < other * 0.75, `same-group distance ${same} should be well below cross-group ${other}`);

  let cx = 0;
  let cy = 0;
  for (const point of laid.positions.values()) {
    cx += point.x;
    cy += point.y;
  }
  cx /= laid.positions.size;
  cy /= laid.positions.size;
  const radii = [...laid.positions.values()].map((point) => Math.hypot(point.x - cx, point.y - cy));
  const mean = radii.reduce((sum, radius) => sum + radius, 0) / radii.length;
  const variance = radii.reduce((sum, radius) => sum + (radius - mean) ** 2, 0) / radii.length;
  assert.ok(Math.sqrt(variance) / mean > 0.12, "node distances from the center should not form a ring");

  const points = [...laid.positions.values()];
  for (let i = 0; i < points.length; i += 1) {
    for (let j = i + 1; j < points.length; j += 1) {
      const dx = Math.abs(points[i].x - points[j].x);
      const dy = Math.abs(points[i].y - points[j].y);
      assert.ok(dx >= 156 || dy >= 64, `cards overlap at (${dx}, ${dy})`);
    }
  }
});

test("force layout is deterministic and finite", () => {
  const layoutForceAtlas2 = loadLayout();
  const nodes = ["a", "b", "c", "d"].map((node_id) => ({ node_id }));
  const edges = [
    { source: "a", target: "b", weight: 1 },
    { source: "b", target: "c", weight: 2 },
    { source: "c", target: "d", weight: 1 },
  ];
  const first = layoutForceAtlas2(nodes, edges);
  const second = layoutForceAtlas2(nodes, edges);
  for (const node of nodes) {
    const left = first.positions.get(node.node_id);
    const right = second.positions.get(node.node_id);
    assert.equal(left.x, right.x);
    assert.equal(left.y, right.y);
    assert.ok(Number.isFinite(left.x) && Number.isFinite(left.y));
  }
});
