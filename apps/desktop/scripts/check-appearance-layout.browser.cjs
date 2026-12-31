// Browser regression against the real appearance components and theme CSS.
// No native bridge, user database, model requests, or user preferences are used.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/appearance-layout');
  fs.mkdirSync(out, { recursive: true });
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const fixture = `<!doctype html><html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body><div id="root"></div><script type="module" src="./fixture.jsx"></script></body></html>`;
  const source = `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css';
    import '/src/components/settings/SettingsSurface.css';
    import '/src/i18n.ts';
    import '/src/icons.ts';
    import { ThemeProvider } from '/src/theme/ThemeProvider.tsx';
    import { defaultV2State } from '/src/theme/themeStorage.ts';
    import { AppearanceSettings } from '/src/components/settings/AppearanceSettings.tsx';
    import { MarkdownText } from '/src/components/MarkdownText.tsx';
    import { UserInlineContent } from '/src/components/UserMarkdown.tsx';
    const sensitive = 'test@example.org 192.0.2.10 2001:db8::1 +86 13812345678 password=example api_key=fixture';
    const state = defaultV2State();
    const canvas = document.createElement('canvas'); canvas.width = 160; canvas.height = 90;
    const ctx = canvas.getContext('2d'); const gradient = ctx.createLinearGradient(0,0,160,90);
    gradient.addColorStop(0,'#a1c8ee'); gradient.addColorStop(1,'#46577a'); ctx.fillStyle=gradient;ctx.fillRect(0,0,160,90);
    const params = new URLSearchParams(location.search);
    state.mode = params.get('theme') || 'light';
    state.preferences.backgroundImage={dataUrl:canvas.toDataURL('image/png'),name:'layout-fixture.png'};
    state.preferences.backgroundStrength=Number(params.get('strength') || 0);
    if (sessionStorage.fixture !== location.search) {
      localStorage.setItem('deepagent:theme:v2',JSON.stringify(state));
      sessionStorage.fixture = location.search;
    }
    createRoot(document.getElementById('root')).render(React.createElement(ThemeProvider,null,
      React.createElement('div',{className:'settings-viewport',style:{height:'100vh',overflowY:'auto'}},
        React.createElement('main',{className:'settings-section','data-settings-category':'appearance',style:{width:'min(780px,100%)',margin:'0 auto',padding:24}},React.createElement(AppearanceSettings),
          <div hidden id="messages">
            <MarkdownText text={sensitive} streaming />
            <UserInlineContent content={sensitive} skills={[]} mentions={[]} />
            <code className="font-mono">sample</code>
            <span className="diff-sign">+</span>
          </div>))));
  `;
  fs.writeFileSync(path.join(out, 'index.html'), fixture);
  fs.writeFileSync(path.join(out, 'fixture.jsx'), source);
  const server = await createServer({ root, configFile: false, logLevel: 'error',
    cacheDir: path.join(root, 'node_modules/.vite-appearance-layout'),
    css: { postcss: root },
    optimizeDeps: { entries: [path.join(out, 'index.html')] },
    server: { host: '127.0.0.1', port: 16527, strictPort: true, watch: null },
    plugins: [react()],
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ headless: true, ...(process.env.UI_AUDIT_BROWSER
      ? { executablePath: process.env.UI_AUDIT_BROWSER }
      : { channel: process.platform === 'win32' ? 'msedge' : undefined }) });
    const page = await browser.newPage({ viewport: { width: 1200, height: 1000 }, reducedMotion: 'reduce', colorScheme: 'light' });
    page.setDefaultTimeout(30000);
    const errors = []; page.on('pageerror', error => { errors.push(error.message); console.error('pageerror:', error.message); });
    page.on('console', entry => { if (entry.type() === 'error') console.error('console:', entry.text().slice(0, 400)); });
    const samples = [];
    async function inspect() {
      return page.evaluate(() => {
        const group = document.querySelector('[data-appearance-group]');
        const background = group.querySelector('[data-background-thumbnail]')?.closest('section');
        const theme = group.querySelector('[data-appearance-part="frame"]');
        if (!background || !theme) throw new Error('appearance cards are missing');
        const b = background.getBoundingClientRect(), t = theme.getBoundingClientRect();
        const style = el => { const css = getComputedStyle(el); return { border: parseFloat(css.borderTopWidth), radius: css.borderTopLeftRadius, bottomRadius: css.borderBottomLeftRadius, fill: css.backgroundColor, shadow: css.boxShadow }; };
        return { gap: t.top-b.bottom, width: b.width, background: style(background), theme: style(theme), group: style(group), active: document.documentElement.classList.contains('theme-custom-background') };
      });
    }
    for (const theme of ['light', 'dark', 'system']) {
      await page.goto(`http://127.0.0.1:16527/target/appearance-layout/index.html?theme=${theme}`, { waitUntil: 'commit', timeout: 30000 });
      await page.getByRole('slider', { name: '背景图强度', exact: true }).waitFor({ timeout: 30000 }).catch(async error => {
        console.error('fixture diagnostics:', await page.evaluate(() => ({
          rootChildren: document.querySelector('#root')?.childElementCount,
          sliders: [...document.querySelectorAll('[role="slider"]')].map(el => ({ name: el.getAttribute('aria-label'), rect: el.getBoundingClientRect().toJSON() })),
          text: document.body.innerText.slice(0, 300), scripts: [...document.scripts].map(el => el.src),
        })));
        await page.screenshot({ path: path.join(out, 'fixture-failure.png') });
        throw error;
      });
      const baseline = await inspect();
      for (const strength of [2, 15, 100, 0]) {
        const slider = page.getByRole('slider', { name: '背景图强度', exact: true });
        await slider.focus(); await slider.press('Home');
        if (strength === 100) await slider.press('End');
        else for (let i=0; i<strength; i++) await slider.press('ArrowRight');
        await page.waitForFunction(value => document.querySelector('[role="slider"][aria-valuemax="100"]').getAttribute('aria-valuenow') === String(value), strength);
        const measured = await inspect(); samples.push({ mode: theme, strength, ...measured });
        await page.screenshot({ path: path.join(out, `${theme}-${strength}.png`) });
        console.log(JSON.stringify({ theme, strength, gap: measured.gap, border: measured.background.border, radius: measured.background.radius }));
        assert.ok(Math.abs(measured.gap-baseline.gap)<1 && measured.gap>=20, 'wallpaper strength must preserve independent card spacing');
        assert.equal(measured.background.border, 0, 'settings should use flat sections without card borders');
        assert.equal(measured.theme.border, 1, 'the theme preview keeps its card border');
        assert.equal(measured.background.radius, '0px', 'settings should use flat sections without card corners');
        assert.equal(measured.theme.radius, '24px', 'the desktop theme preview keeps its card corners');
        assert.equal(measured.active, strength>0);
      }
    }
    const advanced = page.locator('[data-appearance-advanced]');
    const button = (name, root = page) => root.getByRole('button', { name, exact: true });
    const toggle = name => advanced.getByRole('switch', { name, exact: true });
    const field = name => advanced.getByRole('spinbutton', { name, exact: true });
    const themeState = () => page.evaluate(() => JSON.parse(localStorage.getItem('deepagent:theme:v2')));
    for (const mode of ['浅色', '深色', '系统']) {
      assert.equal(await button(mode, page.locator('[data-appearance-part="frame"]')).count(), 1, 'only one theme selector for ' + mode);
    }
    const { streamerMode } = require('../src/locales/zh.json').settings.appearance;
    const titles = ['界面字号','代码字体大小','减少动态效果','分别设置浅色和深色模式','界面字体样式','内容字体','代码字体','半透明侧边栏','对比度',streamerMode,'差异标记','使用指针光标','拼写检查'];
    assert.deepEqual(await advanced.locator('[data-appearance-row] > span:first-child').allTextContents(), titles);
    for (const name of titles) assert.equal(await page.getByText(name, { exact:true }).count(), 1, name);
    const strengthHint = require('../src/locales/zh.json').settings.appearance.wallpaper.strengthHint;
    assert.deepEqual(await page.locator('[data-appearance-group] p:not([role="alert"])').allTextContents(), [strengthHint]);
    assert.equal(await page.locator('[data-appearance-row] > span:first-child > *').count(), 0);
    const header = button('高级');
    await header.click();
    assert.equal(await field('界面字号').isVisible(), false);
    await header.click();
    await field('界面字号').waitFor();
    for (const width of [1200, 390]) {
      await page.setViewportSize({width, height: 1100});
      const geometry = await page.evaluate(() => {
        const advanced = document.querySelector('[data-appearance-advanced]');
        const style = getComputedStyle(advanced);
        const bounds = [...document.querySelectorAll('[data-appearance-row], [data-appearance-heading], [data-background-thumbnail]')].map(el => {
          const {left, right} = el.getBoundingClientRect();
          const card = el.closest('.preference-card');
          const inset = card ? parseFloat(getComputedStyle(card).paddingLeft) + parseFloat(getComputedStyle(card).borderLeftWidth) : 0;
          return [left - inset, right + inset, el.scrollWidth - el.clientWidth];
        });
        return {bounds, card: [style.borderWidth, style.borderRadius, style.backgroundColor, style.boxShadow]};
      });
      assert.deepEqual(geometry.card, ['0px','0px','rgba(0, 0, 0, 0)','none']);
      for (const [left,right,extra] of geometry.bounds) {
        assert.ok(Math.abs(left - geometry.bounds[0][0]) < 1 && Math.abs(right - geometry.bounds[0][1]) < 1 && extra <= 1, JSON.stringify(geometry));
      }
      await advanced.evaluate(el => el.scrollIntoView({block:'start'}));
      await page.screenshot({path:path.join(out,'advanced-' + width + '.png')});
    }
    await page.setViewportSize({width:1200,height:1100});
    for (const name of ['分别设置浅色和深色模式','半透明侧边栏',streamerMode,'使用指针光标','拼写检查']) {
      const control = toggle(name);
      const before = await control.isChecked();
      await control.click();
      assert.equal(await control.isChecked(), !before);
      const thumb = await control.evaluate(el => {
        const track = el.firstElementChild.getBoundingClientRect(), thumb = el.firstElementChild.firstElementChild.getBoundingClientRect();
        return [track.width,track.height,thumb.width,thumb.left-track.left,track.right-thumb.right];
      });
      assert.deepEqual(thumb, before ? [40,20,22,2,16] : [40,20,22,16,2], name);
    }
    const messages = page.locator('#messages');
    assert.equal((await messages.textContent()).split('••••••').length - 1, 12);
    const defaultContrast = (await themeState()).workingPalettes.light.contrast;
    await advanced.getByRole('slider', {name:'对比度'}).press('ArrowRight');
    assert.equal((await themeState()).workingPalettes.light.contrast, defaultContrast + 1);
    await field('界面字号').fill('');
    await field('界面字号').press('Tab');
    assert.equal(await field('界面字号').inputValue(),'14');
    await field('界面字号').fill('16');
    await field('界面字号').press('Enter');
    await field('代码字体大小').fill('18');
    await field('代码字体大小').press('Tab');
    for (const [name,option] of [['界面字体样式','半粗体'],['内容字体','Inter'],['内容字体样式','斜体'],['代码字体','Fira Code'],['代码字体样式','粗体']]) {
      await button(name,advanced).click();
      await page.getByRole('menu').getByText(option,{exact:true}).click();
    }
    await button('+/-',advanced).click();
    await button('开启',advanced).click();
    await page.reload();
    await header.waitFor();
    assert.equal(await field('界面字号').inputValue(), '16');
    assert.equal(await field('代码字体大小').inputValue(), '18');
    assert.equal(await toggle('拼写检查').isChecked(),false);
    assert.equal(await toggle('分别设置浅色和深色模式').isChecked(),false);
    assert.deepEqual(await page.evaluate(() => {
      const root = document.documentElement;
      return [root.dataset.diffMarker,root.dataset.streamerMode,root.dataset.reduceMotion,root.dataset.pointerCursor,
        getComputedStyle(document.body).fontWeight,root.style.getPropertyValue('--content-font-style'),
        root.style.getPropertyValue('--code-font-weight'),root.style.getPropertyValue('--code-font-size')];
    }),['symbols','true','true','true','600','italic','700','18px']);
    assert.equal(await messages.locator('code').evaluate(el => getComputedStyle(el).fontSize),'18px');
    assert.equal(await messages.locator('.diff-sign').evaluate(el => getComputedStyle(el).visibility),'visible');
    assert.equal(await messages.locator('.markdown-body').evaluate(el => getComputedStyle(el).fontStyle),'italic');
    const previous = await themeState();
    assert.equal(previous.workingPalettes.dark.codeFont,'fira-code');
    assert.equal(previous.workingPalettes.light.codeFont,'fira-code');
    await button('重置为默认设置').click();
    const reset = await themeState();
    assert.equal(reset.preferences.uiFontSize,14);
    assert.equal(reset.preferences.codeFontSize,12);
    assert.deepEqual(reset.preferences.backgroundImage, previous.preferences.backgroundImage);
    assert.equal(await toggle('拼写检查').isChecked(),true);
    assert.equal(await toggle(streamerMode).isChecked(),false);
    assert.equal(await button('颜色',advanced).getAttribute('aria-pressed'),'true');
    assert.match(await messages.textContent(), /test@example.org/);
    assert.equal(await messages.locator('.diff-sign').evaluate(el => getComputedStyle(el).visibility),'hidden');
    assert.equal(reset.workingPalettes.light.contrast, defaultContrast);
    await page.setViewportSize({width: 1100, height: 1330});
    await page.locator('[data-appearance-heading]').first().evaluate(el => el.scrollIntoView());
    await page.screenshot({path:path.join(out,'appearance.png')});
    await page.getByRole('button', { name: '界面字体', exact: true }).click();
    await page.getByRole('menuitem', { name: '思源黑体 CN', exact: true }).click();
    for (const language of require('./test-i18n.cjs').browserLanguages) {
      const labels = require(`../src/locales/${language}.json`).settings.appearance;
      await page.evaluate(async lng => (await import('/src/i18n.ts')).default.changeLanguage(lng).then(() => null), language);
      const font = page.getByRole('button', { name: labels.uiFont, exact: true });
      await font.getByText(labels.sourceHanSans, { exact: true }).waitFor();
      await page.getByRole('heading', { name: labels.fontAndDisplay, exact: true }).waitFor();
    }
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(out, 'evidence.json'), JSON.stringify({ samples, errors }, null, 2));
    console.log(JSON.stringify({ passed: samples.length, errors }));
  } finally { await browser?.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
