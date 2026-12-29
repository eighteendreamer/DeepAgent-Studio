// Browser acceptance for the real appearance controls and shortcut preferences/dispatcher.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

async function checkSwitchPaint(page) {
  // At 125% the 25px track and the 20px thumb need half-pixel insets.
  // DOM bounds alone don't expose independent edge rounding in WebView2.
  const control = page.getByRole('switch', { name: '分别设置浅色和深色模式' });
  await control.evaluate(node => { node.style.zoom = '1.25'; node.scrollIntoView({block: 'center'}); });
  try {
    const track = control.locator(':scope > span').first();
    const png = await track.screenshot({ animations: 'disabled' });
    const delta = await page.evaluate(async src => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + src;
      await image.decode();
      const ctx = document.createElement('canvas').getContext('2d');
      ctx.drawImage(image, 0, 0);
      const red = (x, y) => ctx.getImageData(x, y, 1, 1).data[0];
      const rows = Array.from({ length: image.height }, (_, y) => y).filter(y => red(10, y) < 80);
      const center = rows[Math.floor(rows.length / 2)];
      if (rows.length !== 25 || red(34, center) < 245) return Infinity;
      return Math.abs(red(34, rows[2]) - red(34, rows.at(-3)));
    }, png.toString('base64'));
    assert.ok(delta < 10, 'the thumb has equal paint coverage on both edges at 125%');
  } finally { await control.evaluate(node => node.style.removeProperty('zoom')); }
}

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/settings-controls');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body style="margin:0"><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css';
    import '/src/icons';
    import i18n from '/src/i18n';
    import { ThemeProvider, useThemeContext } from '/src/theme/ThemeProvider';
    import { AppearanceThemeSection } from '/src/components/settings/AppearanceThemeSection';
    import { ShortcutsSettings } from '/src/components/settings/ShortcutsSettings';
    import { useAppKeyboardShortcuts, useKeyboardBindings } from '/src/keyboardShortcuts';
    import { APP_SHORTCUT_IDS } from '/src/keyboardShortcutDefaults';
    i18n.changeLanguage('zh');
    window.__calls = {};
    function Fixture() {
      const [pane, setPane] = useState('appearance');
      const theme = useThemeContext();
      const bindings = useKeyboardBindings();
      window.__label = bindings.label;
      window.__selectPane = setPane;
      window.__setTheme = mode => theme.setMode(mode);
      window.__getTheme = () => theme.state;
      useAppKeyboardShortcuts(Object.fromEntries(APP_SHORTCUT_IDS.map(id => [id, () => window.__calls[id] = (window.__calls[id] ?? 0) + 1])));
      return <div className="settings-section" style={{ padding: 24, maxWidth: 848, marginLeft: 'auto' }}>
        {pane === 'appearance' ? <AppearanceThemeSection /> : <ShortcutsSettings />}
      </div>;
    }
    createRoot(document.getElementById('root')!).render(<ThemeProvider><Fixture /></ThemeProvider>);
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, cacheDir: path.join(root, 'node_modules/.vite-settings-controls'),
    optimizeDeps: { entries: [path.join(output, 'index.html')] },
    plugins: [react(), { name: 'settings-fixture-transport', enforce: 'pre', load(id) {
      if (id.replaceAll('\\', '/') === path.join(root, 'src/api.ts').replaceAll('\\', '/')) return 'export async function setWindowTranslucent() {}';
    } }], server: { host: '127.0.0.1', port: Number(process.env.SETTINGS_TEST_PORT || 0), watch: null } });
  let browser, page;
  const errors = [], results = [];
  try {
    await server.listen();
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const context = await browser.newContext({ viewport: { width: 1000, height: 860 } });
    page = await context.newPage();
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(server.resolvedUrls.local[0] + 'target/settings-controls/index.html', { waitUntil: 'domcontentloaded', timeout: 120000 });
    const accent = page.getByRole('button', { name: '强调色', exact: true });
    await accent.waitFor({ timeout: 60000 });
    await checkSwitchPaint(page);
    results.push('appearance switch pixel symmetry at 125%');
    await accent.click();
    const picker = page.getByRole('dialog', { name: '强调色', exact: true });
    await picker.waitFor();
    const hex = picker.getByRole('textbox', { name: '强调色 in Hex' });
    await hex.fill('#8367E8');
    await hex.press('Enter');
    await page.waitForFunction(() => window.__getTheme().workingPalettes[window.__getTheme().mode === 'dark' ? 'dark' : 'light'].accent === '#8367E8');
    await hex.fill('invalid');
    await hex.press('Enter');
    assert.equal(await hex.getAttribute('aria-invalid'), 'true');
    await hex.press('Escape');
    assert.equal(await hex.inputValue(), '#8367E8');
    await hex.fill('rgb(. 20 30)');
    await hex.press('Enter');
    assert.equal(await hex.getAttribute('aria-invalid'), 'true', 'malformed numeric channels never reach the saved palette');
    await hex.press('Escape');
    const hue = picker.getByRole('slider', { name: '色相' });
    const previousHue = Number(await hue.getAttribute('aria-valuenow'));
    await hue.focus(); await hue.press('ArrowRight');
    assert.equal(Number(await hue.getAttribute('aria-valuenow')), previousHue + 1);
    const area = picker.getByRole('slider', { name: '饱和度与亮度' });
    const pad = await area.locator('..').boundingBox();
    await page.mouse.move(pad.x + pad.width * .6, pad.y + pad.height * .3);
    await page.mouse.down();
    await page.mouse.move(pad.x + pad.width * .7, pad.y + pad.height * .25);
    await page.mouse.up();
    const selectedColor = await page.evaluate(() => window.__getTheme().workingPalettes.light.accent);
    await picker.getByRole('button', { name: '完成', exact: true }).click();
    await picker.waitFor({ state: 'hidden' });
    await page.reload({ waitUntil: 'domcontentloaded' });
    await accent.waitFor();
    assert.ok((await accent.innerText()).includes(selectedColor), 'theme reload retains the exact dragged color');
    await accent.click(); await picker.waitFor();
    await page.waitForTimeout(700); // Shared popup morph must finish before visual acceptance.
    const geometry = await picker.boundingBox();
    assert.equal(geometry.width, 438, 'color dialog uses the Figma width');
    assert.equal(geometry.height, 502, 'color dialog uses the Figma height');
    assert.ok(Math.abs(geometry.x + geometry.width / 2 - 500) <= 1 && Math.abs(geometry.y + geometry.height / 2 - 430) <= 1, 'color dialog is centered in the viewport');
    await picker.getByRole('button', { name: '颜色格式' }).click();
    await page.getByText('RGB', { exact: true }).last().click();
    assert.match(await picker.getByRole('textbox').inputValue(), /^rgb/);
    await picker.getByRole('button', { name: '颜色格式' }).click();
    await page.getByText('Hex', { exact: true }).last().click();
    assert.equal(await hex.inputValue(), selectedColor, 'format changes retain the exact value');
    await page.screenshot({ path: path.join(output, 'color-light.png') });
    await page.keyboard.press('Escape');
    await page.evaluate(() => window.__setTheme('dark'));
    await page.waitForTimeout(250); // ThemeProvider commits its palette before the popup samples its material.
    await accent.click(); await picker.waitFor();
    await page.waitForTimeout(700);
    await page.screenshot({ path: path.join(output, 'color-dark.png') });
    assert.equal(await picker.getAttribute('data-app-surface'), 'dialog');
    assert.equal(await picker.getAttribute('aria-modal'), 'true');
    const expectedFill = await page.evaluate(() => {
      const color = window.__getTheme().workingPalettes.dark.elevated;
      return 'rgb(' + color.slice(1).match(/../g).map(pair => parseInt(pair,16)).join(', ') + ')';
    });
    assert.equal(await picker.evaluate(node => getComputedStyle(node).backgroundColor), expectedFill, 'dark popup uses its current theme material');
    await page.keyboard.press('Escape');
    await page.evaluate(() => window.__selectPane('shortcuts'));
    const row = id => page.locator('[data-shortcut-command="' + id + '"]');
    const recorder = id => row(id).getByRole('button', { pressed: false }).first();
    await row('toggleSidebar').waitFor();
    const idleBindings = page.locator('[data-shortcut-command] [data-state="idle"]');
    assert.equal(await row('newChat').getByText('或', { exact: true }).count(), 1, 'separate alternative shortcuts');
    assert.ok(await idleBindings.count() > 0);
    assert.ok(await idleBindings.evaluateAll(groups => groups.every(group =>
      [group, group.querySelector('button[aria-pressed]')].every(node => {
        const style = getComputedStyle(node);
        return style.borderWidth === '0px' && style.boxShadow === 'none' && style.backgroundColor === 'rgba(0, 0, 0, 0)';
      })
    )), 'shortcut groups and unassigned controls have no enclosing box');
    const caps = row('newChat').locator('kbd');
    assert.equal(await caps.count(), 5);
    assert.ok(await caps.evaluateAll(keys => keys.every(key => {
      const style = getComputedStyle(key);
      return style.borderWidth === '1px' && style.height === '28px' && style.borderRadius === '8px';
    })), 'only the individual keycaps have a 1px outline');
    await recorder('newChat').focus();
    assert.equal(await recorder('newChat').evaluate(node => getComputedStyle(node).outlineStyle), 'none', 'focus does not box the chord');
    await recorder('newChat').click(); await page.keyboard.press('Control+Alt+Y');
    await page.reload({ waitUntil: 'domcontentloaded' });
    await accent.waitFor(); await page.evaluate(() => window.__selectPane('shortcuts'));
    await row('newChat').waitFor();
    assert.ok((await row('newChat').innerText()).includes('Y') && (await row('newChat').innerText()).includes('O'), 'editing one binding preserves its alternate after reload');
    assert.equal(await page.getByText('归档当前聊天', { exact: true }).count(), 0, 'descriptions are removed');
    assert.ok((await row('toggleSidebar').boundingBox()).height <= 48, 'compact shortcut row');
    await recorder('toggleSidebar').click();
    await page.keyboard.press('Control+Shift+Y');
    assert.ok((await row('toggleSidebar').innerText()).includes('Y'));
    assert.equal(await page.evaluate(() => window.__calls.toggleSidebar ?? 0), 0, 'recording never fires the action');
    await page.locator('h1').click();
    await page.keyboard.press('Control+Shift+Y');
    assert.equal(await page.evaluate(() => window.__calls.toggleSidebar), 1, 'recorded shortcut executes');
    await page.keyboard.press('Control+B');
    assert.equal(await page.evaluate(() => window.__calls.toggleSidebar), 1, 'old shortcut stops executing');
    await recorder('goBack').click(); await page.keyboard.press('Control+Shift+Y');
    await row('goBack').getByRole('button', { name: '仍然使用' }).click();
    await page.locator('h1').click(); await page.keyboard.press('Control+Shift+Y');
    assert.equal(await page.evaluate(() => window.__calls.goBack), 1, 'conflict reassignment executes the new action');
    assert.equal(await page.evaluate(() => window.__calls.toggleSidebar), 1, 'conflict removes the previous binding');
    await recorder('goBack').click(); await page.keyboard.press('Escape');
    assert.ok((await row('goBack').innerText()).includes('Y'), 'Escape cancels recording');
    await row('goBack').getByRole('button', { name: '清除快捷键' }).click();
    await page.locator('h1').click(); await page.keyboard.press('Control+Shift+Y');
    assert.equal(await page.evaluate(() => window.__calls.goBack), 1, 'clear disables binding');
    await row('goBack').getByRole('button', { name: '恢复默认快捷键' }).click();
    await page.locator('h1').click(); await page.keyboard.press('Control+[');
    assert.equal(await page.evaluate(() => window.__calls.goBack), 2, 'reset restores execution');
    for (const id of ['openSideChat', 'openRecording', 'openFilePreview', 'openProjectMap', 'openCanvas', 'openUtilities']) {
      assert.ok(await recorder(id).isEnabled(), id);
    }
    await page.getByRole('searchbox').fill('Ctrl+Alt+S');
    assert.equal(await page.locator('[data-shortcut-command]').count(), 1);
    assert.ok(await row('openSideChat').isVisible());
    await page.getByRole('searchbox').fill('新对话');
    await page.keyboard.press('Control+Alt+Y');
    assert.equal(await page.evaluate(() => window.__calls.newChat ?? 0), 0, 'typing in search does not invoke global actions');
    await page.getByRole('searchbox').fill('');
    await page.screenshot({ path: path.join(output, 'shortcuts-dark.png'), fullPage: true });
    await page.reload({ waitUntil: 'domcontentloaded' });
    await accent.waitFor(); await page.evaluate(() => window.__selectPane('shortcuts'));
    await row('toggleSidebar').waitFor();
    assert.ok((await row('toggleSidebar').innerText()).includes('未指定'), 'cleared conflict persists after reload');
    await page.evaluate(() => window.__setTheme('light'));
    await page.setViewportSize({ width: 600, height: 760 });
    await page.screenshot({ path: path.join(output, 'shortcuts-light.png') });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false, 'compact list fits narrow settings');
    const peer = await page.context().newPage();
    await peer.goto(page.url());
    await peer.waitForFunction(() => window.__label?.('openSideChat') === 'Ctrl+Alt+S');
    await recorder('openSideChat').click();
    await page.keyboard.press('Control+Alt+H');
    await peer.waitForFunction(() => window.__label('openSideChat') === 'Ctrl+Alt+H');
    await peer.keyboard.press('Control+Alt+H');
    assert.equal(await peer.evaluate(() => window.__calls.openSideChat), 1);
    await peer.evaluate(() => {
      const input = document.createElement('textarea');
      document.body.append(input);
      for (const selector of ['xterm', 'monaco-editor', 'cm-editor']) {
        input.className = selector;
        input.dispatchEvent(new KeyboardEvent('keydown', {bubbles:true, code:'KeyH', key:'h', ctrlKey:true, altKey:true}));
      }
      input.className = '';
      for (const props of [{repeat:true}, {isComposing:true}]) {
        input.dispatchEvent(new KeyboardEvent('keydown', {bubbles:true, code:'KeyH', key:'h', ctrlKey:true, altKey:true, ...props}));
      }
      input.setAttribute('role', 'dialog');
      input.dispatchEvent(new KeyboardEvent('keydown', {bubbles:true, code:'KeyH', key:'h', ctrlKey:true, altKey:true}));
    });
    assert.equal(await peer.evaluate(() => window.__calls.openSideChat), 1, 'focus, composition and repeats stay isolated');
    await peer.close();
    const mac = await browser.newPage();
    await mac.addInitScript(() => {
      Object.defineProperty(navigator, 'userAgentData', {value:{platform:'macOS'}});
      localStorage.setItem('deepagent.keyboard-shortcuts.v1', JSON.stringify({searchFiles:['meta+alt+s']}));
    });
    await mac.goto(page.url());
    await mac.waitForFunction(() => !!window.__label);
    assert.equal(await mac.evaluate(() => window.__label('searchFiles')), '⌥⌘S');
    assert.equal(await mac.evaluate(() => window.__label('openSideChat')), '', 'legacy override wins over the new default');
    await mac.keyboard.press('Meta+Alt+s');
    assert.equal(await mac.evaluate(() => window.__calls.searchFiles), 1);
    await mac.close();
    results.push('cross-window preferences, IME, terminal, editor, modal, held keys, Mac modifier mapping and v1 precedence');
    assert.deepEqual(errors, []);
    results.push('color entry, invalid value, keyboard adjustment, persistence, viewport placement, light/dark');
    results.push('shortcut record, execute, conflict, cancel, clear, reset, persistence, input isolation, compact rows');
    fs.writeFileSync(path.join(output, 'results.json'), JSON.stringify({ results, errors }, null, 2));
    console.log(JSON.stringify({ results, output }, null, 2));
  } catch (error) {
    if (page) await page.screenshot({ path: path.join(output, 'failure.png'), fullPage: true }).catch(() => {});
    console.error({ errors }); throw error;
  } finally { await browser?.close(); await server.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
