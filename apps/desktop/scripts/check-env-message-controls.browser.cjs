// Real Arc tabs, user bubbles and titlebar actions; only external transport is stubbed.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/arc-env-message');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body style="margin:0"><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css';
    import '/src/icons';
    import i18n from '/src/i18n';
    import { ThemeProvider, useThemeContext } from '/src/theme/ThemeProvider';
    import { EnvSettings } from '/src/components/settings/EnvSettings';
    import { UserMessageBubble, UserMessageReadOnlyBubble } from '/src/components/chat-timeline/MessageBubble';
    import { GitHubStarBadge } from '/src/components/GitHubStarBadge';
    i18n.changeLanguage('zh');
    window.__opened = []; window.__resends = [];
    const block = (id, text) => ({ kind: 'user', id, text, attachments: [], selectedSkills: [], mentions: [], source: { id, role: 'user', content: text } });
    // Keep this fixture taller than 4000px at the desktop bubble line height of 20px.
    const long = block('long', Array.from({ length: 220 }, (_, index) => '第 ' + (index + 1) + ' 行：完整保留用户发出的原文。').join('\\n'));
    const short = block('short', '一条短消息');
    const token = block('token', 'x'.repeat(1600));
    function Fixture() {
      const [pane, setPane] = useState('env');
      const [projects, setProjects] = useState([{ name: 'Alpha', path: '/work/Alpha' }, { name: 'Beta', path: '/work/Beta' }]);
      const theme = useThemeContext();
      window.__setPane = setPane;
      window.__setTheme = mode => theme.setMode(mode);
      window.__setWallpaper = enabled => {
        const canvas = document.createElement('canvas'); canvas.width = 800; canvas.height = 800;
        const context = canvas.getContext('2d');
        const gradient = context.createLinearGradient(0, 0, 800, 800);
        gradient.addColorStop(0, '#80a8d8'); gradient.addColorStop(1, '#d1a8cf');
        context.fillStyle = gradient; context.fillRect(0, 0, 800, 800);
        theme.updatePreferences({ backgroundImage: enabled ? { dataUrl: canvas.toDataURL('image/png'), name: 'fixture.png' } : null, backgroundStrength: 75 });
      };
      return <div style={{ height: '100vh', display: 'flex', flexDirection: 'column', color: 'var(--theme-fg)' }}>
        <header className="app-titlebar" style={{ height: 40, flexShrink: 0, paddingLeft: 24 }}><GitHubStarBadge /></header>
        <main data-fixture-scroll style={{ overflow: 'auto', flex: 1, padding: 24 }}>
          {pane === 'env' ? <div className="settings-section" style={{ height: '100%', maxWidth: 810 }}>
            <EnvSettings projects={projects} onAddProject={async path => setProjects(prev => [...prev, { name: 'dist', path }])} />
          </div>
            : <div data-fixture-messages style={{ maxWidth: 840, margin: '0 auto', display: 'grid', gap: 24 }}>
              <div data-fixture-message="long"><UserMessageBubble block={long} busy={false} onResend={(...args) => window.__resends.push(args)} /></div>
              <div data-fixture-message="short"><UserMessageBubble block={short} busy={false} onResend={() => {}} /></div>
              <div data-fixture-message="token"><UserMessageBubble block={token} busy={false} onResend={() => {}} /></div>
              <div data-fixture-message="readonly"><UserMessageReadOnlyBubble block={long} /></div>
            </div>}
        </main>
      </div>;
    }
    createRoot(document.getElementById('root')!).render(<ThemeProvider><Fixture /></ThemeProvider>);
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, cacheDir: path.join(root, 'node_modules/.vite-env-message'),
    optimizeDeps: { entries: [path.join(output, 'index.html')], include: ['react-markdown', 'remark-gfm', 'radix-ui'] },
    plugins: [react(), { name: 'env-message-transport', enforce: 'pre', load(id) {
      if (id.replaceAll('\\', '/') === path.join(root, 'src/api.ts').replaceAll('\\', '/')) return `
        export * from "/src/api.ts?base";
        export async function setWindowTranslucent() {}
        export async function openExternalUrl(url) { window.__opened.push(url); }
        const environments = new Map();
        export async function pickProjectFolder(title) {
          window.__pickerTitle = title;
          if (window.__holdPicker) return new Promise(resolve => { window.__finishPicker = resolve; });
          return '/work/dist';
        }
        export async function projectTrustStatus() { return { trusted: false }; }
        export async function setProjectTrust(path, trusted) {
          window.__trust = { path, trusted: trusted && !window.__denyTrust };
          return window.__trust;
        }
        export async function listProjectEnvironments() {
          return [...environments].map(([path, env]) => ({path, name: env.value.name, owner:'example'}));
        }
        export async function getProjectEnvironment(path) {
          return environments.get(path) ?? { revision: 0, value: null, legacy: false };
        }
        export async function saveProjectEnvironment(path, revision, value) {
          const snapshot = { revision: revision + 1, value, legacy: false };
          environments.set(path, snapshot);
          return snapshot;
        }
      `;
    } }], server: { host: '127.0.0.1', port: Number(process.env.ENV_MESSAGE_TEST_PORT || 0), watch: null, hmr: false } });
  let browser, page, requests = 0;
  const errors = [], results = [];
  try {
    await server.listen();
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    page = await browser.newPage({ viewport: { width: 1000, height: 960 } });
    page.on('pageerror', error => errors.push(error.message));
    await page.route('**/repos/eighteendreamer/DeepAgent-Studio', route => route.fulfill({ json: { stargazers_count: ++requests + 8 } }));
    await page.goto(server.resolvedUrls.local[0] + 'target/arc-env-message/index.html', { waitUntil: 'domcontentloaded', timeout: 120000 });
    await page.getByRole('button', { name: '打开 GitHub 代码仓库' }).waitFor({ timeout: 60000 });
    assert.equal(requests, 1);
    await page.getByRole('button', { name: '打开 GitHub 代码仓库' }).click();
    assert.deepEqual(await page.evaluate(() => window.__opened), ['https://github.com/eighteendreamer/DeepAgent-Studio']);
    assert.equal(requests, 1, 'repository action does not refresh');
    await page.getByRole('button', { name: /GitHub Star 9/ }).click();
    await page.getByRole('button', { name: /GitHub Star 10/ }).waitFor();
    assert.equal(requests, 2);
    assert.equal(await page.evaluate(() => window.__opened.length), 1, 'refresh does not open a URL');
    results.push('separate repository navigation and Star refresh');

    const button = name => page.getByRole('button', { name, exact: true });
    async function checkVariableRow(variable) {
      const code = page.getByText(variable, { exact: true });
      await code.hover();
      const row = page.getByRole('menuitem').filter({ has: code });
      await row.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)));
      assert.equal(await row.evaluate(el => getComputedStyle(el).backgroundColor), 'rgba(0, 0, 0, 0)');
    }
    await page.evaluate(() => { window.__holdPicker = true; });
    await button('添加项目').click();
    assert.equal(await page.evaluate(() => window.__pickerTitle), '选择项目文件夹');
    assert.ok(await button('添加项目').isDisabled());
    assert.equal(await page.getByRole('dialog').count(), 0);
    await page.evaluate(() => { window.__holdPicker = false; window.__finishPicker(null); });
    await page.waitForFunction(() => !document.querySelector('button[aria-busy="true"]'));
    assert.equal(await page.getByRole('dialog').count(), 0);
    assert.equal(await page.getByRole('listitem').count(), 2);
    assert.equal(await page.evaluate(() => window.__trust), undefined);
    await button('添加项目').click();
    await page.getByRole('dialog').getByText('/work/dist').waitFor();
    assert.equal(await page.getByRole('listitem').count(), 2);
    assert.equal(await page.evaluate(() => window.__trust), undefined);
    await page.screenshot({ path: path.join(output, 'trust.png') });
    await button('取消').click();
    assert.equal(await page.evaluate(() => window.__trust), undefined);
    assert.equal(await page.getByRole('listitem').count(), 2);
    await button('添加项目').click();
    await page.evaluate(() => { window.__denyTrust = true; });
    await button('信任文件夹').click();
    await page.getByRole('dialog').getByRole('alert').waitFor({ timeout: 3000 });
    assert.equal(await page.getByRole('listitem').count(), 2);
    await page.evaluate(() => { window.__denyTrust = false; });
    await button('信任文件夹').click();
    await page.getByRole('listitem').first().getByText('dist', {exact:true}).waitFor();
    assert.deepEqual(await page.evaluate(() => window.__trust), {path:'/work/dist',trusted:true});
    await button('将环境添加到“dist”').click();
    assert.equal(await page.locator('#environment-name').inputValue(), 'dist');
    await page.locator('#environment-name').fill('本地开发');
    await button('保存').click();
    await page.getByText('已保存本地环境').waitFor();
    await page.getByRole('heading', { name: '本地开发' }).waitFor();
    assert.equal(await page.getByText('未配置脚本').count(), 2);
    await page.screenshot({ path: path.join(output, 'detail.png') });
    await button('变量').click();
    await checkVariableRow('CODEX_SOURCE_TREE_PATH');
    await page.getByRole('menu').screenshot({ path: path.join(output, 'variables.png') });
    await page.keyboard.press('Escape');
    await button('环境').click();
    const project = page.getByRole('listitem').first();
    await project.getByText('example', { exact: true }).waitFor();
    await project.getByText('dist', { exact: true }).waitFor();
    await project.getByText('本地开发', { exact: true }).waitFor();
    await project.getByText('environment.toml').click();
    await page.getByRole('heading', { name: '本地开发' }).waitFor();
    await button('编辑').waitFor();
    await button('环境').click();
    results.push('trust cancellation, failed grant and retry, newest project first, independent project and environment names, saved child navigation');
    await page.getByText('Alpha', { exact: true }).click();
    await page.getByRole('button', { name: '创建本地环境' }).click();
    const setup = page.locator('[data-env-script="setup"]'), cleanup = page.locator('[data-env-script="cleanup"]');
    await setup.getByRole('tab', { name: '默认', exact: true }).waitFor();
    assert.equal(await setup.getByRole('textbox').inputValue(), '');
    await setup.getByRole('textbox').fill('echo setup');
    await setup.getByRole('tab', { name: 'Windows', exact: true }).click();
    const windows = setup.getByRole('textbox', { name: '设置脚本 · Windows', exact: true });
    await windows.fill('Write-Output "Windows setup"');
    await setup.getByRole('tab', { name: '默认', exact: true }).click();
    assert.equal(await setup.getByRole('textbox', { name: '设置脚本 · 默认', exact: true }).inputValue(), 'echo setup');
    await setup.getByRole('tab', { name: 'Windows', exact: true }).click();
    assert.equal(await windows.inputValue(), 'Write-Output "Windows setup"');
    assert.equal(await cleanup.getByRole('textbox').inputValue(), '');
    await cleanup.getByRole('tab', { name: '默认', exact: true }).focus();
    await page.keyboard.press('ArrowRight');
    await page.waitForFunction(() => document.querySelector('[data-env-script="cleanup"] [role="tab"][data-value="macos"]').getAttribute('aria-selected') === 'true');
    await cleanup.getByRole('textbox', { name: '清理脚本 · macOS', exact: true }).fill('echo cleanup');
    assert.equal(await setup.getByRole('tab', { name: 'Windows', exact: true }).getAttribute('aria-selected'), 'true');
    await page.waitForTimeout(400);
    await page.screenshot({ path: path.join(output, 'environment-light.png') });
    await page.evaluate(() => { window.__setTheme('dark'); window.__setWallpaper(true); });
    await page.waitForTimeout(400);
    await page.screenshot({ path: path.join(output, 'environment-wallpaper-dark.png') });
    results.push('independent Arc tab editors retain per-platform drafts and support keyboard navigation');

    await button('变量').click();
    await page.getByText('CODEX_SOURCE_TREE_PATH', { exact: true }).waitFor();
    await page.waitForFunction(() => {
      const menu = document.querySelector('[role="menu"]');
      const trigger = document.querySelector('[data-env-script] button[aria-expanded="true"]');
      return menu && trigger && menu.getBoundingClientRect().top >= trigger.getBoundingClientRect().bottom;
    });
    await checkVariableRow('CODEX_WORKTREE_PATH');
    await page.evaluate(() => {
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.__copied = text; } } });
    });
    await page.getByText('CODEX_WORKTREE_PATH', { exact: true }).click();
    assert.equal(await page.evaluate(() => window.__copied), 'CODEX_WORKTREE_PATH');
    await button('添加操作').click();
    await page.locator('input[id^="env-action-"]').fill('Preview');
    await page.getByRole('textbox', { name: '操作脚本' }).fill('npm run dev');
    await button('操作图标').click();
    await page.getByRole('menuitemradio', { name: '运行' }).click();
    const linux = page.getByRole('tablist', { name: '平台' }).getByRole('tab', { name: 'Linux' });
    await linux.click();
    await page.setViewportSize({ width: 420, height: 780 });
    await button('保存').scrollIntoViewIfNeeded();
    await page.waitForTimeout(300);
    assert.ok(await page.locator('.settings-section').evaluate(section =>
      [section, section.querySelector('form').parentElement.parentElement].every(el => el.scrollWidth <= el.clientWidth + 1)));
    await page.screenshot({ path: path.join(output, 'environment-action-narrow.png') });
    await page.setViewportSize({ width: 1000, height: 960 });
    await button('保存').click();
    await page.getByText('npm run dev', {exact:true}).waitFor();
    await page.getByText('echo cleanup', {exact:true}).waitFor();
    await button('编辑').click();
    assert.equal(await linux.getAttribute('aria-selected'), 'true');
    await button('操作图标').click();
    assert.equal(await page.getByRole('menuitemradio', { name: '运行' }).getAttribute('aria-checked'), 'true');
    await page.keyboard.press('Escape');
    await button('删除操作').click();
    assert.equal(await button('操作图标').count(), 0);
    await button('保存').click();
    await button('编辑').waitFor();
    await button('环境').click();
    await button('将环境添加到“Beta”').click();
    await setup.getByRole('textbox').waitFor();
    assert.equal(await setup.getByRole('textbox').inputValue(), '');
    assert.equal(await button('操作图标').count(), 0);
    await button('保存').click();
    await button('编辑').waitFor();
    results.push('variables, action icon and platform selection, save/reopen and project isolation');

    await page.evaluate(() => { window.__setPane('messages'); window.__setTheme('light'); window.__setWallpaper(false); });
    const long = page.locator('[data-fixture-message="long"]');
    const short = page.locator('[data-fixture-message="short"]');
    const toggle = long.getByRole('button', { name: '展开全文', exact: true });
    await toggle.waitFor();
    assert.equal(await short.getByRole('button', { name: '展开全文', exact: true }).count(), 0, 'short messages need no toggle');
    async function settledBubble() {
      await page.waitForFunction(() => {
        const row = document.querySelector('[data-fixture-message="long"]');
        const bubble = row.querySelector('[data-user-message-id]'), shell = row.querySelector('[data-message-edit-shell]'), slot = row.querySelector('[data-user-message-layout]');
        const actions = row.querySelector('[data-user-message-actions]');
        return Math.abs(shell.getBoundingClientRect().height - bubble.offsetHeight) < 1 &&
          Math.abs(slot.getBoundingClientRect().height - bubble.offsetHeight - actions.offsetHeight - 3) < 1;
      });
    }
    await settledBubble();
    const collapsed = await long.locator('[data-user-message-id]').boundingBox();
    assert.ok(collapsed.height < 320, 'long messages initially show about ten text lines');
    await page.screenshot({ path: path.join(output, 'messages-collapsed.png') });
    await toggle.click();
    const collapse = long.getByRole('button', { name: '收起', exact: true });
    await page.waitForFunction(() => {
      const content = document.getElementById(document.querySelector('[data-fixture-message="long"] button[aria-controls]').getAttribute('aria-controls'));
      return content.clientHeight > 4000 && content.scrollHeight - content.clientHeight < 2;
    });
    await settledBubble();
    const expanded = await long.locator('[data-user-message-id]').boundingBox();
    assert.ok(expanded.height > 4000, 'expanded text has no fixed height ceiling');
    assert.ok((await long.innerText()).includes('第 220 行'));
    assert.ok((await short.boundingBox()).y >= expanded.y + expanded.height, 'following message stays below the full expanded bubble');
    await long.getByRole('button', { name: '编辑消息', exact: true }).click();
    const editor = long.getByRole('textbox', { name: '编辑消息' });
    await editor.waitFor();
    assert.ok((await editor.inputValue()).includes('第 220 行'), 'editing still receives the full original text');
    await long.getByRole('button', { name: '取消', exact: true }).click();
    await collapse.waitFor();
    await page.waitForTimeout(700);
    await collapse.click();
    await toggle.waitFor();
    await page.waitForTimeout(500);
    await settledBubble();
    assert.ok((await long.locator('[data-user-message-id]').boundingBox()).height < 320);
    results.push('long user messages expand beyond 4000px, collapse, and preserve full-text editing and timeline geometry');

    await page.setViewportSize({ width: 420, height: 780 });
    await page.waitForTimeout(400);
    assert.ok(await page.locator('[data-fixture-scroll]').evaluate(node => node.scrollWidth <= node.clientWidth + 1), 'unbroken text wraps in narrow message bubbles');
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await toggle.click();
    await settledBubble();
    await collapse.click();
    await toggle.waitFor();
    const readOnly = page.locator('[data-fixture-message="readonly"]');
    await readOnly.getByRole('button', { name: '展开全文', exact: true }).click();
    assert.equal(await readOnly.getByRole('button', { name: '收起', exact: true }).getAttribute('aria-expanded'), 'true');
    assert.ok((await readOnly.innerText()).includes('第 220 行'));
    await readOnly.getByRole('button', { name: '收起', exact: true }).click();
    await long.scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(output, 'messages-narrow.png') });
    results.push('narrow layouts, reduced motion and read-only user messages');
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(output, 'results.json'), JSON.stringify({ results, errors }, null, 2));
    console.log('PASS: ' + JSON.stringify(results) + '\nEvidence: ' + output);
  } catch (error) {
    if (page) { await page.screenshot({ path: path.join(output, 'failure.png') }); fs.writeFileSync(path.join(output, 'failure.html'), await page.content()); }
    console.error({ results, errors }); throw error;
  } finally { await browser?.close(); await server.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
