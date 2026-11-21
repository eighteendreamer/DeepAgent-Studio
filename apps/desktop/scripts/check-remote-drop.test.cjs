const assert = require('node:assert/strict');
const { test } = require('node:test');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const root = path.resolve(__dirname, '..');
const sidebar = readFileSync(path.join(root, 'src/components/remote/RemoteSidebar.tsx'), 'utf8');
const workspace = readFileSync(path.join(root, 'src/components/remote/FileWorkspace.tsx'), 'utf8');
const operation = readFileSync(path.join(root, 'src/components/remote/FileOperationDialog.tsx'), 'utf8');

test('remote sidebar no longer owns native drag-drop uploads', () => {
  assert.doesNotMatch(sidebar, /onDragDropEvent|setupDragDrop|data-remote-drop-dir|remoteTransferSubmit/);
  assert.doesNotMatch(sidebar, /getCurrentWebview/);
});

test('file workbench owns transfer actions and directory refresh', () => {
  assert.doesNotMatch(sidebar, /observeRemoteTransfers|sshListDir/);
  assert.match(workspace, /observeRemoteTransfers/);
  assert.match(operation, /remoteTransferSubmit/);
});

test('detection is an opt-in argument to the existing command, not persisted in request DTO', async () => {
  const api = readFileSync(path.join(root, 'src/remoteTransfersApi.ts'), 'utf8');
  const apiAst = ts.createSourceFile('api.ts', api, ts.ScriptTarget.Latest, true);
  const fn = apiAst.statements.find(n => ts.isFunctionDeclaration(n) && n.name?.text === 'remoteTransferSubmit');
  const calls = [];
  const submit = vm.runInNewContext(ts.transpileModule(fn.getText(apiAst).replace(/^export /, '') + '\nremoteTransferSubmit;', {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText, { getInvoke: () => async (cmd, args) => calls.push({ cmd, args }) });
  await submit('host', { direction: 'upload', localPath: 'D:/folder', remotePath: '/folder' }, { detectLocalKind: true });
  assert.equal(calls[0].cmd, 'remote_transfer_submit');
  assert.equal(calls[0].args.detectLocalKind, true);
  assert.equal('detectLocalKind' in calls[0].args.request, false);
  assert.equal(calls[0].args.request.directoryConflict, 'ask');
  await submit('host', { direction: 'download', localPath: 'D:/file', remotePath: '/file' });
  assert.equal(calls[1].args.detectLocalKind ?? false, false);
});
