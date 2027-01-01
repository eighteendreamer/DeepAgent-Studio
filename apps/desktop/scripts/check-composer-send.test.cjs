const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

test('a rejected queue write keeps the draft and attachments; retry retains its request id and double-clicks coalesce', async () => {
  const fs = require('node:fs'), path = require('node:path'), ts = require('typescript'), vm = require('node:vm');
  const source = fs.readFileSync(path.join(__dirname, '../src/components/Composer.tsx'), 'utf8');
  const ast = ts.createSourceFile('Composer.tsx', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let initializer;
  function visit(node) { if (ts.isVariableDeclaration(node) && node.name.getText(ast) === 'submitWithAttachments') initializer = node.initializer.getText(ast); ts.forEachChild(node, visit); }
  visit(ast); assert(initializer);
  const ids = [], clears = [], sends = [], attachment = { id: 'image-one', status: 'ready' };
  const surface = {}, editor = {}, mirror = {};
  let complete, rejected = true, sequence = 0;
  const context = {
    appearancePreview: true, recording: null,
    queueEdit: undefined, includeWeb: false, setWebRequested(value) { context.includeWeb = value; },
    composerPreferences: { ready: true, preferences: { follow_up_behavior: 'queue' } },
    followUpLock: { current: false }, pendingFollowUp: { current: null },
    submissionScope: 'session-one', hasComposerContent: true, attachmentsBlocked: false, fullControls: false, draftText: 'hello', draftValue: 'hello', mode: null,
    attachments: [attachment], selectedSkills: [], selectedMentions: [], selectedModel: 'fixture', modelOptions: [{ id: 'fixture', hasApiKey: true }], activeModelOptions: [], slashTitles: new Set(), busy: true,
    composerRef: { current: { querySelector: () => surface } }, textareaRef: { current: editor }, mirrorRef: { current: mirror },
    messageSendMotion: { prepare: (...args) => sends.push(['flight', ...args]) },
    onSubmit: (...args) => sends.push(['submit', args.at(-1)]),
    message: { error() {}, warning() {} }, t: value => value, pendingDraftValueRef: { current: 'hello' },
    setSubmittingFollowUp() {}, setDraftMode() {}, setCursorPos() {}, setSelectionRange() {},
    setAttachments: update => clears.push(update([attachment])), setSelectedSkills() {}, setSelectedMentions() {},
    setPreview: () => {}, inlineEdit: undefined, remote: false,
    onChange: value => clears.push(value), setDraftValue: value => clears.push(value),
    crypto: { randomUUID: () => `request-${++sequence}` },
    onFollowUp: async (...args) => { ids.push(args.at(-1)); if (rejected) return new Promise((resolve, reject) => { complete = () => reject(Error('disk full')); }); return true; },
  };
  const fn = vm.runInNewContext(ts.transpileModule(initializer, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText, context);
  await fn();
  assert.deepEqual(ids, [], 'an appearance preview cannot enqueue a draft');
  assert.deepEqual(clears, []);
  context.appearancePreview = false;
  context.recording = { draft: 'hello' };
  await fn();
  assert.deepEqual(ids, [], 'recording cannot enqueue or clear the draft');
  assert.deepEqual(clears, []);
  context.recording = null;
  const first = fn(); await fn(); assert.equal(ids.length, 1);
  assert.deepEqual(sends, [], 'a pending queue write does not clone the editor');
  complete(); await first; assert.equal(clears.length, 0);
  rejected = false; context.busy = false; await fn();
  assert.deepEqual(ids, ['request-1', 'request-1']);
  assert.equal(context.pendingFollowUp.current, null);
  assert(clears.some(value => value === ''));
  assert(clears.some(value => Array.isArray(value) && value.length === 0));
  context.busy = true;
  await fn('guide');
  assert.deepEqual(sends, [], 'queue retries and explicit guidance do not start a flight');
  context.busy = false;
  await fn();
  assert.deepEqual(sends, [['flight', editor, mirror, surface, 'hello'], ['submit', 'hello']]);
  context.includeWeb = true;
  context.t = key => key === 'composer.addMenu.webPrompt' ? 'Search first: ' : key;
  await fn();
  assert.deepEqual(sends.at(-1), ['submit', 'Search first: hello']);
  assert.equal(context.includeWeb, false, 'search only applies to the requested turn');
  await fn();
  assert.deepEqual(sends.at(-1), ['submit', 'hello']);
});

test('long prompts protect Enter without breaking IME, short messages or explicit submission', () => {
  const { composerEnterAction: action } = loadTypeScript('../src/components/composerSendPolicy.ts');
  const base = { key: 'Enter', text: 'a'.repeat(1000), protection: true, busy: false, behavior: 'queue' };
  assert.equal(action(base), 'newline');
  assert.equal(action({ ...base, ctrlKey: true }), 'send');
  assert.equal(action({ ...base, shiftKey: true }), 'newline');
  assert.equal(action({ ...base, composing: true, ctrlKey: true }), null);
  assert.equal(action({ ...base, protection: false }), 'send');
  assert.equal(action({ ...base, text: '😀'.repeat(999) }), 'send');
  assert.equal(action({ ...base, text: '😀'.repeat(1000) }), 'newline');
});

test('running submissions select queue or guide; the protected-long-text chord is unambiguous', () => {
  const { composerEnterAction: action } = loadTypeScript('../src/components/composerSendPolicy.ts');
  const base = { key: 'Enter', text: 'short', protection: true, busy: true, behavior: 'queue' };
  assert.equal(action(base), 'queue');
  assert.equal(action({ ...base, ctrlKey: true }), 'guide');
  assert.equal(action({ ...base, behavior: 'guide' }), 'guide');
  assert.equal(action({ ...base, behavior: 'guide', ctrlKey: true }), 'queue');
  assert.equal(action({ ...base, text: 'a'.repeat(1000), ctrlKey: true }), 'queue');
  assert.equal(action({ ...base, text: 'a'.repeat(1000), ctrlKey: true, shiftKey: true }), 'guide');
});

test('composer preferences coalesce reads, ignore stale snapshots, retain confirmed state on failure and reload after restart', async () => {
  let saved = { revision: 0, long_text_protection: false, follow_up_behavior: 'queue' };
  let reads = 0, fail = false, event, resolveRead;
  const api = { getInvoke: () => async (command, args) => {
    if (command === 'composer_initialize') { reads++; const preferences = reads === 1 ? await new Promise(resolve => { resolveRead = resolve; }) : saved; return { protocol_version: 1, preferences }; }
    if (fail) throw Error('database unavailable');
    saved = { ...saved, ...args.patch, revision: saved.revision + 1 }; return saved;
  } };
  const imports = { '../i18n': require('./test-i18n.cjs'), '../api': api, '@tauri-apps/api/event': { listen: async (_, fn) => { event = fn; return () => {}; } } };
  const store = loadTypeScript('../src/components/composerPreferences.ts', imports);
  const first = store.loadComposerPreferences(), second = store.loadComposerPreferences();
  await new Promise(setImmediate);
  assert.equal(reads, 1); assert.equal(store.useComposerPreferences.getState().ready, false);
  saved = { revision: 4, long_text_protection: true, follow_up_behavior: 'guide' };
  event({ payload: saved });
  resolveRead({ revision: 0, long_text_protection: false, follow_up_behavior: 'queue' });
  await Promise.all([first, second]);
  assert.deepEqual(store.useComposerPreferences.getState().preferences, saved);
  fail = true;
  await assert.rejects(store.changeComposerPreferences({ long_text_protection: false }), /database unavailable/);
  assert.deepEqual(store.useComposerPreferences.getState().preferences, saved);
  fail = false;
  await store.changeComposerPreferences({ long_text_protection: false });
  const reopened = loadTypeScript('../src/components/composerPreferences.ts', imports);
  await reopened.loadComposerPreferences();
  assert.deepEqual(reopened.useComposerPreferences.getState().preferences, saved);
  assert.equal(saved.follow_up_behavior, 'guide');
});
