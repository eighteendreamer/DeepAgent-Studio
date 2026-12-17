const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');
const read = name => fs.readFileSync(path.join(__dirname, '..', name), 'utf8');

test('database and operations routes connect the existing navigation and history', () => {
  const rail = read('src/components/AppNavigationRail.tsx');
  const app = read('src/App.tsx');
  for (const id of ['database', 'operations']) {
    assert.match(rail, new RegExp(`id: "${id}"`));
    assert.match(app, new RegExp(`navigateFromRail\\("${id}"\\)`));
    assert.match(app, new RegExp(`data-surface="${id}"`));
  }
  const sidebarCondition = app.match(/\{(view !== "settings"[^\n]+) && \(\s*<div[^>]*>\s*<Sidebar/)[1];
  const customizeView = app.match(/const customizeView = ([^;]+);/)[1];
  const showProjectSidebar = new Function('view', `const customizeView = ${customizeView}; return ${sidebarCondition}`);
  for (const view of ['database', 'operations', 'settings', 'remote', 'plugins', 'skills']) assert.equal(showProjectSidebar(view), false);
  for (const view of ['start', 'chat']) assert.equal(showProjectSidebar(view), true);
});

test('utilities is a first-party host app exposed through the enabled-plugin projection', () => {
  const root = 'src-tauri/resources/plugins/utilities/';
  const manifest = JSON.parse(read(root + '.codex-plugin/plugin.json'));
  assert.equal(manifest.interface.displayName, '小工具');
  assert.deepEqual(
    manifest.extensions['com.deepagent.studio'].contributions.find(item => item.kind === 'page'),
    {
      kind: 'page', id: 'utilities', title: '小工具', description: '实用工具工作区',
      placement: 'right_sidebar', entry: {kind: 'host_component', binding: 'builtin.utilities'},
      icon: 'utilities', category: 'Productivity',
    },
  );
  assert.ok(JSON.parse(read('src-tauri/bundled-plugins.json')).firstParty.includes('utilities'));
  assert.ok(JSON.parse(read('src-tauri/host-plugin-registry.json')).builtinComponents.includes('utilities'));
  assert.match(read('src/components/plugins/pluginRegistry.tsx'), /type: "utilities"/);
});

test('microphone permission recovery distinguishes access denial from device failures', () => {
  const { recordingFailure } = loadTypeScript('../src/components/plugins/recordingFailure.ts');
  assert.equal(recordingFailure('build input stream: 拒绝访问。(0x80070005)').permissionDenied, true);
  assert.match(recordingFailure('build input stream: 拒绝访问。(0x80070005)').message, /麦克风/);
  assert.equal(recordingFailure('device disconnected').permissionDenied, false);
  assert.equal(recordingFailure('device disconnected').message, 'device disconnected');
  assert.equal(recordingFailure('export file: permission denied (0x80070005)').permissionDenied, false);
});

test('the microphone settings opener grants only the exact recovery URI', () => {
  const cap = JSON.parse(read('src-tauri/capabilities/default.json'));
  const permission = cap.permissions.find(item => item.identifier === 'opener:allow-open-url');
  assert.deepEqual(permission.allow, [{ url: 'ms-settings:privacy-microphone' }]);
});
