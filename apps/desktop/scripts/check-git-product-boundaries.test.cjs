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

test('new project opens its form directly from the sidebar action', () => {
  const sidebar = read('components/Sidebar.tsx');
  assert.match(sidebar, /onClick=\{\(\) => \{\s*setIsMoreMenuOpen\(false\);\s*onCreateProject\(\);/);
  assert.doesNotMatch(sidebar, /onAddProject:\s*\(\)\s*=>\s*void/);
});

test('Git preference cache is backed by desktop persistence', () => {
  const settings = read('components/git/gitSettings.ts');
  assert.match(settings, /gitPreferencesSave/);
  assert.match(settings, /gitPreferences/);
});

test('Git project actions use compact icon buttons with accessible hover hints', () => {
  const panel = read('components/git/GitProjectsPanel.tsx');
  assert.match(panel, /function GitIconAction\(/);
  assert.match(panel, /<HoverInfo content=\{label\}>\s*<Button/);
  assert.match(panel, /aria-label=\{label\}/);
  assert.equal((panel.match(/<GitIconAction label=/g) ?? []).length, 3);
  assert.doesNotMatch(panel, /git\.projectsPanel\.(commitSelected|commitAndPushSelected|handleIndividually|fetchAll|refresh|commitAndPush|updating|update|pushing|push)\}\s*<\/button>/);
});

test('Git branch compare errors use toast hints, stable scrolling, and native-arrow-free ref inputs', () => {
  const panel = read('components/git/GitProjectsPanel.tsx');
  assert.match(panel, /message\.error\(localizeProjectsBlockedReason\(t, result\.blocked_reason\)\)/);
  assert.match(panel, /overflow-y-scroll bg-gray-50\/60/);
  assert.match(panel, /name="baseRef"\s+value=\{baseRef\}/);
  assert.match(panel, /name="targetRef"\s+value=\{targetRef\}/);
  assert.doesNotMatch(panel, /<datalist|list=\{listId\}/);
  assert.match(panel, /xl:grid-cols-\[minmax\(0,1fr\)_minmax\(0,1fr\)_minmax\(280px,1\.5fr\)\]/);
});

test('branch push and update failures use message toasts without inserting list banners', () => {
  const panel = read('components/git/GitProjectsPanel.tsx');
  const pushStart = panel.indexOf("const pushBranchGroup = async");
  const pushEnd = panel.indexOf("const fetchAll = async", pushStart);
  const updateStart = panel.indexOf("const updateBranchGroup = async", pushEnd);
  const updateEnd = panel.indexOf("const compareRepoRefs = async", updateStart);
  const push = panel.slice(pushStart, pushEnd);
  const update = panel.slice(updateStart, updateEnd);

  assert.notEqual(pushStart, -1);
  assert.notEqual(pushEnd, -1);
  assert.notEqual(updateStart, -1);
  assert.notEqual(updateEnd, -1);
  assert.match(push, /message\.error\(/);
  assert.match(update, /message\.(error|info)\(/);
  assert.equal((push.match(/setOperationError\(/g) ?? []).length, 1);
  assert.equal((update.match(/setOperationError\(/g) ?? []).length, 1);
  assert.match(push, /setOperationError\(null\)/);
  assert.match(update, /setOperationError\(null\)/);
});

test('Git batch commit and push flows open in a centered responsive dialog', () => {
  const panel = read('components/git/GitProjectsPanel.tsx');
  const zh = JSON.parse(require('node:fs').readFileSync(require('node:path').join(__dirname, '../src/locales/zh.json'), 'utf8'));
  const en = JSON.parse(require('node:fs').readFileSync(require('node:path').join(__dirname, '../src/locales/en.json'), 'utf8'));
  assert.match(panel, /<Dialog open onOpenChange=\{open => \{ if \(!open\) setBatchDialog\(null\); \}\}>/);
  assert.match(panel, /<DialogContent[\s\S]*?className="max-h-\[90vh\] max-w-5xl overflow-hidden p-0"/);
  assert.match(panel, /onClick=\{\(\) => void run\(false\)\}/);
  assert.match(panel, /onClick=\{\(\) => void run\(true\)\}/);
  assert.match(panel, /runSingle\(item\.project_path, false\)/);
  assert.match(panel, /runSingle\(item\.project_path, true\)/);
  assert.match(panel, /<DropdownMenuTrigger asChild>[\s\S]*aria-label=\{t\("git\.projectsPanel\.branchActions"\)\}/);
  assert.match(panel, /<DropdownMenuItem onSelect=\{\(\) => openBatchDialog\(branch\.rows\)\}>/);
  assert.match(panel, /<DropdownMenuItem onSelect=\{\(\) => void updateBranchGroup\(branch\)\}>/);
  assert.match(panel, /<DropdownMenuItem onSelect=\{\(\) => void pushBranchGroup\(branch\)\}>/);
  assert.equal(zh.git.projectsPanel.manageCommits, '提交变更');
  assert.equal(en.git.projectsPanel.manageCommits, 'Commit changes');
  assert.equal(zh.git.projectsPanel.branchActions, '分支操作');
  assert.equal(en.git.projectsPanel.branchActions, 'Branch actions');
  assert.match(panel, /max-h-\[50vh\] overflow-y-auto lg:max-h-\[calc\(90vh-120px\)\]/);
});
