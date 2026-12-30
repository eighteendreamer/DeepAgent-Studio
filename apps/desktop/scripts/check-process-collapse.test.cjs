const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const root = path.resolve(__dirname, "..");
const timeline = "src/components/chat-timeline/";

function load(relative, importer = name => name.startsWith('.')
  ? load(path.join(path.dirname(relative), name + '.ts')) : require(name)) {
  const filename = path.join(root, relative);
  const module = { exports: {} };
  const source = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  vm.runInNewContext(source, { module, exports: module.exports, require: name => name === "../../i18n" || name === "react-i18next" ? require("./test-i18n.cjs") : importer(name) });
  return module.exports;
}

const { ProcessDisclosureStore, advanceTurnActivity, turnEpoch, projectTurnProgress } = load(timeline + "processDisclosure.ts");
const { deriveTurnSections } = load(timeline + "deriveTurnSections.ts");
const { chatMessagesToBlocks } = load(timeline + "chatMessageMapper.ts");
const { groupTurns, stableTurnKey } = load(timeline + "groupTurns.ts");
const { rewindModelAttemptParts, syncFileDraftParts, upsertTimelineTool } = load(timeline + "orderedToolParts.ts");

test("tool request and result cards keep a compact scrollable height", () => {
  const source = fs.readFileSync(path.join(root, timeline + "ProcessToolRow.tsx"), "utf8");
  assert.ok((source.match(/className=\"max-h-40\"/g) || []).length >= 4,
    "request and result code blocks should use the compact half-height limit");
});

// Render the shipped turn layout, including its actual child order and keyed
// parents. Leaf components stand in for syntax highlighting, not for layout.
function drawTurn(turn, processing = true, expanded = true, options = {}) {
  const dependencies = {
    "react-i18next": require("./test-i18n.cjs"),
    react: { memo: fn => fn, useMemo: fn => fn() },
    "../../pet/PetPreviewCard": { readPetPreview: () => undefined },
    "./deriveTurnSections": load(timeline + "deriveTurnSections.ts"),
    "./editedFiles": load(timeline + "editedFiles.ts"),
    "./processDisclosure": { turnEpoch },
    "./ProcessDisclosureContext": {
      useTurnDisclosure: () => ({ snapshot: { open: expanded }, setOpen() {}, setDetail() {} }),
      ProcessDetailsContext: { Provider: ({ children }) => children },
    },
    "./MessageBubble": {
      AssistantMessageBubble: "answer", UserMessageBubble: "user", UserMessageReadOnlyBubble: "user",
      proposedPlan: () => null,
    },
    "./ProcessSectionRow": { ProcessSectionRow: ({ section }) => section.blocks.map(block => ({ type: "process", props: { block } })) },
    "./FileGenerationRow": { FileGenerationRow: "draft" },
    "./CollapseBlurPanel": { CollapseBlurPanel: ({ open, children }) => ({ type: "panel", props: { hidden: !open, children } }) },
    "./WorkMetaRow": { WorkMetaRow: "meta" },
    "./TurnFooter": { TurnFooter: "footer" },
    "./SessionMarkerRow": { SessionMarkerRow: "marker" },
    "./SubagentGroup": { SubagentGroup: "agents" },
    "./WorkingOrb": { WorkingOrb: "orb" },
  };
  const module = { exports: {} };
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(path.join(root, timeline + "MessageTurn.tsx"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText, { module, exports: module.exports, require: name => dependencies[name] ?? require(name) });
  const rows = [];
  function walk(node, parents = []) {
    if (Array.isArray(node)) { node.forEach(child => walk(child, parents)); return; }
    if (!node || typeof node !== "object") return;
    const next = [...parents, `${typeof node.type === "function" ? node.type.name : String(node.type)}:${node.key ?? ""}`];
    if (typeof node.type === "function") { walk(node.type(node.props), next); return; }
    if (node.type === "footer") options.captureFooter?.(node.props);
    if (["answer", "process", "draft"].includes(node.type)) {
      const block = node.props.block;
      rows.push({ label: node.type === "draft" ? "write_file" : block.kind === "tool" ? block.tool.name : block.text,
        path: next.join("/"), id: block?.id });
    }
    walk(node.props.children, next);
  }
  walk(module.exports.MessageTurn({ turn, processing, busy: processing, onResend() {}, ...options }));
  return rows;
}

test("file summary uses checkpoint net totals and undo addresses only its owning run", () => {
  let footer, undoneRun;
  const turn = { blocks: [], activity: { id: "older-run", phase: "settled", generation: 0 },
    editedFiles: [{ path: "raw.txt", lines_added: 20, lines_removed: 10 }] };
  const change = { run_id: "older-run", available: true, running: false, undone: false,
    files: [{ path: "src/final.txt", additions: 2, deletions: 1 }] };
  const options = { change, captureFooter: props => { footer = props; }, onUndoChanges: id => { undoneRun = id; } };
  drawTurn(turn, false, false, options);
  assert.equal(footer.editedFiles[0].path, "src/final.txt");
  assert.equal(footer.editedFiles[0].lines_added, 2, "intermediate writes must not inflate net totals");
  footer.onUndoChanges();
  assert.equal(undoneRun, "older-run");
  drawTurn(turn, true, false, options);
  assert.equal(footer.onUndoChanges, undefined, "an executing turn must not offer undo");
  drawTurn(turn, false, false, { ...options, change: { ...change, undone: true } });
  assert.equal(footer.undone, true);
});

function currentTurn(live) {
  return groupTurns(chatMessagesToBlocks([live.user(), live.latest()]))[0];
}

test("turn rendering retains event order while narration, reasoning and a file stream interleave", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "content_delta", text: "First explanation" });
  live.dispatch({ type: "tool_started", call_id: "read", name: "read_file" });
  live.dispatch({ type: "tool_completed", call_id: "read", name: "read_file", ok: true });
  live.dispatch({ type: "reasoning_delta", text: "Check the file" });
  live.dispatch({ type: "model_tool_progress", step: 0, index: 0, call_id: "write", name: "write_file", argument_chars: 100 });
  assert.deepEqual(drawTurn(currentTurn(live)).map(row => row.label),
    ["First explanation", "read_file", "Check the file", "write_file"]);
});

test("streaming text keeps its keyed parent through tool start and run completion", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "content_delta", text: "I will write it" });
  const original = drawTurn(currentTurn(live))[0];
  live.dispatch({ type: "tool_started", call_id: "write", name: "write_file" });
  assert.equal(drawTurn(currentTurn(live)).find(row => row.label === original.label).path, original.path);
  live.dispatch({ type: "tool_completed", call_id: "write", name: "write_file", ok: true });
  live.dispatch({ type: "content_delta", text: "Saved" });
  const streaming = drawTurn(currentTurn(live));
  live.dispatch({ type: "run_completed", message: "Saved" });
  assert.deepEqual(drawTurn(currentTurn(live), false).map(row => row.path), streaming.map(row => row.path));
});

test("parallel file drafts update and become executable tools in their original slots", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "model_request_started", step: 0 });
  const progress = (index, id, count) => live.dispatch({ type: "model_tool_progress", step: 0, index,
    call_id: id, name: "write_file", argument_chars: count });
  progress(0, "a", 100);
  live.dispatch({ type: "content_delta", text: "Between files" });
  progress(1, "b", 200);
  progress(0, "a", 300);
  const before = currentTurn(live).blocks;
  assert.deepEqual(Array.from(before, block => block.kind), ["tool_draft", "assistant", "tool_draft"]);
  assert.equal(before[0].progress.argumentChars, 300);
  live.dispatch({ type: "tool_started", call_id: "b", name: "write_file" });
  live.dispatch({ type: "tool_started", call_id: "a", name: "write_file" });
  const after = currentTurn(live).blocks;
  assert.deepEqual(Array.from(after, block => block.id), Array.from(before, block => block.id));
  assert.deepEqual(Array.from(after, block => block.kind), ["tool", "assistant", "tool"]);
  assert.equal(after[0].tool.call_id, "a");
});

test("unexecuted file drafts clear on cancellation and completion", () => {
  for (const terminal of ["run_cancelled", "run_completed"]) {
    const live = liveAccumulator();
    live.dispatch({ type: "model_request_started", step: 0 });
    live.dispatch({ type: "model_tool_progress", step: 0, index: 0, name: "write_file", argument_chars: 100 });
    assert.equal(live.latest().parts.some(part => part.kind === "tool_draft"), true);
    live.dispatch({ type: terminal, message: "Done" });
    assert.equal(live.latest().parts.some(part => part.kind === "tool_draft"), false);
  }
});

test("a stalled file preview survives the actual idle-timeout retry and replaces in place", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "model_request_started", step: 3 });
  live.dispatch({ type: "reasoning_delta", text: "failed attempt reasoning" });
  live.dispatch({ type: "model_tool_progress", step: 3, index: 0, call_id: "old", name: "write_file",
    argument_chars: 2940, file_draft: { path: "pelican.html", before: "", after: "<svg>unfinished", after_start_line: 1 } });
  const before = currentTurn(live).blocks.find(block => block.kind === "tool_draft");
  live.dispatch({ type: "model_attempt_reset", step: 3, attempt: 1, reason: "model SSE idle timeout" });
  const waiting = live.latest().parts.find(part => part.kind === "tool_draft");
  assert.ok(waiting, "the last preview must remain visible while reconnecting");
  assert.equal(waiting.progress.draft.after, "<svg>unfinished");
  assert.equal(waiting.progress.argumentChars, 2940);
  assert.equal(waiting.progress.retry.attempt, 1);
  assert.equal(waiting.progress.retry.reason, "模型响应超时");
  assert.equal(live.latest().parts.some(part => part.text === "failed attempt reasoning"), false,
    "failed model output still rewinds; the preview is display-only");
  live.dispatch({ type: "model_tool_progress", step: 3, index: 0, call_id: "new", name: "write_file", argument_chars: 0,
    file_draft: { before: "", after: "" } });
  assert.equal(live.latest().parts.find(part => part.kind === "tool_draft").progress.draft.after, "<svg>unfinished");
  live.dispatch({ type: "model_tool_progress", step: 3, index: 0, call_id: "new", name: "write_file", argument_chars: 100,
    file_draft: { path: "pelican.html", before: "", after: "<svg>new attempt" } });
  const resumed = currentTurn(live).blocks.find(block => block.kind === "tool_draft");
  assert.equal(resumed.id, before.id);
  assert.equal(resumed.progress.retry, undefined);
  assert.equal(resumed.progress.argumentChars, 100);
  assert.equal(resumed.progress.draft.after, "<svg>new attempt");
  live.dispatch({ type: "tool_started", name: "write_file", call_id: "new" });
  assert.equal(currentTurn(live).blocks.find(block => block.kind === "tool").id, before.id);
  assert.equal(live.latest().parts.some(part => part.kind === "tool_draft"), false);
});

test("consecutive retries retain parallel previews and show only safe reasons", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "model_request_started", step: 0 });
  for (const index of [0, 1]) live.dispatch({ type: "model_tool_progress", step: 0, index,
    call_id: `old-${index}`, name: "write_file", argument_chars: 100,
    file_draft: { path: `${index}.html`, before: "", after: `preview-${index}` } });
  live.dispatch({ type: "model_attempt_reset", step: 0, attempt: 1, reason: "model SSE idle timeout" });
  live.dispatch({ type: "model_attempt_reset", step: 0, attempt: 2,
    reason: "request failed: error sending request for url (https://private.example/?api_key=secret-value) | caused by: client error (Connect) | caused by: operation timed out" });
  const drafts = live.latest().parts.filter(part => part.kind === "tool_draft");
  assert.equal(drafts.length, 2);
  assert.deepEqual(Array.from(drafts, part => part.progress.draft.after), ["preview-0", "preview-1"]);
  assert.ok(drafts.every(part => part.progress.retry.attempt === 2));
  assert.equal(live.latest().turn.progress.retry.reason, "连接模型服务超时");
  assert.doesNotMatch(JSON.stringify(live.latest()), /private\.example|secret-value/);
  live.dispatch({ type: "run_cancelled" });
  live.dispatch({ type: "model_tool_progress", step: 0, index: 0, name: "write_file", argument_chars: 999 });
  assert.equal(live.latest().parts.some(part => part.kind === "tool_draft"), false);
});

test("a repeated request-start for the same step does not restore an older retry preview", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "model_request_started", step: 0 });
  const progress = after => live.dispatch({ type: "model_tool_progress", step: 0, index: 0,
    call_id: after, name: "write_file", argument_chars: 100, file_draft: { before: "", after } });
  progress("first preview");
  live.dispatch({ type: "model_attempt_reset", step: 0, attempt: 1, reason: "model SSE idle timeout" });
  live.dispatch({ type: "model_request_started", step: 0 });
  progress("second preview");
  live.dispatch({ type: "model_attempt_reset", step: 0, attempt: 2, reason: "model SSE idle timeout" });
  const part = live.latest().parts.find(part => part.kind === "tool_draft");
  assert.equal(part.progress.draft.after, "second preview");
  assert.equal(part.progress.retry.attempt, 2);
});

test("missing call IDs consume one draft and late progress cannot resurrect it", () => {
  const live = liveAccumulator();
  const progress = index => live.dispatch({ type: "model_tool_progress", step: 0, index, name: "write_file", argument_chars: 100 });
  progress(0); progress(1);
  live.dispatch({ type: "tool_started", name: "write_file", call_id: "a" });
  assert.equal(live.latest().parts.filter(part => part.kind === "tool_draft").length, 1);
  progress(0);
  assert.equal(live.latest().parts.filter(part => part.kind === "tool_draft").length, 1);
  live.dispatch({ type: "tool_started", name: "write_file", call_id: "b" });
  assert.deepEqual(Array.from(live.latest().parts, part => part.tool.call_id), ["a", "b"]);
});

test("a live run keeps one disclosure epoch so mid-run tool/text flips do not refold it", () => {
  // working <-> answering is not a disclosure boundary: every tool call and
  // every burst of text flips it, and treating each flip as a new epoch made
  // the process panel fold and unfold over and over while the model worked.
  assert.equal(turnEpoch("working"), turnEpoch("answering"));
  assert.notEqual(turnEpoch("working"), turnEpoch("settled"));

  const store = new ProcessDisclosureStore();
  let activity = { id: "run", phase: "working", generation: 0 };
  const read = () => store.read("run", turnEpoch(activity.phase), activity.phase === "working");
  assert.equal(read().open, true);

  store.setDetail("run", "reasoning", true);
  activity = advanceTurnActivity(activity, "answering");
  assert.equal(read().open, true, "answering must not fold the panel mid-run");
  assert.equal(read().details["reasoning"], true, "mid-run details survive");
  assert.equal(read().open, true, "a later tool call must not refold it");

  activity = advanceTurnActivity(activity, "settled");
  assert.equal(read().open, false, "settling folds once");
  assert.equal(Object.keys(read().details).length, 0);
  assert.equal(advanceTurnActivity(activity, "working"), activity, "settled is terminal");
});

test("every terminal outcome folds exactly once", () => {
  for (const outcome of ["success", "failed", "cancelled", "blocked", "max_turns", "budget_exceeded", "context_exhausted"]) {
    const store = new ProcessDisclosureStore();
    let activity = { id: outcome, phase: "working", generation: 0 };
    const read = () => store.read(outcome, turnEpoch(activity.phase), activity.phase === "working");
    assert.equal(read().open, true);
    store.setDetail(outcome, "reasoning", true);
    activity = advanceTurnActivity(activity, "answering");
    assert.equal(read().open, true);
    activity = advanceTurnActivity(activity, "working");
    assert.equal(read().open, true);
    activity = advanceTurnActivity(activity, "settled");
    assert.equal(read().open, false);
    store.setOpen(outcome, true);
    assert.equal(read().open, true, "the user can still reopen a settled turn");
  }
});

test("manual details survive row remounts and are reset by whole-process collapse", () => {
  const store = new ProcessDisclosureStore();
  store.read("a", "settled", false);
  store.setOpen("a", true);
  for (const id of ["reasoning", "execution", "tool:c1", "dag:d1"]) store.setDetail("a", id, true);
  assert.equal(store.read("a", "settled", false).details["dag:d1"], true);
  store.setOpen("a", false);
  store.setOpen("a", true);
  assert.equal(store.read("a", "settled", false).detailsReset, true);
  assert.equal(Object.keys(store.read("a", "settled", false).details).length, 0);
  assert.equal(store.read("b", "settled", false).open, false);
});

test("store snapshots are stable and subscriptions stop after unmount", () => {
  const store = new ProcessDisclosureStore();
  assert.equal(store.read("a", "settled", false), store.read("a", "settled", false));
  let changes = 0;
  const unlisten = store.subscribe("a", () => changes++);
  store.setOpen("a", true);
  store.setOpen("a", true);
  assert.equal(changes, 1);
  unlisten();
  store.setOpen("a", false);
  assert.equal(changes, 1);
});

test("old subscriptions cannot rewind a later answer or settled phase", () => {
  const store = new ProcessDisclosureStore();
  store.read("a", "1:answering", false);
  assert.equal(store.read("a", "0:working", true).open, false);
  store.read("a", "settled", false);
  store.setOpen("a", true);
  assert.equal(store.read("a", "1:answering", false).open, true);
});

test("actual scroll hook distinguishes virtual-list clamping from user scrolling and preserves anchors", () => {
  const handlers = new Map();
  let observeResize;
  const nodes = [0, 400, 800].map((y, index) => ({ dataset: { processTurn: `turn-${index}` }, y,
    getBoundingClientRect() { return { top: this.y - container.scrollTop, bottom: this.y + 400 - container.scrollTop }; },
  }));
  const container = {
    scrollTop: 0, clientHeight: 500, scrollHeight: 1200,
    getBoundingClientRect: () => ({ top: 0, bottom: 500 }), querySelectorAll: () => nodes,
    addEventListener: (name, handler) => handlers.set(name, handler), removeEventListener() {},
  };
  const react = { useRef: value => ({ current: value }), useCallback: fn => fn, useLayoutEffect: fn => fn() };
  const source = fs.readFileSync(path.join(root, timeline + "useTimelineScroll.ts"), "utf8");
  const module = { exports: {} };
  vm.runInNewContext(ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText, {
    module, exports: module.exports, require: () => react,
    ResizeObserver: class { constructor(callback) { observeResize = callback; } observe() {} disconnect() {} },
  });
  module.exports.useTimelineScroll({ current: container }, { current: {} }, 0, 24);
  assert.equal(container.scrollTop, 700);
  // Browser layout clamps an old position while virtual rows are measured.
  container.scrollHeight = 1500; container.scrollTop = 600;
  handlers.get("scroll")();
  assert.equal(container.scrollTop, 1000);
  handlers.get("wheel")(); container.scrollTop = 450; handlers.get("scroll")(); handlers.get("scrollend")();
  nodes[1].y += 100; container.scrollHeight += 100; observeResize();
  assert.equal(container.scrollTop, 550);
  handlers.get("wheel")(); container.scrollTop = 1100; handlers.get("scroll")(); handlers.get("scrollend")();
  container.scrollHeight += 100; observeResize();
  assert.equal(container.scrollTop, 1200);
});

// Execute the actual App accumulator functions, not a second implementation.
function liveAccumulator() {
  const source = fs.readFileSync(path.join(root, "src/App.tsx"), "utf8");
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const names = [
    "updateTranscript",
    "mutateParts",
    "appendDelta",
    "upsertTool",
    "finalize",
    "finalizeCancelled",
    "appendSettledRunError",
    "onEvent",
    "finishRun",
  ];
  const declarations = new Map();
  function visit(node) {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && names.includes(node.name.text)) {
      declarations.set(node.name.text, node.initializer.getText(ast));
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.equal(declarations.size, names.length);
  const activity = { id: "run-a", phase: "working", generation: 0 };
  const messages = [{ role: "user", content: "question", turn: activity }, { role: "assistant", content: "", parts: [], turn: activity }];
  const liveTranscripts = { current: new Map([["session-a", messages]]) };
  const activeRuns = { current: new Map([["session-a", "run-a"]]) };
  let running = new Set(["session-a"]);
  let stopping = new Set(["run-a"]);
  const context = vm.createContext({
    i18n: require("./test-i18n.cjs").default,
    liveTranscripts, runKey: "session-a", runId: "run-a", runStart: Date.now(), advanceTurnActivity, projectTurnProgress,
    rewindModelAttemptParts, syncFileDraftParts, upsertTimelineTool,
    activeRunIdsRef: activeRuns, pendingKey: "pending-a", ownerTask: undefined,
    goal: undefined, requestedPlanMode: false, approvedPlan: undefined,
    activePendingRunKeyRef: { current: null },
    preflightAbortControllersRef: { current: new Map() },
    runPhaseRef: { current: new Map() },
    setRunningSessionIds: update => { running = update(running); },
    setStoppingRunIds: update => { stopping = update(stopping); },
    setActivePendingRunKey: update => update(null), setApprovals: update => update([]),
    scheduleTranscriptRender() {}, console: { log() {} },
    asObjectRecord: value => value, summarize: (_, output) => String(output ?? ""),
  });
  const parseImages = ast.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === "toolResultImages");
  const script = parseImages.getText(ast) + "\nlet modelAttemptBaseParts = null;\nlet observedTerminal = null;\nlet settledErrorReported = false;\nconst goalInput = undefined;\nconst planForExecution = undefined;\n" + names.map(name => `const ${name} = ${declarations.get(name)};`).join("\n") + "\nglobalThis.dispatch = onEvent; globalThis.finish = finishRun; globalThis.appendSettledRunError = appendSettledRunError;";
  vm.runInContext(ts.transpileModule(script, { compilerOptions: { target: ts.ScriptTarget.ES2020 } }).outputText, context);
  return {
    dispatch: context.dispatch, finish: context.finish,
    appendError: context.appendSettledRunError,
    latest: () => liveTranscripts.current.get("session-a")[1],
    user: () => liveTranscripts.current.get("session-a")[0],
    replace: messages => liveTranscripts.current.set("session-a", messages),
    activeRuns, running: () => running,
    stopping: () => stopping,
  };
}

test("real live events fold output, reopen tools/approval/retry, preserve markers and settle failures", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "model_request_started", step: 0 });
  live.dispatch({ type: "reasoning_delta", text: "inspect" });
  live.dispatch({ type: "tool_started", name: "shell", call_id: "c1" });
  live.dispatch({ type: "content_delta", text: "waiting" });
  assert.equal(live.latest().turn.phase, "working");
  live.dispatch({ type: "tool_completed", name: "shell", call_id: "c1", ok: false, output: "retry" });
  live.dispatch({ type: "content_delta", text: "answer" });
  assert.equal(live.latest().turn.phase, "answering");
  live.dispatch({ type: "run_awaiting_approval" });
  assert.equal(live.latest().turn.phase, "working");
  live.dispatch({ type: "model_request_started", step: 1 });
  live.dispatch({ type: "context_compacted", strategy: "summary", summary: "saved", tokens_before: 10, tokens_after: 5 });
  live.dispatch({ type: "content_delta", text: "withdrawn answer" });
  live.dispatch({ type: "model_attempt_reset" });
  assert.equal(live.latest().turn.phase, "working");
  assert.equal(live.latest().parts.some(part => part.text === "withdrawn answer"), false);
  assert.equal(live.latest().parts.some(part => part.kind === "compact_boundary"), true);
  live.dispatch({ type: "run_failed", reason: "network stopped" });
  assert.equal(live.latest().turn.phase, "settled");
  assert.equal(live.user().turn, live.latest().turn);
  assert.match(live.latest().turn.finalAnswer, /network stopped/);
});

test("structured screenshot completion retains its file reference and ignores ordinary output", () => {
  const live = liveAccumulator();
  const attachment = { id: "screen_1", kind: "image", path: "fixture/capture.png" };
  live.dispatch({ type: "tool_started", name: "screen_capture", call_id: "s1" });
  live.dispatch({ type: "tool_completed", name: "screen_capture", call_id: "s1", ok: true,
    output: { images: [{ id: "fake", path: "never-shown.png" }] },
    content: [{ type: "text", text: "captured" }, { type: "image", attachment }],
  });
  assert.deepEqual(JSON.parse(JSON.stringify(live.latest().parts[0].tool.images)), [attachment]);
});

test("authoritative completion is displayed even when earlier narration already streamed", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "content_delta", text: "I will inspect" });
  live.dispatch({ type: "tool_started", name: "shell", call_id: "c1" });
  live.dispatch({ type: "tool_completed", name: "shell", call_id: "c1", ok: true });
  live.dispatch({ type: "run_completed", message: "Final result" });
  assert.match(live.latest().content, /Final result/);
  const turn = groupTurns(chatMessagesToBlocks([live.user(), live.latest()]))[0];
  const sections = deriveTurnSections(turn, false);
  assert.equal(sections.assistantContentBlocks[0].text, "Final result");
  assert.equal(sections.processBlocks.some(block => block.text === "I will inspect"), true);
});

test("cancelled tool-only runs settle; successful final text is not duplicated", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "tool_started", name: "shell", call_id: "c1" });
  live.dispatch({ type: "run_cancelled" });
  assert.equal(live.latest().turn.phase, "settled");
  assert.equal(live.latest().parts[0].tool.status, "error");
  const other = liveAccumulator();
  other.dispatch({ type: "content_delta", text: "Final result" });
  other.dispatch({ type: "run_completed", message: "Final result" });
  const sections = deriveTurnSections(groupTurns(chatMessagesToBlocks([other.user(), other.latest()]))[0], false);
  assert.equal(sections.assistantContentBlocks.length, 1);
  assert.equal(sections.processBlocks.length, 0);
});

test("cancelling an interleaved stream preserves every visible text and reasoning segment", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "reasoning_delta", text: "first thought" });
  live.dispatch({ type: "content_delta", text: "first text" });
  live.dispatch({ type: "reasoning_delta", text: "second thought" });
  live.dispatch({ type: "content_delta", text: "second text" });
  live.dispatch({ type: "run_cancelled" });
  assert.equal(live.latest().content, "first textsecond text");
  assert.equal(live.latest().reasoning, "first thoughtsecond thought");
  assert.deepEqual(Array.from(live.latest().parts, part => part.text), ["first thought", "first text", "second thought", "second text"]);
});

test("a cancelled child timeline keeps narration in the process and retains the full run duration", () => {
  const activity = { id: "child", phase: "settled", generation: 0, finalAnswer: null };
  const messages = [
    { role: "user", content: "Check the layout", turn: activity, runMs: 5810 },
    { role: "assistant", parts: [{ kind: "text", text: "I will inspect" }], turn: activity },
  ];
  const [turn] = groupTurns(chatMessagesToBlocks(messages));
  const sections = deriveTurnSections(turn, false);
  assert.equal(turn.runMs, 5810);
  assert.equal(sections.assistantContentBlocks.length, 0);
  assert.equal(sections.processBlocks[0].text, "I will inspect");
});

test("a settled cancellation keeps its execution result and surfaces a late persistence error once", () => {
  const live = liveAccumulator();
  live.dispatch({ type: "tool_started", name: "shell", call_id: "c1" });
  live.dispatch({ type: "run_cancelled" });
  live.appendError("persistence error: audit injected cancel audit storage failure");
  live.appendError("duplicate persistence error");
  assert.equal(live.latest().turn.phase, "settled");
  assert.equal(live.latest().parts[0].tool.status, "error");
  assert.equal(live.latest().parts.filter((part) => part.kind === "text").length, 1);
  assert.match(live.latest().content, /audit injected cancel audit storage failure/);
  assert.doesNotMatch(live.latest().content, /duplicate persistence error/);
  assert.equal(live.latest().tone, "error");
  const blocks = chatMessagesToBlocks([live.user(), live.latest()]);
  assert.equal(blocks.some((block) => block.kind === "assistant" && /audit injected cancel audit storage failure/.test(block.text)), true);
});

test("turn keys survive prepending history and phase changes", () => {
  const messages = [{ id: "u1", role: "user", content: "question", turn: { id: "run-a", phase: "settled", generation: 0 } }, { id: "a1", role: "assistant", content: "answer" }];
  const first = groupTurns(chatMessagesToBlocks(messages))[0];
  const next = groupTurns(chatMessagesToBlocks([{ id: "old", role: "user", content: "older" }, ...messages]))[1];
  assert.equal(stableTurnKey(first, 0), stableTurnKey(next, 1));
});

test("an identical earlier narration stays in the process when a tool followed it", () => {
  const source = { role: "assistant", content: "done" };
  const turn = { activity: { id: "run-a", phase: "settled", generation: 0, finalAnswer: "done" }, blocks: [
    { kind: "assistant", id: "narration", text: "done", source },
    { kind: "tool", id: "tool", tool: { call_id: "c1", name: "shell", status: "ok" } },
  ] };
  const sections = deriveTurnSections(turn, false);
  assert.equal(sections.processBlocks[0].id, "narration");
  assert.equal(sections.assistantContentBlocks[0].id, "run-a-final");
});

test("an old run's trailing events cannot settle or overwrite a new run", () => {
  const live = liveAccumulator();
  const activity = { id: "run-b", phase: "working", generation: 0 };
  const messages = [{ role: "user", content: "new question", turn: activity }, { role: "assistant", content: "", parts: [], turn: activity }];
  live.replace(messages);
  live.dispatch({ type: "tool_started", name: "old tool", call_id: "old" });
  live.dispatch({ type: "run_failed", reason: "old failure" });
  assert.equal(live.latest(), messages[1]);
  assert.equal(live.latest().turn.phase, "working");
  assert.equal(live.latest().parts.length, 0);
});

test("old transport cleanup keeps the new run busy and preserves its ownership", () => {
  const live = liveAccumulator();
  live.activeRuns.current.set("session-a", "run-b");
  live.finish();
  assert.equal(live.activeRuns.current.get("session-a"), "run-b");
  assert.equal(live.running().has("session-a"), true);
  assert.equal(live.stopping().has("run-a"), false);
  const completed = liveAccumulator();
  completed.finish();
  assert.equal(completed.activeRuns.current.has("session-a"), false);
  assert.equal(completed.running().has("session-a"), false);
  assert.equal(completed.stopping().has("run-a"), false);
});

test("saved plugin mentions restore the plugin ID and label for display and resend", () => {
  const [block] = chatMessagesToBlocks([{
    id: "saved", role: "user",
    content: '<context-items><context-item index="1" kind="plugin" id="checker" name="Check &amp; Review">Use the plugin.</context-item></context-items>Inspect changes',
  }]);
  assert.equal(block.text, "Inspect changes");
  assert.equal(JSON.stringify(block.mentions), JSON.stringify([{ kind: "plugin", id: "checker", name: "Check & Review" }]));
});
