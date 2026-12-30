const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

// Exercise the actual settings page and updater. Only the desktop IPC boundary
// and clipboard are simulated, so no external page opens or update is installed.
test('About settings, update lifecycle and team actions', async t => {
  const root = path.resolve(__dirname, '..');
  const dir = path.join(root, 'target/about-settings');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'index.html'),
    '<!doctype html><meta charset="utf-8"><div id="root"></div><script type="module" src="./main.tsx"></script>');
  fs.writeFileSync(path.join(dir, 'main.tsx'), `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
    import '/src/styles.css';
    import '/src/components/settings/SettingsSurface.css';
    import i18n from '/src/i18n';
    import { ThemeProvider } from '/src/theme/ThemeProvider';
    import { AboutSettings } from '/src/components/settings/AboutSettings';
    mockWindows('main');
    window.urls = [];
    window.updates = [];
    mockIPC((command, args) => {
      if (command === 'plugin:app|version') return '1.2.3';
      if (command === 'plugin:opener|open_url') window.urls.push(args.url);
      if (command.startsWith('plugin:updater|')) window.updates.push(command.split('|')[1]);
      if (command === 'plugin:updater|check') return { rid: 7, currentVersion: '1.2.3', version: '1.2.4' };
      if (command === 'plugin:updater|download') return 8;
    }, { shouldMockEvents: true });
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => {
      if (window.delayCopy) await new Promise(resolve => { window.finishCopy = resolve; });
      if (!window.allowCopy) throw Error('denied');
      window.copied = text === document.activeElement.querySelector('span:nth-child(2)').lastChild.textContent;
      window.numeric = /^\\d+$/.test(text);
      window.email = text.includes('@');
    } } });
    i18n.changeLanguage('zh').then(() => createRoot(document.getElementById('root')).render(
      <ThemeProvider><div className="settings-section" data-settings-category="about" style={{maxWidth:840}}>
        <AboutSettings />
      </div></ThemeProvider>
    ));
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({
    root, configFile: false, plugins: [react()], cacheDir: path.join(root, 'node_modules/.vite-about-settings'),
    optimizeDeps: {
      entries: [path.join(dir, 'index.html')],
      include: ['@tauri-apps/plugin-opener', '@base-ui/react/preview-card'],
    },
    server: { host: '127.0.0.1', port: 0, watch: null, hmr: false },
  });
  t.after(() => server.close());
  await server.listen();
  const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
    .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
  const browser = await chromium.launch({ executablePath });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 840, height: 850 }, reducedMotion: 'reduce' });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(server.resolvedUrls.local[0] + 'target/about-settings/index.html');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  await page.getByText('v1.2.3').waitFor();
  await button('检查更新').click();
  await page.getByText('可更新到 1.2.4').waitFor();
  assert.deepEqual(await page.evaluate(() => window.updates), ['check']);
  await button('下载更新').click();
  await page.getByText(/更新已下载/).waitFor();
  assert.deepEqual(await page.evaluate(() => window.updates), ['check', 'download']);

  const links = page.getByRole('link');
  assert.equal(await page.locator('.about-acknowledgement').count(), 22);
  assert.equal(await links.count(), 30);
  for (const link of await links.all()) await link.click();
  await page.waitForFunction(() => window.urls.length === 30);
  const opened = await page.evaluate(() => window.urls.slice().sort());
  assert.deepEqual(opened, await links.evaluateAll(els => els.map(el => el.href).sort()));
  assert.equal(new Set(opened).size, 30);
  assert.equal(await page.locator('.about-stack li').count(), 8);
  const dialog = page.getByRole('dialog');
  await page.setViewportSize({ width: 375, height: 850 });
  for (const [index, label] of ['邮箱', '微信', 'QQ'].entries()) {
    const trigger = button(label);
    await trigger.hover();
    assert.equal(await trigger.evaluate(el => getComputedStyle(el).backgroundColor), 'rgba(0, 0, 0, 0)');
    await trigger.click();
    const rows = dialog.locator('.contact-copy-field');
    assert.equal(await rows.count(), 3);
    assert.ok(await rows.nth(index).evaluate(el => el === document.activeElement));
    if (index === 0) {
      const geometry = () => rows.evaluateAll(([row, next]) => [
        row.offsetHeight, getComputedStyle(row, '::after').height,
        next.offsetTop - row.offsetTop, getComputedStyle(next, '::before').height,
      ]);
      const expected = [64, '56px', 64, '1px'];
      const position = () => rows.first().evaluate(row => {
        const rect = row.getBoundingClientRect();
        const icon = row.querySelector('.contact-copy-indicator svg[data-active=true]');
        if (!icon) return null;
        const box = icon.getBoundingClientRect();
        return [rect.right - box.x - box.width / 2, box.y + box.height / 2 - rect.y];
      });
      await rows.first().hover();
      assert.deepEqual(await geometry(), expected);
      const initial = await position();
      assert.deepEqual(initial, [24, 32]);
      await rows.first().click();
      await dialog.getByText('复制失败，重试').waitFor();
      assert.deepEqual(await geometry(), expected);
      assert.deepEqual(await position(), initial);
      await page.evaluate(() => { window.allowCopy = true; window.delayCopy = true; });
      await rows.first().click();
      await dialog.getByText('复制中').waitFor({ timeout: 1500 });
      assert.deepEqual(await position(), initial);
      await page.evaluate(() => { window.delayCopy = false; window.finishCopy(); });
      await dialog.getByText('已复制').waitFor();
      assert.deepEqual(await geometry(), expected);
      assert.deepEqual(await position(), initial);
      assert.ok(await page.evaluate(() => window.copied && window.email));
      await dialog.locator('.contact-copy-field:first-child[data-state="idle"]').waitFor({ timeout: 3000 });
      assert.deepEqual(await position(), initial);
    }
    await page.keyboard.press('Escape');
    assert.ok(await trigger.evaluate(el => el === document.activeElement));
  }
  await page.setViewportSize({ width: 840, height: 850 });
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  // This isolated settings mount does not include the app's motion preference listener.
  await page.evaluate(() => { document.documentElement.dataset.reduceMotion = 'false'; });
  await button('邮箱').click();
  const email = dialog.locator('.contact-copy-field').first();
  const iconMotion = () => email.evaluate(row => {
    const icon = row.querySelector('.contact-copy-indicator svg[data-active=false]');
    const style = getComputedStyle(icon);
    return [new DOMMatrix(style.transform).a, style.transitionDuration.split(',')[0]];
  });
  assert.deepEqual(await iconMotion(), [0.5, '0.2s']);
  await email.click();
  await dialog.getByText('已复制').waitFor();
  await page.evaluate(() => { document.documentElement.dataset.reduceMotion = 'true'; });
  assert.deepEqual(await iconMotion(), [1, '0s']);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.evaluate(() => { document.documentElement.dataset.reduceMotion = 'false'; });
  assert.deepEqual(await iconMotion(), [1, '0s']);
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.keyboard.press('Escape');
  await button('QQ').click();
  assert.ok(await dialog.locator('.contact-copy-field').last().evaluate(el => document.activeElement === el));
  await page.keyboard.press('Escape');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  for (const [index, id] of ['eighteen', 'designer'].entries()) {
    const card = page.locator('.about-person').nth(index);
    await button('联系', card).click();
    assert.equal(await dialog.locator('.contact-copy-field').count(), 3 + index);
    const qq = dialog.locator('.contact-copy-field').nth(2);
    await qq.click();
    await qq.getByText('已复制').waitFor();
    assert.ok(await page.evaluate(() => window.copied && window.numeric));
    await button('关闭', dialog).click();
    await button('支持', card).click();
    const code = dialog.locator('.about-support img');
    assert.equal(await code.getAttribute('src'), '/support/' + id + '-wechat.jpg');
    await button('支付宝', dialog).click();
    assert.equal(await code.getAttribute('src'), '/support/' + id + '-alipay.jpg');
    await page.keyboard.press('Escape');
  }
  await button('公众号').click();
  await dialog.locator('img').evaluate(img => img.decode());
  assert.equal(await dialog.locator('img').getAttribute('src'), '/about/lsf-account.jpg');
  await page.mouse.click(12, 100);
  await dialog.waitFor({ state: 'hidden' });
  assert.deepEqual(errors, []);
});
