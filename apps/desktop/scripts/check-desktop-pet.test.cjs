const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const test = require('node:test');
const ts = require('typescript');
const root = path.join(__dirname, '../src-tauri/resources/pets/dsh-pet');
const catalog = require(path.join(root, 'catalog.json'));
const character = catalog.characters[0];
const { isOptionalAsset, isBundledAsset } = require('./prepare-pet-assets.cjs');

test('Tauri ships the maid, shared notices, and optional character covers, with one separate pack per optional character', () => {
  const { bundle } = require('../src-tauri/tauri.conf.json');
  const { tag, packs } = require('../src-tauri/pet-packs.json');
  const cwd = path.resolve(__dirname, '../src-tauri');
  const prefix = 'resources/pets/dsh-pet/';
  const shipped = bundle.resources.flatMap(pattern => fs.globSync(pattern, { cwd }))
    .map(file => file.replaceAll('\\', '/')).filter(file => file.startsWith('resources/pets/'));
  const bundled = catalog.files.filter(file => isBundledAsset(file.path));
  assert.deepEqual(new Set(shipped), new Set([prefix + 'catalog.json', ...bundled.map(f => prefix + f.path)]));
  assert.equal(tag, `pets-v${catalog.resourceVersion}`);
  assert.deepEqual(Object.keys(packs).sort(), catalog.characters.slice(1).map(c => c.id).sort());
  for (const [id, pack] of Object.entries(packs)) {
    assert.match(pack.sha256, /^[a-f0-9]{64}$/);
    assert.ok(Number.isSafeInteger(pack.bytes) && pack.bytes > 0, id);
  }
});

test('collection artwork is separate from full-canvas first-frame posters', () => {
  const assets = new Set(catalog.files.map(file => file.path));
  for (const pet of catalog.characters) {
    assert.ok(pet.poster && assets.has(pet.poster), pet.id);
    assert.notEqual(pet.thumbnail, pet.poster, pet.id);
    if (pet.id !== 'blue-maid') {
      assert.ok(pet.thumbnail.endsWith('/cover.png'), pet.id);
      assert.ok(assets.has(pet.thumbnail));
      assert.ok(isOptionalAsset(pet.poster));
      assert.equal(isOptionalAsset(pet.thumbnail), false, `${pet.id} cover is bundled`);
      continue;
    }
    const bytes = fs.readFileSync(path.join(root, pet.poster));
    assert.equal(bytes.readUInt32BE(16), pet.canvas.width, pet.id);
    assert.equal(bytes.readUInt32BE(20), pet.canvas.height, pet.id);
  }
});

test('the original character, videos, and previews ship with the catalog', () => {
  const files = new Set(catalog.files.map(item => item.path));
  assert.ok(files.has(character.thumbnail));
  assert.ok(files.has(character.preview));
  assert.equal(Object.keys(character.actions).length, 114);
  for (const action of Object.values(character.actions)) {
    assert.ok(files.has(action.file));
    assert.ok(!action.preview || files.has(action.preview));
    assert.equal(action.width, character.canvas.width);
    assert.equal(action.height, character.canvas.height);
  }
  for (const file of catalog.files.filter(file => isBundledAsset(file.path))) {
    const data = fs.readFileSync(path.join(root, file.path));
    assert.equal(data.length, file.bytes, file.path);
    assert.equal(crypto.createHash('sha256').update(data).digest('hex'), file.sha256, file.path);
  }
  for (const { actions } of [...character.groups, ...Object.values(character.states)]) {
    for (const action of actions) assert.ok(character.actions[action], action);
  }
});

const filename = path.join(__dirname, '../src/pet/api.ts');
const output = ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText;
const mockModule = { exports: {} };
new Function('require', 'exports', output)(() => ({ isTauri: () => false }), mockModule.exports);
const { resolveAction, workState } = mockModule.exports;

test('state mapping preserves approvals and multiple active runs', () => {
  assert.equal(workState({ activeRuns: 2, pendingApprovals: 1, runningActions: 1 }), 'waiting');
  assert.equal(workState({ activeRuns: 2, pendingApprovals: 0, runningActions: 1 }), 'working');
  assert.equal(workState({ activeRuns: 1, pendingApprovals: 0, runningActions: 0 }), 'thinking');
  assert.equal(workState({ activeRuns: 0, pendingApprovals: 0, runningActions: 0 }), 'idle');
});

test('missing or unplayable animations fall back to an available loop', () => {
  assert.equal(resolveAction(character, 'success').loop, false);
  assert.equal(resolveAction(character, 'thinking').loop, true);
  assert.notEqual(resolveAction(character, 'click', 0).name, resolveAction(character, 'click', 1).name);
  const result = structuredClone(character);
  delete result.actions[result.states.result.actions[0]];
  assert.equal(resolveAction(result, 'result').name, result.states.working.actions[0]);
  const failed = result.states.working.actions[0];
  assert.equal(resolveAction(result, 'result', 0, failed).name, result.states.idle.actions[0]);
  assert.equal(resolveAction(result, 'idle', 0, result.states.idle.actions[0]), null);
});

const idleFile = path.join(__dirname, '../src/pet/idle-actions.ts');
const idleModule = { exports: {} };
new Function('exports', ts.transpileModule(fs.readFileSync(idleFile, 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText)(idleModule.exports);
const { availableActionGroups, chooseIdleAction, idleDelay } = idleModule.exports;

test('the idle rotation uses existing clips and does not repeat a clip when alternatives exist', () => {
  const all = Array.from({ length: 10000 }, (_, i) => chooseIdleAction(character, undefined, i / 10000));
  for (const name of ['东张西望', '原地小憩沉眠', '原地左转奔跑', '吃白饭', '原地专心玩魔方']) {
    assert.ok(all.includes(name), name);
  }
  assert.ok(all.filter(name => name === '东张西望').length > all.filter(name => name === '原地左转奔跑').length);
  assert.notEqual(chooseIdleAction(character, '东张西望', 0), '东张西望');
  assert.equal(chooseIdleAction({ actions: {} }), undefined);
  assert.equal(idleDelay(0), 45000);
  assert.equal(idleDelay(1), 90000);
});

test('all six optional characters have pinned assets, work states, gestures and movement timing', () => {
  assert.deepEqual(catalog.characters.map(c => c.id), ['blue-maid', 'gpt', 'claude', 'gemini', 'glm', 'kimi', 'grok']);
  const assets = new Map(catalog.files.map(file => [file.path, file]));
  for (const pet of catalog.characters.slice(1)) {
    assert.equal(Object.keys(pet.actions).length, 112, pet.id);
    assert.ok(assets.has(pet.thumbnail));
    for (const file of [pet.thumbnail, ...Object.values(pet.actions).map(a => a.file)]) {
      const entry = assets.get(file);
      assert.ok(entry, file);
      assert.ok(file.startsWith(`ai-pet-7in1/${pet.id}/`));
      assert.match(entry.sha256, /^[a-f0-9]{64}$/);
      assert.ok(entry.bytes > 0);
    }
    for (const state of ['idle', 'thinking', 'working', 'waiting', 'success', 'error', 'drag', 'click', 'enter', 'sleep']) {
      const action = resolveAction(pet, state);
      assert.ok(action, `${pet.id}: ${state}`);
      assert.ok(pet.states[state].actions.includes(action.name), `${pet.id}: ${state} must not silently fall back`);
    }
    const accessible = new Set(availableActionGroups(pet).flatMap(group => group.actions));
    for (const name of Object.keys(pet.actions)) {
      assert.ok(accessible.has(name) || pet.states.idle.actions.includes(name) || pet.states.drag.actions.includes(name), name);
    }
    const walk = pet.actions['原地左转走路'].movement;
    assert.equal(walk.leadMs, 0);
    assert.equal(walk.tailMs, 0);
    assert.ok(pet.actions['原地左转奔跑'].movement.tailMs < 1000);
    assert.ok(pet.groups.some(group => group.id === '专属' && group.weight > 0));
  }
});

test('random gestures come from each selected character and exclude utility state groups', () => {
  for (const pet of catalog.characters) {
    const allowed = new Set(pet.groups.filter(group => group.weight > 0).flatMap(group => group.actions));
    for (let i = 0; i < 1000; i++) {
      const name = chooseIdleAction(pet, undefined, i / 1000);
      assert.ok(allowed.has(name), `${pet.id}: ${name}`);
      assert.notEqual(chooseIdleAction(pet, name, i / 1000), name);
    }
  }
  const custom = { actions: { run: {}, nap: {} }, groups: [
    { id: 'move', actions: ['run'], weight: 5 }, { id: '小动作', actions: ['nap'], weight: 2 },
  ] };
  assert.equal(chooseIdleAction(custom, 'run'), 'nap');
  assert.equal(chooseIdleAction(custom, 'nap'), 'run');
});
