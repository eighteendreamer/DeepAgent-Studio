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
    import '/src/i18n.ts';
    import '/src/icons.ts';
    import { ThemeProvider } from '/src/theme/ThemeProvider.tsx';
    import { defaultV2State } from '/src/theme/themeStorage.ts';
    import { AppearanceSettings } from '/src/components/settings/AppearanceSettings.tsx';
    const state = defaultV2State();
    const canvas = document.createElement('canvas'); canvas.width = 160; canvas.height = 90;
    const ctx = canvas.getContext('2d'); const gradient = ctx.createLinearGradient(0,0,160,90);
    gradient.addColorStop(0,'#a1c8ee'); gradient.addColorStop(1,'#46577a'); ctx.fillStyle=gradient;ctx.fillRect(0,0,160,90);
    const params = new URLSearchParams(location.search);
    state.mode = params.get('theme') || 'light';
    state.preferences.backgroundImage={dataUrl:canvas.toDataURL('image/png'),name:'layout-fixture.png'};
    state.preferences.backgroundStrength=Number(params.get('strength') || 0);
    localStorage.setItem('deepagent:theme:v2',JSON.stringify(state));
    createRoot(document.getElementById('root')).render(React.createElement(ThemeProvider,null,
      React.createElement('div',{'data-settings-flat':true},
        React.createElement('main',{className:'settings-section',style:{width:'min(780px,100%)',margin:'0 auto',padding:24}},React.createElement(AppearanceSettings)))));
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
    const page = await browser.newPage({ viewport: { width: 1200, height: 1000 }, reducedMotion: 'reduce' });
    page.setDefaultTimeout(10000);
    const errors = []; page.on('pageerror', error => { errors.push(error.message); console.error('pageerror:', error.message); });
    page.on('console', entry => { if (entry.type() === 'error') console.error('console:', entry.text().slice(0, 400)); });
    const samples = [];
    async function inspect() {
      return page.evaluate(() => {
        const group = document.querySelector('[data-appearance-group]');
        const cards = [...group.querySelectorAll('[data-appearance-card]')];
        const background = cards[0], theme = cards[1];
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
        assert.equal(measured.theme.border, 0, 'settings should use flat sections without card borders');
        assert.equal(measured.background.radius, '0px', 'settings should use flat sections without card corners');
        assert.equal(measured.theme.radius, '0px', 'settings should use flat sections without card corners');
        assert.equal(measured.active, strength>0);
      }
    }
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(out, 'evidence.json'), JSON.stringify({ samples, errors }, null, 2));
    console.log(JSON.stringify({ passed: samples.length, errors }));
  } finally { await browser?.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
