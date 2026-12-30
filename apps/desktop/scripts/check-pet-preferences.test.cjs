const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const ts = require('typescript');
const moduleUnderTest = { exports: {} };
new Function('exports', 'require', ts.transpileModule(fs.readFileSync(path.join(__dirname, '../src/pet/preferences.ts'), 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText)(moduleUnderTest.exports, name => { assert.equal(name, '../i18n'); return require('./test-i18n.cjs'); });
const { createPetPreferenceQueue } = moduleUnderTest.exports;

function fixture() {
  let saved = { enabled: true, sleeping: false, characterId: 'blue-maid', size: 462, alwaysOnTop: true, followWork: true, bubbles: true };
  const writes = [], views = [], errors = [];
  let readError;
  const queue = createPetPreferenceQueue({
    write: patch => new Promise((resolve, reject) => writes.push({ patch, reject, finish(persist = true) {
      if (persist) saved = { ...saved, ...patch };
      queue.receive({ ...saved });
      resolve({ ...saved });
    }, persist() { saved = { ...saved, ...patch }; } })),
    read: async () => { if (readError) throw readError; return { ...saved }; },
    publish: value => views.push(value), onError: error => errors.push(error),
  });
  queue.receive(saved);
  return { queue, writes, views, errors, failRead() { readError = new Error('offline'); } };
}
const tick = () => new Promise(resolve => setImmediate(resolve));

test('rapid selections coalesce and an older native receipt cannot replace the latest selection', async () => {
  const { queue, writes, views } = fixture();
  const a = queue.update({ characterId: 'gpt' });
  const b = queue.update({ characterId: 'claude' });
  const c = queue.update({ characterId: 'grok' });
  assert.equal(writes.length, 1);
  assert.equal(queue.current().characterId, 'grok');
  writes[0].finish();
  await tick();
  assert.equal(queue.current().characterId, 'grok');
  assert.equal(writes.length, 2);
  assert.deepEqual(writes[1].patch, { characterId: 'grok' });
  assert.ok(views.slice(3).every(view => view.characterId === 'grok'));
  writes[1].finish();
  assert.deepEqual(await Promise.all([a, b, c]), [true, true, true]);
});

test('returning to the original pet while a write is pending persists the return choice', async () => {
  const { queue, writes } = fixture();
  const a = queue.update({ characterId: 'gpt' });
  const b = queue.update({ characterId: 'blue-maid' });
  writes[0].finish();
  await tick();
  writes[1].finish();
  await Promise.all([a, b]);
  assert.equal(queue.current().characterId, 'blue-maid');
});

test('on/off and customization remain editable during a selection and retain the latest toggle', async () => {
  const { queue, writes } = fixture();
  const a = queue.update({ characterId: 'gpt' });
  const b = queue.update(current => ({ enabled: !current.enabled }));
  const c = queue.update({ size: 560 });
  assert.equal(queue.current().enabled, false);
  writes[0].finish();
  await tick();
  assert.equal(queue.current().enabled, false);
  assert.deepEqual(writes[1].patch, { enabled: false, size: 560 });
  const d = queue.update(current => ({ enabled: !current.enabled }));
  writes[1].finish();
  await tick();
  assert.equal(queue.current().enabled, true);
  writes[2].finish();
  await Promise.all([a, b, c, d]);
  assert.equal(queue.current().size, 560);
});

test('a failed save rolls back only its own intent while a later choice still succeeds', async () => {
  const { queue, writes, errors } = fixture();
  const a = queue.update({ characterId: 'gpt' });
  const b = queue.update({ characterId: 'kimi' });
  writes[0].reject(new Error('window failed'));
  assert.equal(await a, false);
  assert.equal(queue.current().characterId, 'kimi');
  writes[1].finish();
  assert.equal(await b, true);
  assert.equal(errors.length, 1);
  assert.equal(queue.current().characterId, 'kimi');
});

test('reconcile errors after persistence and preserve both errors if reread also fails', async () => {
  const f = fixture();
  const a = f.queue.update({ characterId: 'gpt' });
  f.writes[0].persist();
  f.writes[0].reject(new Error('window failed'));
  assert.equal(await a, false);
  assert.equal(f.queue.current().characterId, 'gpt');
  f.failRead();
  const b = f.queue.update({ size: 600 });
  f.writes[1].reject(new Error('disk failed'));
  assert.equal(await b, false);
  assert.match(String(f.errors[1]), /disk failed.*offline/);
  assert.equal(f.queue.current().size, 462);
  const c = f.queue.update({ size: 580 });
  f.writes[2].finish();
  assert.equal(await c, true);
});

test('waking clears sleeping, and repeated identical choices do not write', async () => {
  const { queue, writes } = fixture();
  queue.receive({ ...queue.current(), sleeping: true });
  const a = queue.update({ enabled: true });
  assert.equal(queue.current().sleeping, false);
  assert.equal(await queue.update({ enabled: true }), true);
  assert.equal(writes.length, 1);
  writes[0].finish();
  await a;
});
