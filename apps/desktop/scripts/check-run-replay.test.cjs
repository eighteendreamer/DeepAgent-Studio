// Regression audit for durable run-event replay after a WebView reload.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const ts = require("typescript");

const source = fs.readFileSync(path.resolve(__dirname, "../src/App.tsx"), "utf8");

function productionReplay() {
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const declarations = new Map();
  function visit(node) {
    if (ts.isFunctionDeclaration(node) && node.name && ["asObjectRecord", "replayRunEvents"].includes(node.name.text)) {
      declarations.set(node.name.text, node.getText(ast));
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.ok(declarations.has("asObjectRecord"), "object-record helper must remain available");
  assert.ok(declarations.has("replayRunEvents"), "replay helper must remain available");
  const output = ts.transpileModule(
    `${declarations.get("asObjectRecord")}\n${declarations.get("replayRunEvents")}\nmodule.exports = { replayRunEvents };`,
    { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS } },
  ).outputText;
  const module = { exports: {} };
  new Function("module", "exports", output)(module, module.exports);
  return module.exports.replayRunEvents;
}

test("durable replay restores text, reasoning and tools without duplicating tool cards", () => {
  const replayRunEvents = productionReplay();
  const runId = "run-replay-1";
  const messages = replayRunEvents(
    [{
      id: "user-1",
      role: "user",
      content: "hello",
      parts: [{ kind: "text", text: "hello" }],
    }],
    [
      { run_id: runId, sequence: 0, event_type: "run_accepted", data: {} },
      { run_id: runId, sequence: 1, event_type: "reasoning_delta_batch", data: { text: "checking " } },
      { run_id: runId, sequence: 2, event_type: "content_delta_batch", data: { text: "world" } },
      {
        run_id: runId,
        sequence: 3,
        event_type: "tool_started",
        data: { call_id: "call-1", name: "read_file", arguments: { path: "README.md" } },
      },
      {
        run_id: runId,
        sequence: 4,
        event_type: "tool_completed",
        data: { call_id: "call-1", name: "read_file", ok: true, output: { text: "ok" } },
      },
      { run_id: runId, sequence: 5, event_type: "content_delta_batch", data: { text: "!" } },
    ],
    runId,
  );

  assert.equal(messages.length, 2);
  const assistant = messages[1];
  assert.equal(assistant.role, "assistant");
  assert.equal(assistant.content, "world!");
  assert.equal(assistant.turn.phase, "working");
  assert.deepEqual(assistant.parts.map((part) => part.kind), ["reasoning", "text", "tool", "text"]);
  assert.equal(assistant.parts[2].tool.status, "ok");
  assert.equal(assistant.parts[2].tool.args, '{\n  "path": "README.md"\n}');
});

test("the reconciliation path skips replay when the live transcript already owns the prefix", () => {
  assert.match(source, /const hasLiveTranscript = Boolean\(base\)/);
  assert.match(source, /hasLiveTranscript && previousCursor === undefined/);
});
