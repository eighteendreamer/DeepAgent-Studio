const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

const { pluginSettingsPages } = loadTypeScript('../src/components/settings/pluginSettingsPages.ts');
const contribution = {
  kind: 'page',
  id: 'computer_settings',
  title: '电脑操控',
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
  }]);
  assert.deepEqual(pluginSettingsPages([{ ...plugin, enabled: false }]), []);
  assert.deepEqual(pluginSettingsPages([{ ...plugin, origin: 'personal', id: 'attacker@personal' }]), []);
});
