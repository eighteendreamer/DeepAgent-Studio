const test = require('node:test');
const assert = require('node:assert/strict');
const i18n = require('./test-i18n.cjs');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

test('old host is detected once and never receives unsupported queue commands', async () => {
  const calls = [];
  const api = { getInvoke: () => async command => { calls.push(command); throw `Command ${command} not found`; } };
  const preferences = loadTypeScript('../src/components/composerPreferences.ts', { '../i18n': i18n, '../api': api, '@tauri-apps/api/event': { listen: async () => () => {} } });
  await Promise.all([preferences.loadComposerPreferences(), preferences.loadComposerPreferences()]);
  await preferences.loadComposerPreferences();
  assert.equal(preferences.useComposerPreferences.getState().status, 'unsupported');
  assert.equal(calls.length, 1);
  const queues = loadTypeScript('../src/followUpApi.ts', { './i18n': i18n, './api': api, './components/composerPreferences': preferences });
  await queues.loadFollowUps('old-session');
  assert.deepEqual(calls, ['composer_initialize']);
  await assert.rejects(queues.submitFollowUp('old-session', {}), /重启/);
});

test('queue baselines are passive, coalesce inflight loads, refresh on reattach and reject stale revisions', async () => {
  const handlers = new Map(), emitted = [], calls = [];
  let resolveRead, revision = 3;
  const queue = { revision, paused: false, items: [{ state: 'dispatching', request: { id: 'claimed' } }] };
  const imports = {
    './i18n': i18n, './api': { getInvoke: () => async command => { calls.push(command); if (calls.length === 1) return new Promise(resolve => { resolveRead = resolve; }); return { ...queue, revision }; } },
    './components/composerPreferences': { loadComposerPreferences: async () => {}, useComposerPreferences: { getState: () => ({ status: 'ready' }) } },
    '@tauri-apps/api/event': { listen: async (name, handler) => { handlers.set(name, handler); return () => {}; } },
  };
  const previous = global.window;
  global.window = { dispatchEvent: event => emitted.push(event) };
  try {
    const queues = loadTypeScript('../src/followUpApi.ts', imports);
    const first = queues.loadFollowUps('session'), second = queues.loadFollowUps('session');
    await new Promise(setImmediate); assert.equal(calls.length, 1);
    resolveRead(queue); await Promise.all([first, second]);
    assert.equal(emitted.length, 0, 'claim snapshots cannot announce an admitted run');
    revision = 4; await queues.loadFollowUps('session'); assert.equal(calls.length, 2);
    handlers.get('composer://follow-ups')({ payload: { session_id: 'session', queue: { ...queue, revision: 2 } } });
    assert.equal(queues.useFollowUps.getState().queues.session.revision, 4);
    handlers.get('composer://run-started')({ payload: { session_id: 'session', run_id: 'admitted-run' } });
    assert.equal(emitted.length, 1);
    assert.deepEqual(emitted[0].detail, { sessionId: 'session', runId: 'admitted-run' });
    handlers.get('composer://follow-ups')({ payload: { session_id: 'session', queue: { ...queue, revision: 5 } } });
    assert.equal(emitted.length, 1, 'later queue snapshots cannot re-announce the run');
  } finally { if (previous === undefined) delete global.window; else global.window = previous; }
});

test('a failed handshake retries only explicitly and detects an incompatible protocol version', async () => {
  const instance = i18n.testI18n('zh');
  const ja = require('../src/locales/ja.json');
  instance.default.addResourceBundle('ja', 'translation', ja);
  let calls = 0;
  const state = loadTypeScript('../src/components/composerPreferences.ts', {
    '../i18n': instance, '../api': { getInvoke: () => async () => { if (++calls === 1) throw Error('temporary host failure'); return { protocol_version: 99 }; } },
    '@tauri-apps/api/event': { listen: async () => () => {} },
  });
  await assert.rejects(state.loadComposerPreferences(), /temporary host failure/);
  await assert.rejects(state.loadComposerPreferences(), /temporary host failure/);
  assert.equal(calls, 1);
  await state.loadComposerPreferences(true);
  assert.equal(state.useComposerPreferences.getState().status, 'unsupported');
  assert.equal(calls, 2);
  await instance.default.changeLanguage('ja');
  assert.equal(state.composerPreferenceError(state.useComposerPreferences.getState()), ja.composer.preferences.protocolMismatch);
});
