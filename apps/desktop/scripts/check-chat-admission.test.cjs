// Execute the production App submit/stop callbacks and API client.
// React state is hosted in memory; only Tauri IPC/notifications are controlled.
// No provider, image file, real desktop window, or user database is accessed.
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { test } = require("node:test");
const ts = require("typescript");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

const tick = () => new Promise(setImmediate);
function deferred() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}

function appCallbacks() {
  const source = readFileSync(path.join(__dirname, "../src/App.tsx"), "utf8");
  const ast = ts.createSourceFile("App.tsx", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const helperNames = ["draftPositions", "escapeXmlAttr", "buildSkillContext",
    "normalizeSkillSelections", "buildSkillContexts", "buildMentionContexts",
    "buildPromptWithAttachments"];
  const helpers = new Map();
  const callbacks = new Map();
  function visit(node) {
    if (ts.isFunctionDeclaration(node) && helperNames.includes(node.name?.text)) {
      helpers.set(node.name.text, node.getText(ast));
    }
    if (ts.isVariableDeclaration(node) && ["onSubmit", "onStopRun"].includes(node.name.getText(ast))) {
      assert.equal(node.initializer.expression.getText(ast), "useCallback");
      callbacks.set(node.name.getText(ast), node.initializer.arguments[0].getText(ast));
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
  assert.equal(helpers.size, helperNames.length, "load the real attachment helpers");
  assert.equal(callbacks.size, 2, "load both production callbacks in full");
  return ts.transpileModule([
    ...helpers.values(),
    ...Array.from(callbacks, ([name, code]) => `const ${name} = ${code};`),
    "globalThis.auditCallbacks = { onSubmit, onStopRun };",
  ].join("\n"), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  }).outputText;
}

const callbacksCode = appCallbacks();
test("user text keeps indentation, blank lines and adjacent mixed references on replay", () => {
  const { stripUserContext } = loadTypeScript("../src/components/chat-timeline/chatMessageMapper.ts");
  const text = "\n    first\n\n\n  second\t\n";
  assert.equal(stripUserContext(text), text);
  const context = '<skill-context id="a" offset="2">skill</skill-context>\n\n' +
    '<context-items>\n<context-item kind="file" offset="1">file</context-item>\n</context-items>\n\n';
  assert.equal(stripUserContext(context + text), "\n\uE001\uE000" + text.slice(1));
  assert.equal(stripUserContext(context.replace('offset="2"', '') + text), text);
  assert.equal(stripUserContext(context.replace('offset="2"', 'offset="900"') + text), text);
  assert.equal(stripUserContext(text + "\n\n<attachments>file</attachments>"), text);
});
const { parsePetCommand } = loadTypeScript("../src/pet/command.ts");

test("stream envelopes filter other runs without logging every incoming event", () => {
  const source = readFileSync(path.join(__dirname, "../src/api.ts"), "utf8");
  const ast = ts.createSourceFile("api.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const unwrap = ast.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === "unwrapRunPayload");
  assert.ok(unwrap);
  const logs = [];
  const context = { console: { log: (...args) => logs.push(args) } };
  vm.runInNewContext(ts.transpileModule(unwrap.getText(ast) + ";globalThis.unwrap=unwrapRunPayload;", {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText, context);
  for (let chunk = 0; chunk < 100; chunk++) {
    const payload = { type: "content_delta", text: String(chunk) };
    assert.equal(context.unwrap({ run_id: "current", payload }, "current"), payload);
    assert.equal(context.unwrap({ run_id: "other", payload }, "current"), null);
    assert.equal(context.unwrap(payload, "current"), payload);
  }
  assert.deepEqual(logs, []);
});

test("/pet without a description or reference prompts before admission", async () => {
  const warnings = [];
  const context = {
    parsePetCommand,
    messageSendMotion: { take: () => null },
    message: { warning: (value) => warnings.push(value) },
    t: (key) => key,
  };
  vm.runInNewContext(callbacksCode, context);
  await context.auditCallbacks.onSubmit("/pet");
  assert.deepEqual(warnings, ["desktopPet.creation.needDescription"]);
  assert.equal(parsePetCommand("/pet-shop"), null);
  assert.equal(parsePetCommand("use /pet"), null);
});

test("a direct send rerouted to the queue cancels its prepared flight before the queue write", async () => {
  const steps = [];
  const context = {
    parsePetCommand,
    recordAction() {},
    view: "chat",
    activeId: "audit-session",
    chatEnvMode: "remote", chatConnectionId: "fixture-server",
    activeRunIdsRef: { current: new Map([["audit-session", "running"]]) },
    planModeChangeKeys: { current: new Set() },
    projectSelectionRef: { current: null },
    localStorage: { getItem: () => null },
    messageSendMotion: { take: () => ({ cancel: () => steps.push("cancel") }) },
    crypto: { randomUUID: () => "queued-request" },
    useComposerPreferences: { getState: () => ({ preferences: { follow_up_behavior: "queue" } }) },
    submitFollowUp: async (_, request) => {
      assert.equal(request.env_mode, "remote");
      assert.equal(request.connection_id, "fixture-server");
      steps.push("queue write");
    },
  };
  vm.runInNewContext(callbacksCode, context);
  assert.equal(await context.auditCallbacks.onSubmit("queued after a run started"), true);
  assert.deepEqual(steps, ["cancel", "queue write"]);
  context.chatConnectionId = null;
  context.message = { error: key => steps.push(key) };
  context.t = key => key;
  assert.equal(await context.auditCallbacks.onSubmit("missing SSH connection"), false);
  assert.equal(steps.at(-1), "chatView.selectSshConnection");
  context.chatEnvMode = undefined;
  context.message.warning = key => steps.push(key);
  assert.equal(await context.auditCallbacks.onSubmit("loading history"), false);
  assert.equal(steps.at(-1), "chatView.environmentLoading");
});

async function exerciseRun({ images = false, fresh = false, beforeAck = false, planning = false, pet = false, task = false, switchAway = false }) {
  const admissionRelease = deferred();
  let startEntered = deferred();
  let settled = deferred();
  const handlers = new Map();
  const admitted = new Set();
  const calls = [];
  const notifications = [];
  const timers = new Set();
  let submitted;
  let planReview = { active: false, proposal: null };
  let cancelAccepted;
  const api = loadTypeScript("../src/api.ts", {
    "@tauri-apps/api/core": { invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === "start_chat_v2") {
        submitted = args;
        admitted.add(args.runId);
        startEntered.resolve();
        if (beforeAck) await admissionRelease.promise;
        return { run_id: args.runId, session_id: "audit-session", accepted: true };
      }
      if (command === "cancel_run") {
        // Matches RunCoordinator::request_cancel and the Tauri ACK mapping:
        // an id not yet admitted/registered has no cancellation alias.
        const accepted = admitted.has(args.runId);
        cancelAccepted = accepted;
        return { accepted, state: accepted ? "cancelling" : "not_found" };
      }
      if (command === "get_plan_mode") return planReview.active;
      if (command === "get_plan_review") return planReview;
      throw new Error(`unexpected IPC: ${command}`);
    } },
    "@tauri-apps/api/event": { listen: async (name, callback) => {
      handlers.set(name, callback);
      return () => { handlers.delete(name); };
    } },
  });
  const { advanceTurnActivity } = loadTypeScript("../src/components/chat-timeline/processDisclosure.ts", { "../../i18n": require("./test-i18n.cjs") });
  const previews = loadTypeScript("../src/components/conversationModePreview.ts");
  const context = {
    ...api, ...previews, advanceTurnActivity, console, parsePetCommand, recordAction() {},
    setPetDraft: () => {},
    modePreviews: new Map(), planMode: false,
    updateModePreview: (key, update) => {
      context.modePreviews = previews.updateConversationModePreview(context.modePreviews, key, update);
    },
    updateSessionPlanMode: async (sessionId, active) => {
      calls.push({ command: "set_plan_mode", args: { sessionId, active } });
      return true;
    },
    AbortController,
    messageSendMotion: { take: () => null },
    visibleSessionIdRef: { current: fresh ? null : "audit-session" },
    activeId: fresh ? null : "audit-session", view: task ? "automation" : fresh ? "start" : "chat",
    taskRequest: task ? {id: "task-one"} : null,
    taskChats: { current: new Map() },
    chatEnvMode: "local", chatConnectionId: null, selectEnvironment: () => {},
    activeIdRef: { current: fresh ? null : "audit-session" },
    activePendingRunKey: null, activePendingRunKeyRef: { current: null },
    activeRunIdsRef: { current: new Map() }, runningSessionIds: new Set(),
    planModeChangeKeys: { current: new Set() },
    preflightAbortControllersRef: { current: new Map() },
    runPhaseRef: { current: new Map() },
    pendingNewChatSectionRef: { current: null }, projectSelectionRef: { current: null },
    liveTranscripts: { current: new Map() }, messagesRef: { current: [] },
    messages: [], stoppingRunIds: new Set(), approvals: [], contextUsageByKey: new Map(),
    navState: { history: [], index: -1 }, questionsBySession: {},
    STREAM_RENDER_INTERVAL_MS: 16,
    localStorage: { getItem: key => fresh ? null : key === "envMode" ? "remote" : "other-server" },
    refreshSessions: () => {},
    refreshSessionGoal: () => {},
    runUiTransition: (action) => action(),
    clearQuestionSession: (previous) => previous,
    t: (key, values) => `${key}${values ? JSON.stringify(values) : ""}`,
    message: {
      error: (value) => notifications.push({ kind: "error", value }),
      info: (value) => notifications.push({ kind: "info", value }),
    },
    window: {
      __TAURI_INTERNALS__: {},
      setTimeout: (action, ms) => {
        const timer = setTimeout(() => { timers.delete(timer); action(); }, ms);
        timers.add(timer);
        return timer;
      },
      clearTimeout: (timer) => { clearTimeout(timer); timers.delete(timer); },
    },
  };
  for (const [setter, state] of Object.entries({
    setMessages: "messages", setActiveId: "activeId", setView: "view",
    setChatFrameKey: "chatFrameKey", setActivePendingRunKey: "activePendingRunKey",
    setStoppingRunIds: "stoppingRunIds", setApprovals: "approvals",
    setContextUsageByKey: "contextUsageByKey", setNavState: "navState",
    setPlanMode: "planMode", setRunningSessionIds: "runningSessionIds", setModePreviews: "modePreviews",
    setQuestionsBySession: "questionsBySession",
  })) {
    context[setter] = (update) => {
      context[state] = typeof update === "function" ? update(context[state]) : update;
      if (setter === "setRunningSessionIds" && context[state].size === 0) settled.resolve();
    };
  }
  const priorWindow = globalThis.window;
  globalThis.window = context.window;
  let submission;
  try {
    vm.runInNewContext(callbacksCode, context, { filename: "audit-production-app-callbacks.js" });
    if (planning) {
      const plan = () => context.modePreviews.get("audit-session")?.plan;
      const publishCompletion = async (text, status = "completed") => {
        await tick();
        handlers.get("chat://event")({ payload: { run_id: submitted.runId, payload: status === "completed"
          ? { type: "run_completed", message: text }
          : { type: "run_failed", reason: text } } });
        handlers.get("session://completed")({ payload: {
          run_id: submitted.runId, session_id: "audit-session", status, error: status === "completed" ? null : text,
        } });
        await settled.promise;
      };
      const markdown = "# Workspace audit\n\n1. Inspect sources.\n2. Run the validation suite.";
      const proposal = { id: "durable-plan", markdown };
      await context.auditCallbacks.onSubmit("Plan an audit", [], undefined, undefined, [], [{ kind: "plan_mode" }]);
      await startEntered.promise;
      assert.equal(submitted.initialPlanMode, true);
      assert.equal(submitted.prompt, "Plan an audit", "host owns plan instructions");
      await tick();
      assert.equal(plan()?.phase, "drafting", "the pending preview moves to the admitted session");
      assert.equal(calls.filter((call) => call.command === "start_chat_v2").length, 1, "drafting must not start execution");
      planReview = { active: true, proposal: null };
      await publishCompletion("Ordinary assistant text");
      await tick();
      assert.equal(plan()?.phase, "planning");
      await context.auditCallbacks.onSubmit("Start a goal", [], undefined, undefined, [], [{ kind: "goal", text: "goal" }]);
      assert.equal(calls.filter((call) => call.command === "start_chat_v2").length, 1, "a goal cannot replace active planning");

      startEntered = deferred(); settled = deferred();
      await context.auditCallbacks.onSubmit("Continue", [], undefined, undefined, [], [{ kind: "plan_mode" }]);
      await startEntered.promise;
      planReview = { active: true, proposal };
      await publishCompletion("Event content is not the authoritative plan text");
      await tick();
      assert.equal(plan()?.phase, "review");
      assert.equal(plan()?.markdown, markdown);
      assert.equal(plan()?.proposalId, proposal.id);

      for (const status of ["failed", "completed"]) {
        startEntered = deferred(); settled = deferred();
        await context.auditCallbacks.onSubmit("Implement the confirmed plan", [], undefined, undefined, [], [], "Implement plan", proposal);
        await startEntered.promise;
        assert.equal(plan()?.phase, "executing");
        assert.equal(submitted.initialPlanMode, false);
        assert.equal(submitted.sessionId, "audit-session");
        assert.equal(submitted.confirmedPlanId, proposal.id);
        assert.equal(calls.filter((call) => call.command === "set_plan_mode").length, 0);
        assert.ok(!submitted.prompt.includes(markdown), "text is resolved by the backend");
        if (status === "completed") planReview = { active: false, proposal: null };
        await publishCompletion(status === "completed" ? "Implementation verified" : "Rejected before consuming proposal", status);
        await tick();
        assert.equal(plan()?.phase, status === "failed" ? "review" : undefined);
      }
      return;
    }
    submission = context.auditCallbacks.onSubmit(pet ? "/pet 创建一只黑猫" : "audit image turn", images ? (pet ? [1] : [1, 2]).map((index) => ({
      id: `audit-image-${index}`, name: `fixture-${index}.png`, kind: "image", mime: "image/png",
      originalPath: `G:/audit/fixture-${index}.png`, source: "file", size: 100, status: "ready", sha256: "ab".repeat(32),
      extractedText: index === 1 ? "LEGACY_RECOGNIZED_IMAGE" : undefined,
    })) : []);
    await startEntered.promise;
    if (!beforeAck) await tick();
    const startsBeforeStop = calls.filter((call) => call.command === "start_chat_v2").length;
    const start = calls.find(call => call.command === "start_chat_v2");
    assert.equal(start.args.envMode, "local");
    assert.equal(start.args.connectionId, null);
    const locallyRunning = context.activeRunIdsRef.current.size === 1;
    context.auditCallbacks.onStopRun();
    await tick();
    const cancelsBeforeRelease = calls.filter((call) => call.command === "cancel_run").length;
    const stoppingBeforeRelease = context.stoppingRunIds.size > 0;
    if (switchAway) {
      context.view = "automation";
      context.taskRequest = { id: "task-two" };
      context.activePendingRunKeyRef.current = context.activePendingRunKey = null;
      context.activeIdRef.current = context.activeId = "other-session";
      context.messages = [];
    }
    admissionRelease.resolve();
    await submission;
    await tick();
    const startsAfterStop = calls.filter((call) => call.command === "start_chat_v2").length - startsBeforeStop;
    // Release the actual runChat completion path, including its 100ms delay.
    // This is controlled cleanup, not a claim that the earlier stop worked.
    handlers.get("chat://event")?.({ payload: {
      run_id: submitted.runId, payload: { type: "run_cancelled" },
    } });
    handlers.get("session://completed")({ payload: {
      run_id: submitted.runId, session_id: "audit-session", status: "completed", error: null,
    } });
    await settled.promise;
    await tick();
    if (task) {
      assert.equal(context.taskChats.current.get("task-one"), "audit-session");
      assert.equal(context.view, "automation");
      assert.equal(context.navState.history.length, 0);
    }
    if (switchAway) {
      assert.equal(context.activeId, "other-session");
      assert.deepEqual(context.messages, []);
    }
    return {
      fresh, images, beforeAck, locallyRunning, startsBeforeStop, startsAfterStop,
      cancelsBeforeRelease, cancelAccepted, stoppingBeforeRelease,
      submittedPrompt: submitted?.prompt,
      cancelNotFoundVisible: notifications.some((item) => item.kind === "error" && item.value.includes("composer.cancelNotFound")),
      attachmentsSubmitted: submitted?.attachments,
      cancelsAfterAck: calls.filter((call) => call.command === "cancel_run").length,
      unexpectedVisionCalls: calls.filter((call) => /vision/.test(call.command)).length,
      preflightToolsSubmitted: submitted?.preflightTools.length ?? 0,
      listenersAfterFinish: handlers.size,
    };
  } finally {
    admissionRelease.resolve();
    for (const timer of timers) clearTimeout(timer);
    if (priorWindow === undefined) delete globalThis.window;
    else globalThis.window = priorWindow;
  }
}

const options = { timeout: 5000 };
test("automation binds a new session without leaving the task", async () => {
  await exerciseRun({ fresh: true, task: true });
});

test("late admissions and completions leave the newly selected task alone", async () => {
  for (const task of [false, true]) {
    await exerciseRun({ fresh: true, task, beforeAck: true, switchAway: true });
  }
});

for (const images of [false, true]) {
  for (const fresh of [false, true]) {
    for (const beforeAck of [false, true]) {
      const title = (fresh ? "new" : "continued") + (images ? " image" : " text") + (beforeAck ? " stops during admission" : " stops after admission");
      test(title, options, async () => {
        const result = await exerciseRun({ images, fresh, beforeAck });
        assert.equal(result.locallyRunning, true);
        assert.equal(result.startsBeforeStop, 1);
        assert.equal(result.startsAfterStop, 0);
        assert.equal(result.stoppingBeforeRelease, true);
        assert.equal(result.cancelsBeforeRelease, beforeAck ? 0 : 1);
        assert.equal(result.cancelsAfterAck, 1, "cancel the admitted run exactly once");
        assert.equal(result.cancelAccepted, true);
        assert.equal(result.cancelNotFoundVisible, false);
        assert.equal(result.unexpectedVisionCalls, 0, "no independent vision API requests");
        assert.equal(result.preflightToolsSubmitted, 0);
        assert.doesNotMatch(result.submittedPrompt, /LEGACY_RECOGNIZED_IMAGE/);
        assert.equal(result.attachmentsSubmitted.length, images ? 2 : 0);
        for (const attachment of result.attachmentsSubmitted) {
          assert.equal(attachment.type, "image");
          assert.equal(attachment.sha256, "ab".repeat(32));
        }
        assert.equal(result.listenersAfterFinish, 0);
      });
    }
  }
}


test("planning reviews only a durable proposal and confirms its ID without unlocking in the UI", options, async () => {
  await exerciseRun({ fresh: true, planning: true });
});

test("goal time uses the saved backend clock across pauses and reloads", () => {
  const { goalElapsedMs } = loadTypeScript("../src/components/conversationModePreview.ts");
  const paused = { revision: "paused", objective: "Check the UI", status: "paused", elapsedMs: 5000, resumedAt: null, detail: null };
  assert.equal(goalElapsedMs(paused, 26000), 5000);
  assert.equal(goalElapsedMs({ ...paused, revision: "resumed", status: "active", resumedAt: 26000 }, 28000), 7000);
});


test("/pet keeps its slash prefix and sends the admitted image through the chat run", options, async () => {
  const result = await exerciseRun({ images: true, fresh: true, pet: true });
  assert.equal(result.submittedPrompt, "/pet 创建一只黑猫");
  assert.equal(result.startsBeforeStop, 1);
  assert.equal(result.attachmentsSubmitted.length, 1);
  assert.equal(result.attachmentsSubmitted[0].type, "image");
  assert.equal(result.attachmentsSubmitted[0].sha256, "ab".repeat(32));
});
