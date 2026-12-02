const assert = require('node:assert/strict');
const { test } = require('node:test');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const React = require('react');
const { renderToStaticMarkup } = require('react-dom/server');
const file = path.join(__dirname, '../src/components/remote/RemoteView.tsx');
const ast = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);

function production(name, context) {
  let found;
  function visit(node) { if ((ts.isFunctionDeclaration(node) || ts.isVariableDeclaration(node)) && node.name?.getText(ast) === name) found = node; ts.forEachChild(node, visit); }
  visit(ast); assert.ok(found, name);
  let source = found.getText(ast).replace(/^export\s+/, '');
  if (ts.isVariableDeclaration(found)) source = `const ${source};`;
  return vm.runInNewContext(ts.transpileModule(`${source}\n${name};`, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.React } }).outputText, context);
}

test('inactive terminal tabs stay mounted when a file preview is selected', () => {
  for (const active of ['terminal-1', 'terminal-2', '/fixture.txt']) {
    let index = 0;
    const states = [null, undefined, undefined, [{ id: '/fixture.txt', connectionId: 'fixture', path: '/fixture.txt', name: 'fixture.txt' }], active, { '/fixture.txt': { status: 'loaded', kind: 'text', content: 'fixture text', truncated: false } }, true];
    const pass = ({ children }) => React.createElement('div', null, children);
    const context = {
      React, useState: () => [states[index++], () => {}], useRef: () => ({ current: 1 }), useEffect() {}, useTranslation: () => ({ t: key => key }),
      HoverInfo: pass, ContextMenu: pass, ContextMenuTrigger: pass, ContextMenuContent: pass, ContextMenuItem: pass,
      Button: pass, TerminalWorkspace: ({ connectionId, active }) => React.createElement('output', { 'data-connection': connectionId, 'data-active': active }, 'terminal fixture'),
      FileWorkspace: () => null, FileOperationDialog: () => null, ExternalEditorPanel: () => null,
      ResizablePanels: ({ children }) => React.createElement('section', { 'data-remote-split': true }, children),
      ResizablePanel: ({ children, id }) => React.createElement('section', { 'data-pane': id }, children),
      RemoteChatPanel: () => React.createElement('aside', { 'data-remote-chat': true }),
      SyntaxHighlightedCode: () => null, PreviewBody: () => null, languageForFile: () => 'text',
      RemoteEmptyState: () => null,
    };
    for (const name of ['Server', 'Terminal', 'Plus', 'X', 'FileText', 'Loader2', 'PanelRightOpen']) context[name] = () => null;
    const View = production('RemoteView', context);
    const html = renderToStaticMarkup(React.createElement(View, { connection: { id: 'fixture', status: 'connected' } }));
    assert.equal((html.match(/data-connection="fixture"/g) ?? []).length, 1);
    assert.equal((html.match(/data-active="true"/g) ?? []).length, active.startsWith('terminal-') ? 1 : 0);
    assert.doesNotMatch(html, /data-forwarding/);
    assert.match(html, /data-remote-split/);
    assert.match(html, /data-pane="remote-workspace"[\s\S]*data-pane="remote-assistant"/);
    assert.equal((html.match(/data-remote-chat/g) ?? []).length, 1);
  }
});

test('opening a directory terminal produces an explicit endpoint and unique intent without state-updater side effects', () => {
  const intents=[], selected=[];
  const add = production('addTerminalTab', { connectionId:'fixture', crypto:require('node:crypto').webcrypto, setTerminalIntent:value=>intents.push(value), setActiveKey:key=>selected.push(key) });
  add(); add({kind:'local'},'D:/work');
  assert.equal(intents[0].endpoint.connectionId,'fixture'); assert.equal(intents[1].endpoint.kind,'local');
  assert.equal(intents[1].cwd,'D:/work'); assert.notEqual(intents[0].token,intents[1].token);
  assert.deepEqual(selected,['terminal-1','terminal-1']);
});
