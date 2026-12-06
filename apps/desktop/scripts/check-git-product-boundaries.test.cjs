const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const read = file => fs.readFileSync(path.join(__dirname, '../src', file), 'utf8');

test('settings contain preferences; repository delivery belongs to the Git workbench', () => {
  assert.doesNotMatch(read('components/SettingsSidebar.tsx'), /id: "worktree"/);
  assert.doesNotMatch(read('components/settings/settingsCategories.ts'), /WorktreeSettings/);
  assert.doesNotMatch(read('components/settings/GitSettings.tsx'), /GitRepositorySettings|GitIntegration|gitIntegration/);
  assert.match(read('components/git/GitWorkbench.tsx'), /GitIntegrationPanel/);
  assert.match(read('components/settings/GitSettings.tsx'), /GitIdentitySettings/);
});

test('new project and open folder use separate actions', () => {
  const sidebar = read('components/Sidebar.tsx');
  assert.match(sidebar, /onSelect=\{\(\) => onCreateProject\(\)\}/);
  assert.match(sidebar, /onSelect=\{\(\) => onAddProject\(\)\}/);
});

test('Git preference cache is backed by desktop persistence', () => {
  const settings = read('components/git/gitSettings.ts');
  assert.match(settings, /gitPreferencesSave/);
  assert.match(settings, /gitPreferences/);
});
