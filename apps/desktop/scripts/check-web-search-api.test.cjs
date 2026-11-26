const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const ts = require("typescript");

// Exercise the real bridge rather than mocking away the read/write boundary.
function bridge() {
  const source = fs.readFileSync(path.resolve(__dirname, "../src/api.ts"), "utf8");
  const ast = ts.createSourceFile("api.ts", source, ts.ScriptTarget.Latest, true);
  const names = ["getWebSearchSettings", "setWebSearchSettings"];
  const functions = ast.statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text));
  let stored = {
    schema_version: 2, strategy: "fallback",
    engines: ["deepseek", "anysearch", "searxng", "duckduckgo"].map(id => ({ id, enabled: true, base_url: null })),
    ranking: { method: "system", profile: "balanced" },
  };
  const writes = [], changes = [];
  const view = () => ({ ...structuredClone(stored), engine_statuses: stored.engines.map(engine => ({
    id: engine.id, state: engine.enabled ? "ready" : "disabled",
    last_test: { ok: true, tested_at_ms: 1795651200000 },
  })) });
  const invoke = async (command, args) => {
    if (command === "get_web_search_settings") return view();
    assert.equal(command, "set_web_search_settings");
    // Rust SearchSettings accepts writable config only (deny_unknown_fields).
    const keys = Object.keys(args.settings).sort();
    assert.deepEqual(keys, ["engines", "ranking", "schema_version", "strategy"]);
    assert.equal(args.settings.schema_version, 2);
    assert.equal(args.settings.engines.length, 4);
    writes.push(JSON.parse(JSON.stringify(args.settings)));
    stored = writes.at(-1);
    return view();
  };
  const module = { exports: {} };
  vm.runInNewContext(ts.transpileModule(functions.map(fn => fn.getText(ast)).join("\n"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText, {
    exports: module.exports, module, getInvoke: () => invoke,
    emitSettingsChanged: value => changes.push(value),
  });
  return { ...module.exports, writes, changes };
}

test("search settings round-trip strips read-only engine statuses at the IPC boundary", async () => {
  const api = bridge();
  const read = await api.getWebSearchSettings();
  assert.equal(read.engine_statuses[3].last_test.ok, true);
  read.engines[0].enabled = false;
  const receipt = await api.setWebSearchSettings(read);
  assert.equal(api.writes.length, 1);
  assert.equal(api.writes[0].engines[0].enabled, false);
  assert.equal(receipt.engine_statuses[0].state, "disabled");
  assert.equal(api.changes.length, 1);
  assert.equal((await api.getWebSearchSettings()).engines[0].enabled, false);
});
