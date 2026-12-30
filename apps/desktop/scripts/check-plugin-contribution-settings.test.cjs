const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

const { pluginSettingsPages } = loadTypeScript('../src/components/settings/pluginSettingsPages.ts', {
  '../../../src-tauri/host-plugin-registry.json': {
    default: { settingsComponents: {
      'computer-control.settings': {
        pluginId: 'computer-control@builtin', category: 'computer',
      },
    } },
  },
});
const { createPluginTab, pluginMoreMenuPages, pluginAppToToolCard } = loadTypeScript('../src/components/plugins/pluginRegistry.tsx', {
  '../WorkspacePlaceholder': { WorkspacePlaceholder: () => null },
  './toolIconComponents': loadTypeScript('../src/components/plugins/toolIconComponents.ts'),
});
const contribution = {
  kind: 'page',
  id: 'computer_settings',
  title: '电脑操控',
  icon: 'monitor',
  placement: 'settings',
  entry: { kind: 'host_component', binding: 'computer-control.settings' },
};

test('settings pages require an enabled plugin and its trusted host binding owner', () => {
  const plugin = {
    id: 'computer-control@builtin',
    origin: 'builtin',
    enabled: true,
    available: true,
    contributions: [contribution],
  };
  assert.deepEqual(pluginSettingsPages([plugin]), [{
    id: 'plugin:computer-control@builtin:computer_settings',
    title: '电脑操控',
    category: 'computer',
    pluginId: 'computer-control@builtin',
    contributionId: 'computer_settings',
    icon: 'monitor',
  }]);
  assert.deepEqual(pluginSettingsPages([{ ...plugin, enabled: false }]), []);
  assert.deepEqual(pluginSettingsPages([{ ...plugin, origin: 'personal', id: 'attacker@personal' }]), []);
});

test('settings schema pages are provided by the package without a host component binding', () => {
  const plugin = {
    id: 'contract-demo@personal',
    enabled: true,
    available: true,
    contributions: [{
      kind: 'page',
      id: 'preferences',
      title: 'Contract Demo',
      placement: 'settings',
      entry: { kind: 'settings_schema', path: './settings.json' },
    }],
  };
  assert.deepEqual(pluginSettingsPages([plugin]), [{
    id: 'plugin:contract-demo@personal:preferences',
    title: 'Contract Demo',
    category: 'plugin-settings-schema',
    pluginId: 'contract-demo@personal',
    contributionId: 'preferences',
    icon: 'puzzle',
  }]);
  assert.deepEqual(pluginSettingsPages([{ ...plugin, enabled: false }]), []);
});

test('More lists only available, enabled pages declared for that menu', () => {
  const plugin = {
    id: 'contract-demo@personal',
    enabled: true,
    available: true,
    contributions: [
      contribution,
      { ...contribution, id: 'files_right', placement: 'right_sidebar', entry: { kind: 'host_component', binding: 'builtin.files' } },
      { ...contribution, id: 'files_more', title: 'Workspace files', placement: 'more_menu', entry: { kind: 'host_component', binding: 'builtin.files' } },
      { ...contribution, id: 'options_more', title: 'Workspace options', placement: 'more_menu', entry: { kind: 'settings_schema', path: './settings.json' } },
      { ...contribution, id: 'invalid_more', placement: 'more_menu', entry: { kind: 'host_component', binding: 'constructor' } },
    ],
  };
  assert.deepEqual(pluginMoreMenuPages([plugin]).map(({ id, title, kind }) => ({ id, title, kind })), [
    { id: 'plugin:contract-demo@personal:files_more', title: 'Workspace files', kind: 'host_component' },
    { id: 'plugin:contract-demo@personal:options_more', title: 'Workspace options', kind: 'settings_schema' },
  ]);
  const icons = require("lucide-react");
  const menuIcon = (entry, icon) => pluginMoreMenuPages([{ ...plugin, contributions: [
    { ...contribution, placement: 'more_menu', entry, icon },
  ] }])[0].icon;
  const files = { kind: 'host_component', binding: 'builtin.files' };
  assert.equal(menuIcon(files, 'monitor'), icons.Monitor);
  assert.equal(menuIcon(files, 'project-map'), icons.Network);
  assert.equal(menuIcon(files, 'constructor'), icons.FolderOpen);
  assert.equal(menuIcon({ kind: 'settings_schema', path: './settings.json' }, 'unknown'), icons.Puzzle);
  assert.deepEqual(pluginMoreMenuPages([{ ...plugin, enabled: false }, { ...plugin, available: false }]), []);
  assert.equal(pluginSettingsPages([plugin]).length, 0, 'More and right sidebar pages do not appear in settings');
  assert.equal(pluginAppToToolCard({ placement: 'more-menu', component: 'builtin:files' }), null);
  assert.equal(pluginAppToToolCard({ placement: 'right-sidebar', component: 'builtin:files' }).type, 'files');
});

test('built-in tools use stable labels while contributed names and paths stay intact', () => {
  const app = { component: 'builtin:utilities', placement: 'right-sidebar', title: '小工具', description: '实用工具工作区' };
  const builtin = pluginAppToToolCard({ ...app, plugin_id: 'utilities@builtin' });
  assert.equal(builtin.title, 'Utilities');
  assert.equal(builtin.desc, 'Open utility tools');
  const custom = pluginAppToToolCard({ ...app, plugin_id: 'custom@local', title: '我的工作台' });
  assert.equal(custom.title, '我的工作台');
  assert.equal(custom.desc, app.description);
  const context = { t: () => '旧语言', activeProjectPath: '/work/example' };
  assert.equal(createPluginTab('project_map', context).title, 'Project Map');
  assert.equal(createPluginTab('files', context).title, 'example');
  assert.equal(createPluginTab('browser', context, { url: 'https://example.org/path' }).title, 'example.org');
});
