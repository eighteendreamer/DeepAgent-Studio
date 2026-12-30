const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const source = fs.readFileSync(path.join(__dirname, '../src/App.tsx'), 'utf8');
const ast = ts.createSourceFile('App.tsx', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
const callbacks = new Map();
function visit(node) {
  if (ts.isVariableDeclaration(node) && ['onNewChat', 'onSelectProject', 'onNewSectionChat'].includes(node.name.getText(ast))) {
    callbacks.set(node.name.getText(ast), node.initializer.arguments[0].getText(ast));
  }
  ts.forEachChild(node, visit);
}
visit(ast);
const compiled = ts.transpileModule([...callbacks].map(([name, body]) => `const ${name} = ${body};`).join('\n') +
  '\nglobalThis.handlers = {onNewChat, onSelectProject, onNewSectionChat};', {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
}).outputText;
const deferred = () => { let resolve, reject; const promise = new Promise((a, b) => { resolve = a; reject = b; }); return { promise, resolve, reject }; };
const tick = () => new Promise(setImmediate);
function host(overrides = {}) {
  const calls = [], errors = [];
  const state = {
    i18n: require('./test-i18n.cjs').default,
    view: 'chat', activeId: 'workspace-session', activeIdRef: { current: 'workspace-session' },
    activeProjectPath: 'D:/cs-test', detailRef: { current: { summary: { id: 'workspace-session' }, project_path: 'D:/cs-workspace' } },
    sessions: [{ id: 'workspace-session', updated_at: 1 }],
    navigationIntentRef: { current: 0 }, projectSelectionRef: { current: null }, pendingNewChatSectionRef: { current: null },
    sessionPrefetch: { take: async () => { throw Error('unexpected history read'); } },
    setActiveProject: async project => { calls.push(['save', project]); },
    setActiveProjectPath: project => { state.activeProjectPath = project; calls.push(['display', project]); },
    navigateTo: (id, view) => { state.navigationIntentRef.current++; state.activeIdRef.current = id; calls.push(['navigate', id, view]); },
    message: { error: text => errors.push(text) },
    ...overrides,
  };
  vm.runInNewContext(compiled, state);
  return { ...state.handlers, state, calls, errors };
}

test('rail new chat inherits the exact current session path before opening the draft', async () => {
  const h = host(); await h.onNewChat();
  assert.deepEqual(h.calls, [['save', 'D:/cs-workspace'], ['display', 'D:/cs-workspace'], ['navigate', null, 'start']]);
});
test('explicit project and explicit no-project override the viewed session', async () => {
  for (const project of ['D:/other/workspace', null]) {
    const h = host(); await h.onNewChat(project);
    assert.equal(h.calls[0][1], project);
    assert.deepEqual(h.calls.at(-1), ['navigate', null, 'start']);
  }
});
test('projectless session never inherits the globally selected directory', async () => {
  const h = host({ detailRef: { current: { summary: { id: 'workspace-session' }, project_path: null } } });
  await h.onNewChat(); assert.equal(h.calls[0][1], null);
});
test('home draft keeps its chosen project instead of inheriting an old selected session', async () => {
  const h = host({ view: 'start' }); await h.onNewChat(); assert.equal(h.calls[0][1], 'D:/cs-test');
});
test('stale detail is resolved by session identity without guessing folder names', async () => {
  const read = deferred();
  const h = host({ detailRef: { current: { summary: { id: 'old-session' }, project_path: 'D:/wrong' } },
    sessionPrefetch: { take: async (id, revision) => { assert.equal(id, 'workspace-session'); assert.equal(revision, 1); return read.promise; } } });
  const opening = h.onNewChat(); await tick(); assert.deepEqual(h.calls, []);
  read.resolve({ summary: { id: 'workspace-session' }, project_path: 'E:/same-name/workspace' });
  await opening; assert.equal(h.calls[0][1], 'E:/same-name/workspace');
});
test('directory failure leaves the conversation open and reports a message', async () => {
  const h = host({ setActiveProject: async () => { throw Error('directory unavailable'); } });
  await h.onNewChat(); assert.deepEqual(h.calls, []); assert.match(h.errors.join(), /directory unavailable/);
});
test('an asynchronous project error uses the current language and keeps the cause', async () => {
  const i18n = require('./test-i18n.cjs').testI18n('ka').default;
  const h = host({ i18n, setActiveProject: async () => { throw Error('offline'); } });
  await h.onNewChat();
  assert.deepEqual(h.errors, [i18n.t('appNotice.switchFailed', { error: 'Error: offline' })]);
});
test('navigation supersedes a pending session lookup', async () => {
  const read = deferred(); const h = host({ detailRef: { current: null }, sessionPrefetch: { take: () => read.promise } });
  const opening = h.onNewChat(); h.state.navigationIntentRef.current++;
  read.resolve({ summary: { id: 'workspace-session' }, project_path: 'D:/cs-workspace' });
  await opening; assert.deepEqual(h.calls, []);
});
test('lookup failure and a mismatched history response never open an unrelated draft', async () => {
  for (const read of [async () => { throw Error('history unavailable'); }, async () => ({ summary: { id: 'wrong-session' }, project_path: 'D:/wrong' })]) {
    const h = host({ detailRef: { current: null }, sessionPrefetch: { take: read } });
    await h.onNewChat(); assert.deepEqual(h.calls, []); assert.equal(h.errors.length, 1);
  }
});
test('leaving the conversation while the backend switches project prevents late navigation', async () => {
  const save = deferred(); const h = host({ setActiveProject: () => save.promise });
  const opening = h.onNewChat(); await tick();
  h.state.navigationIntentRef.current++; save.resolve(); await opening;
  assert.equal(h.calls.some(call => call[0] === 'navigate'), false);
});
test('newer explicit project selection supersedes an in-flight new-chat switch', async () => {
  const save = deferred(); let count = 0;
  const h = host({ setActiveProject: async () => { if (++count === 1) await save.promise; } });
  const opening = h.onNewChat(); await tick();
  const selection = h.onSelectProject('D:/new-choice'); save.resolve(); await opening; await selection;
  assert.equal(h.calls.some(call => call[0] === 'navigate'), false);
  assert.equal(h.state.activeProjectPath, 'D:/new-choice');
});
test('section assignment follows successful opening and is skipped after failure', async () => {
  const h = host(); await h.onNewSectionChat('section'); assert.equal(h.state.pendingNewChatSectionRef.current, 'section');
  const failed = host({ setActiveProject: async () => { throw Error('refused'); } });
  await failed.onNewSectionChat('section'); assert.equal(failed.state.pendingNewChatSectionRef.current, null);
});
