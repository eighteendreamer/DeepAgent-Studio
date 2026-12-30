const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const root = path.resolve(__dirname, '..');

function load(relative, dependencies = {}) {
  const module = { exports: {} };
  const source = fs.readFileSync(path.join(root, relative), 'utf8');
  const code = ts.transpileModule(source, { compilerOptions: {
    module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX,
  } }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports, require: name => name === "react-i18next" ? require("./test-i18n.cjs") : dependencies[name] ?? require(name) });
  return module.exports;
}

test('changes capsule opens the workspace directly without a changes popover or fetching', () => {
  let opens = 0, refreshes = 0;
  const jsx = (type, props) => ({ type, props });
  const deps = {
    react: { useRef: () => ({ current: null }), useState: () => [null, () => {}], useEffect() {} },
    'react/jsx-runtime': { jsx, jsxs: jsx },
    './shadcn/button': { Button: 'button' },
    './shadcn/popover': Object.fromEntries(['Popover', 'PopoverContent', 'PopoverTitle', 'PopoverTrigger'].map(k => [k, k])),
    './shadcn/item': Object.fromEntries(['Item', 'ItemActions', 'ItemContent', 'ItemGroup', 'ItemMedia', 'ItemTitle'].map(k => [k, k])),
    './shadcn/utils': { cn: (...s) => s.filter(Boolean).join(' ') },
  };
  const { ComposerActivityBar } = load('src/components/ComposerActivityBar.tsx', deps);
  const tree = ComposerActivityBar({ runActive: true, todos: [{ id: '1', text: 'work', status: 'pending' }],
    changes: [{ path: 'file.ts', additions: 1, deletions: 0, statsAvailable: true }], gitAvailable: true,
    onOpenChanges: () => opens++, onRefreshChanges: () => refreshes++ });
  const all = [];
  function walk(n) { if (Array.isArray(n)) return n.forEach(walk); if (!n || typeof n !== 'object') return; all.push(n); walk(n.props?.children); }
  walk(tree);
  const entry = all.find(n => n.type === 'button' && n.props['data-composer-changes'] !== undefined);
  assert.ok(entry, 'changes must be a direct workspace button');
  entry.props.onClick(); entry.props.onClick();
  assert.equal(opens, 2);
  assert.equal(refreshes, 0, 'workspace owns loading, not the composer');
  assert.equal(all.filter(n => n.type === 'Popover').length, 1, 'only steps retain a popover');
});

test('diff parser preserves real old/new line numbers, hunk gaps and metadata', () => {
  const { parseChangeDiff } = load('src/components/changes/changeDiff.ts');
  const rows = parseChangeDiff('diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -10,3 +10,4 @@\n keep\n-old\n+new\n+extra\n end\n@@ -30 +31 @@\n-last\n+next\n');
  const removed = rows.find(r => r.kind === 'remove');
  assert.equal(rows[0].omittedLines, 9);
  assert.equal(removed.oldLine, 11);
  assert.equal(removed.newLine, null);
  const added = rows.find(r => r.text === 'extra');
  assert.equal(added.newLine, 12);
  const next = rows.find(r => r.text === 'next');
  assert.equal(next.newLine, 31);
  assert.ok(rows.some(r => r.kind === 'hunk' && r.omittedLines === 17));
  assert.ok(!rows.some(r => r.text === '--- a/x' || r.text === '+++ b/x'));
});

test('workspace diff hides zero-context hunk headers but keeps changed lines', () => {
  const diff = { text: '@@ -0,0 +1,2 @@\n+first\n+second\n', truncated: false, unavailable_reason: null };
  const jsx = (type, props) => ({ type, props });
  const component = load('src/components/changes/ChangeDiffView.tsx', {
    react: {
      useEffect() {},
      useMemo: fn => fn(),
      useState: value => [typeof value === 'function' ? value() : value, () => {}],
    },
    'react/jsx-runtime': { jsx, jsxs: jsx },
    '../shadcn/button': { Button: 'button' },
    './changeDiff': load('src/components/changes/changeDiff.ts'),
    './changeQueries': { cachedDiff: () => diff, loadChangeDiff: async () => diff },
  }).ChangeDiffView;
  const tree = component({ cacheKey: 'fixture', load: async () => diff, wrap: false });
  const rendered = JSON.stringify(tree);
  assert.ok(!rendered.includes('@@ -0,0 +1,2 @@'));
  assert.ok(rendered.includes('first'));
  assert.ok(rendered.includes('second'));
});

test('long unchanged context is folded without losing lines', () => {
  const { parseChangeDiff, foldChangeContext } = load('src/components/changes/changeDiff.ts');
  const text = '@@ -1,16 +1,16 @@\n' + Array.from({ length: 15 }, (_, i) => ' line ' + i).join('\n') + '\n-old\n+new\n';
  const rows = parseChangeDiff(text);
  const folded = foldChangeContext(rows);
  const fold = folded.find(r => r.kind === 'fold');
  assert.ok(fold && fold.rows.length > 0);
  assert.equal(folded.flatMap(r => r.kind === 'fold' ? r.rows : [r]).length, rows.length);
});

test('turn and diff reads coalesce, cache by revision and do not cache failures', async () => {
  let reads = 0, resolve;
  const deferred = new Promise(done => { resolve = done; });
  const queries = load('src/components/changes/changeQueries.ts', {
    '../../api': { workspaceChangeTurns: async () => { reads++; return deferred; } },
  });
  const first = queries.loadChangeTurns('session-a', 'revision:0');
  const second = queries.loadChangeTurns('session-a', 'revision:0');
  assert.equal(reads, 1);
  resolve([{ checkpoint_id: 'a', files: [] }]);
  assert.equal(await first, await second);
  await queries.loadChangeTurns('session-a', 'revision:0');
  assert.equal(reads, 1);
  assert.equal(queries.cachedTurns('session-b').length, 0);
  let diffReads = 0;
  const failed = () => { diffReads++; return Promise.reject(new Error('fixture failure')); };
  await assert.rejects(queries.loadChangeDiff('file:1', failed), /fixture failure/);
  const data = { text: '+ok', truncated: false, unavailable_reason: null };
  assert.equal(await queries.loadChangeDiff('file:1', async () => { diffReads++; return data; }), data);
  assert.equal(await queries.loadChangeDiff('file:1', failed), data);
  assert.equal(diffReads, 2);
});

test('a slow earlier revision cannot replace the latest turn cache', async () => {
  const requests = [];
  const queries = load('src/components/changes/changeQueries.ts', {
    '../../api': { workspaceChangeTurns: () => new Promise(resolve => requests.push(resolve)) },
  });
  const old = queries.loadChangeTurns('session', 'old:0');
  const next = queries.loadChangeTurns('session', 'new:0');
  requests[1]([{ checkpoint_id: 'new', files: [] }]); await next;
  requests[0]([{ checkpoint_id: 'old', files: [] }]); await old;
  assert.equal(queries.cachedTurns('session')[0].checkpoint_id, 'new');
});

test('a read started before undo cannot resurrect the original state', async () => {
  let resolve;
  const queries = load('src/components/changes/changeQueries.ts', {
    '../../api': { workspaceChangeTurns: () => new Promise(done => { resolve = done; }) },
  });
  const pending = queries.loadChangeTurns('session', 'revision:0');
  queries.saveUndoneTurn('session', 'revision', { run_id: 'old', checkpoint_id: 'cp', undone: true, files: [] });
  resolve([{ run_id: 'old', checkpoint_id: 'cp', undone: false, files: [] }]);
  await pending;
  assert.equal(queries.cachedTurns('session')[0].undone, true);
});
