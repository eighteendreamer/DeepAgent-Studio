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
  const progressModule = {exports:{}};
  new Function("module","exports","require",ts.transpileModule(fs.readFileSync(path.resolve(__dirname,"../src/components/chat-timeline/processDisclosure.ts"),"utf8"),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText)(progressModule, progressModule.exports, name => name === "../../i18n" ? require("./test-i18n.cjs") : require(name));
  const orderedModule = { exports: {} };
  new Function("module", "exports", ts.transpileModule(fs.readFileSync(path.resolve(__dirname,
    "../src/components/chat-timeline/orderedToolParts.ts"), "utf8"), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  }).outputText)(orderedModule, orderedModule.exports);
  new Function("module", "exports", "projectTurnProgress", "syncFileDraftParts", "upsertTimelineTool", "rewindModelAttemptParts", output)(
    module, module.exports, progressModule.exports.projectTurnProgress,
    orderedModule.exports.syncFileDraftParts, orderedModule.exports.upsertTimelineTool, orderedModule.exports.rewindModelAttemptParts);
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

test("a locally owned live run never reapplies its durable suffix", () => {
  const replay = productionReplay();
  const runId = "live-run";
  const base = [{role:"assistant",content:"A+B",parts:[{kind:"text",text:"A+B"}],turn:{id:runId,phase:"answering",generation:0}}];
  const suffix = [{run_id:runId,sequence:11,event_type:"content_delta_batch",data:{text:"+B"}}];
  assert.equal(replay(base,suffix,runId,true),base,"live owner is authoritative, including after the first reconciliation");
  assert.equal(base[0].parts[0].text,"A+B");
});

test("recovered runs preserve intentional repeated text across distinct sequences", () => {
  const replay = productionReplay();
  const rows = [1,2].map(sequence=>({run_id:"recovered",sequence,event_type:"content_delta_batch",data:{text:"again"}}));
  assert.equal(replay([],rows,"recovered")[0].content,"againagain");
  assert.match(source,/!runPhaseRef\.current\.has\(run\.run_id\)/,"only recovered runs read the durable suffix");
});

test("durable progress restores the activity without creating an executable tool card",()=>{
  const replay=productionReplay();
  const message=replay([],[{run_id:"r",sequence:1,timestamp:1000,event_type:"model_tool_progress",data:{step:2,index:0,name:"write_file",argument_chars:2048,complete:false}}],"r")[0];
  assert.equal(message.turn.progress.argumentChars,2048);
  assert.equal(message.turn.startedAt,1000);
  assert.deepEqual(message.parts.map(part => part.kind), ["tool_draft"]);
});

test("replayed progress and parallel tool starts preserve the original chronology", () => {
  const replay = productionReplay();
  const rows = [
    ["content_delta_batch", { text: "Before" }],
    ["model_tool_progress", { step: 0, index: 0, name: "write_file", call_id: "a" }],
    ["content_delta_batch", { text: "Between" }],
    ["model_tool_progress", { step: 0, index: 1, name: "write_file", call_id: "b" }],
    ["tool_started", { call_id: "b", name: "write_file" }],
    ["tool_started", { call_id: "a", name: "write_file" }],
    ["tool_completed", { call_id: "a", name: "write_file", ok: true }],
  ].map(([event_type, data], sequence) => ({ run_id: "r", sequence, event_type, data }));
  const parts = replay([], rows, "r")[0].parts;
  assert.deepEqual(parts.map(part => part.kind), ["text", "tool", "text", "tool"]);
  assert.equal(parts[1].tool.call_id, "a");
  assert.equal(parts[3].tool.call_id, "b");
});

test("replay retains interrupted draft metadata and rewinds failed prose before retry", () => {
  const replay = productionReplay();
  const rows = [
    ["content_delta_batch", { text: "Earlier explanation" }],
    ["model_request_started", { step: 3 }],
    ["content_delta_batch", { text: "Withdrawn output" }],
    ["model_tool_progress", { step: 3, index: 0, call_id: "old", name: "write_file", argument_chars: 2940 }],
    ["model_attempt_reset", { step: 3, attempt: 1, reason: "model SSE idle timeout" }],
    ["model_attempt_reset", { step: 3, attempt: 2, reason: "operation timed out (Connect)" }],
  ].map(([event_type, data], sequence) => ({ run_id: "r", sequence, timestamp: sequence * 1000, event_type, data }));
  const assistant = replay([], rows, "r")[0];
  assert.equal(assistant.turn.progress.retry.attempt, 2);
  assert.equal(assistant.turn.progress.retry.reason, "连接模型服务超时");
  assert.deepEqual(assistant.parts.map(part => part.kind), ["text", "tool_draft"]);
  assert.equal(assistant.parts[0].text, "Earlier explanation");
  assert.equal(assistant.content, "Earlier explanation");
  assert.equal(assistant.parts[1].progress.argumentChars, 2940);
  assert.equal(assistant.parts[1].progress.draft, undefined, "replay never invents unpersisted file code");
});

test("retry recovery behaves identically when durable events arrive in separate suffixes", () => {
  const replay = productionReplay();
  const rows = [
    ["content_delta_batch", { text: "Earlier" }],
    ["model_request_started", { step: 3 }],
    ["content_delta_batch", { text: "Withdrawn" }],
    ["model_tool_progress", { step: 3, index: 0, name: "write_file", argument_chars: 2940 }],
    ["model_attempt_reset", { step: 3, attempt: 1, reason: "model SSE idle timeout" }],
  ].map(([event_type, data], sequence) => ({ run_id: "r", sequence, event_type, data }));
  let messages = [];
  for (const row of rows) messages = replay(messages, [row], "r");
  const parts = messages[0].parts;
  assert.equal(parts[0].text, "Earlier");
  assert.equal(parts[1].progress.retry.attempt, 1);
  assert.equal(parts[1].progress.argumentChars, 2940);
});
