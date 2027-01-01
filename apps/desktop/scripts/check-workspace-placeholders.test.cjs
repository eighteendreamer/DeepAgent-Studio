const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');
const read = name => fs.readFileSync(path.join(__dirname, '..', name), 'utf8');

test('catalog and launcher preserve built-ins and same-name local plugins', async t => {
  const previous = global.window;
  global.window = { __TAURI_INTERNALS__: {} };
  t.after(() => { global.window = previous; });
  const ids = ['meeting-recorder@builtin', 'subagent-manager@builtin', 'utilities@builtin',
    'utilities@local', 'side-chat@builtin', 'files@builtin'];
  const api = loadTypeScript('../src/api.ts', {
    './queryDispatcher': { invoke: async command => ids.map(id =>
      command === 'list_plugins' ? { id, enabled: true } : { plugin_id: id }) },
  });
  assert.deepEqual((await api.listPlugins()).map(p => p.id), ids);
  assert.deepEqual((await api.listPluginApps()).map(a => a.plugin_id), ids);
});

test('workbench shortcuts, Skydive and standalone windows remain available in production', () => {
  const { SHORTCUT_DEFINITIONS } = loadTypeScript('../src/keyboardShortcutDefaults.ts');
  for (const [id, key] of [['openRecording', 'm'], ['openUtilities', 'u'], ['openCanvas', 'w']]) {
    assert.ok(SHORTCUT_DEFINITIONS.find(item => item.id === id)?.keys.includes('mod+alt+' + key));
  }
  assert.match(read('src/App.tsx'), /onOpenSkydive=\{\(\) => setSkydiveOpen\(true\)\}/);
  const main = read('src/main.tsx');
  assert.doesNotMatch(main, /import\.meta\.env\.PROD\) return <MainApp/);
  assert.match(main, /windowKind === "canvas"/);
  assert.match(main, /windowKind === "mobile-debug"/);
});

test('operations and database open their dedicated workspaces', () => {
  const rail = read('src/components/AppNavigationRail.tsx');
  const app = read('src/App.tsx');
  for (const [locale, title] of [['zh', '运维面板'], ['en', 'Operations Panel']]) {
    const { sidebar } = JSON.parse(read(`src/locales/${locale}.json`));
    assert.equal(sidebar.remote, title);
    assert.equal(sidebar.operations, undefined);
  }
  assert.doesNotMatch(rail + app, /onOpenOperations|"operations"/);
  assert.match(app, /<RemoteView key=\{remoteConnection.id\}/);
  assert.match(app, /<DatabaseView sidebar=\{databaseSlot\}/);
  assert.doesNotMatch(app, /<WorkspacePlaceholder/);
  for (const id of ['database', 'remote']) {
    assert.match(rail, new RegExp(`id: "${id}"`));
    assert.match(app, new RegExp(`navigateFromRail\\("${id}"\\)`));
    assert.match(app, new RegExp(`data-surface="${id}"`));
  }
  const sidebarCondition = app.match(/\{(view !== "settings"[^\n]+) && \(\s*<div[^>]*>\s*<Sidebar/)[1];
  const customizeView = app.match(/const customizeView = ([^;]+);/)[1];
  const showProjectSidebar = new Function('view', `const customizeView = ${customizeView}; return ${sidebarCondition}`);
  for (const view of ['database', 'settings', 'remote', 'plugins', 'skills']) assert.equal(showProjectSidebar(view), false);
  for (const view of ['start', 'chat']) assert.equal(showProjectSidebar(view), true);
});

test('the overflow navigation does not expose the standalone canvas route', () => {
  const rail = read('src/components/AppNavigationRail.tsx');
  assert.doesNotMatch(rail, /id: "canvas"|onOpenCanvas|Shapes/);
  assert.doesNotMatch(read('src/locales/zh.json'), /"sidebar"[\s\S]*?"canvas": "无限画布"/);
  assert.doesNotMatch(read('src/locales/en.json'), /"sidebar"[\s\S]*?"canvas": "Infinite Canvas"/);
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
  const { recordingFailure: describeFailure } = loadTypeScript('../src/components/plugins/recordingFailure.ts');
  const recordingFailure = error => describeFailure(error, require('../src/locales/zh.json').plugins.recording.permission);
  const denied = 'stream play: Access denied';
  const ka = require('../src/locales/ka.json').plugins.recording.permission;
  assert.equal(describeFailure(denied, ka).message, ka);
  assert.equal(describeFailure(denied, ka).detail, denied);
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
