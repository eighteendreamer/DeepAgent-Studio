const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const root = path.resolve(__dirname, '..');
const cache = new Map();
function load(relative) {
  if (cache.has(relative)) return cache.get(relative);
  const module = { exports: {} };
  const code = ts.transpileModule(fs.readFileSync(path.join(root, relative), 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  new Function('module', 'exports', 'require', code)(module, module.exports, name => {
    if (name === "react-i18next") return require("./test-i18n.cjs");
    if (!name.startsWith('.')) return require(name);
    if (name.endsWith('/i18n') || name === './i18n' || name === '../i18n') return require("./test-i18n.cjs");
    if (name.endsWith('.css')) return {};
    const base = path.join(path.dirname(relative), name);
    return load([base + '.ts', base + '.tsx'].find(file => fs.existsSync(path.join(root, file))));
  });
  cache.set(relative, module.exports);
  return module.exports;
}
const { chatMessagesToBlocks } = load('src/components/chat-timeline/chatMessageMapper.ts');
const { groupTurns } = load('src/components/chat-timeline/groupTurns.ts');
const { completedEditedFiles } = load('src/components/chat-timeline/editedFiles.ts');
const { collectComposerActivity } = load('src/components/composerActivityData.ts');
const write = (id, path, added, removed, status = 'ok') => ({
  call_id: id, name: 'write_file', toolKind: 'file_change', filePath: path,
  status, output: { path, lines_added: added, lines_removed: removed },
});
const assistant = (tools, text = 'Saved') => ({ role: 'assistant', content: text,
  parts: [...tools.map(tool => ({ kind: 'tool', tool })), ...(text ? [{ kind: 'text', text }] : [])] });
const summarize = messages => groupTurns(chatMessagesToBlocks(messages)).at(-1).editedFiles;

test('successful persisted tool receipts restore the summary without terminal edited_files', () => {
  const messages = [{ role: 'user', content: 'write' }, assistant([
    write('a', 'src/a.ts', 3, 1), write('b', 'src/a.ts', 2, 0),
    write('failed', 'bad.ts', 99, 99, 'error'), write('draft', 'draft.ts', 99, 99, 'running'),
  ])];
  const expected = [{ path: 'src/a.ts', lines_added: 5, lines_removed: 1 }];
  assert.deepEqual(summarize(messages), expected);
  assert.deepEqual(summarize(JSON.parse(JSON.stringify(messages))), expected);
  assert.deepEqual(collectComposerActivity(messages).editedFiles, expected);
});

test('timeline file summary waits for a settled backend checkpoint snapshot', () => {
  const checkpoint = {
    available: true, running: false,
    files: [{ path: 'src/final.ts', additions: 4, deletions: 2 }],
  };
  const fallback = [{ path: 'src/tool-receipt.ts', lines_added: 1, lines_removed: 0 }];
  assert.deepEqual(completedEditedFiles(true, checkpoint, fallback), []);
  assert.deepEqual(completedEditedFiles(false, { ...checkpoint, running: true }, fallback), []);
  assert.deepEqual(completedEditedFiles(false, checkpoint, fallback), [
    { path: 'src/final.ts', lines_added: 4, lines_removed: 2, statsAvailable: true },
  ]);
  assert.deepEqual(completedEditedFiles(false, undefined, fallback), fallback);
  assert.deepEqual(completedEditedFiles(false, { ...checkpoint, files: [{
    path: 'src/unknown.ts', additions: null, deletions: null,
  }] }, fallback), [
    { path: 'src/unknown.ts', lines_added: 0, lines_removed: 0, statsAvailable: false },
  ]);
});

test('tool-only, failed and cancelled turns retain confirmed edits without metrics or final text', () => {
  for (const phase of ['working', 'settled']) {
    const messages = [{ role: 'user', content: 'write' }, {
      ...assistant([write('saved', 'a.txt', 1, 0)], ''), turn: { id: 'run', phase, generation: 0 },
    }];
    assert.equal(summarize(messages)[0].path, 'a.txt');
  }
});

test('new turns never inherit changes, terminal totals do not double-count receipts', () => {
  const old = assistant([write('a', 'a.txt', 1, 0)]);
  const files = [{ path: 'a.txt', lines_added: 1, lines_removed: 0 }];
  assert.deepEqual(summarize([{ ...old, editedFiles: files }]), files);
  const next = [old, { role: 'user', content: 'next' }, assistant([], 'No edits')];
  assert.equal(summarize(next)?.length ?? 0, 0);
  assert.deepEqual(collectComposerActivity(next).editedFiles, []);
});

test('footer renders a change-only turn and the existing summary uses filenames', () => {
  const React = require('react');
  const { renderToStaticMarkup } = require('react-dom/server');
  const { TurnFooter } = load('src/components/chat-timeline/TurnFooter.tsx');
  const files = [{ path: 'deep/nested/a.txt', lines_added: 1, lines_removed: 0 }];
  const html = renderToStaticMarkup(React.createElement(TurnFooter, { answer: '', readOnly: true, editedFiles: files }));
  assert.match(html, /已编辑/);
  assert.match(html, /a\.txt/);
});

test('file changes render before the turn statistics', () => {
  const React = require('react');
  const { renderToStaticMarkup } = require('react-dom/server');
  const { TurnFooter } = load('src/components/chat-timeline/TurnFooter.tsx');
  const html = renderToStaticMarkup(React.createElement(TurnFooter, {
    answer: 'Saved', totalMs: 1000,
    editedFiles: [{ path: 'a.txt', lines_added: 1, lines_removed: 0 }],
  }));
  assert.ok(html.indexOf('已编辑') < html.indexOf('总耗时'), 'summary → changed files → statistics');
});

test('one file keeps the same count, actions and directory list as a multi-file summary', () => {
  const React = require('react');
  const { renderToStaticMarkup } = require('react-dom/server');
  const { EditedFilesList } = load('src/components/chat-timeline/EditedFilesList.tsx');
  const html = renderToStaticMarkup(React.createElement(EditedFilesList, {
    files: [{ path: 'src/nested/a.rs', lines_added: 4, lines_removed: 2 }],
    onOpenChanges() {}, onUndoChanges() {},
  }));
  assert.match(html, /已编辑 1 个文件/);
  assert.equal((html.match(/<li>/g) ?? []).length, 1);
  assert.match(html, /src\/nested\//);
  assert.match(html, /撤销/);
  assert.match(html, /查看更改/);
});

test('multi-file summary renders every edited file without a collapsed remainder', () => {
  const React = require('react');
  const { renderToStaticMarkup } = require('react-dom/server');
  const { EditedFilesList } = load('src/components/chat-timeline/EditedFilesList.tsx');
  const files = Array.from({ length: 5 }, (_, i) => ({ path: `src/file-${i}.rs`, lines_added: 1, lines_removed: 0 }));
  const html = renderToStaticMarkup(React.createElement(EditedFilesList, { files, onOpenChanges() {} }));
  assert.equal((html.match(/<li>/g) ?? []).length, 5);
  assert.match(html, /查看更改/);
  assert.match(html, /file-3\.rs|file-4\.rs/);
  assert.match(html, /收起/);
  assert.doesNotMatch(html, /再显示/);
});

test('reads and receipts without counts never fabricate zero-line edits', () => {
  const tools = [write('a', 'a.txt', 1, 0), { ...write('read', 'read.txt', 99, 99), name: 'read_file', toolKind: 'file_read' },
    { ...write('unknown', 'unknown.txt', 1, 0), output: { path: 'unknown.txt' } }];
  assert.deepEqual(summarize([assistant(tools)]), [{ path: 'a.txt', lines_added: 1, lines_removed: 0 }]);
});
