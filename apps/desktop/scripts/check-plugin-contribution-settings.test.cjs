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
