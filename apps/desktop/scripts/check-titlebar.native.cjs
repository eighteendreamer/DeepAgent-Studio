// Run with Vite on localhost:1420 and a debug desktop binary. No user profile or model required.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { setTimeout: delay } = require('node:timers/promises');
const { chromium } = require('playwright');

const exe = path.resolve(__dirname, '../src-tauri/target/debug/deepagent-desktop.exe');
const output = path.resolve(__dirname, '../target/titlebar');
fs.mkdirSync(output, { recursive: true });
const data = fs.mkdtempSync(path.join(output, 'run-'));
const profile = path.join(data, 'webview');
const results = [];

async function checkChrome(page, name) {
  const metrics = await page.evaluate(() => {
    const hit = element => {
      const r = element.getBoundingClientRect();
      return element.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
    };
    const drag = document.querySelector('.app-titlebar [data-tauri-drag-region]');
    const controls = [...document.querySelectorAll('.app-window-controls button')];
    return {
      drag: hit(drag), controls: controls.map(hit),
      headerBottom: drag.getBoundingClientRect().bottom,
      overlayTop: document.querySelector('[data-app-surface="dialog"]')?.parentElement.getBoundingClientRect().top,
      panelWidth: document.querySelector('[data-app-surface="dialog"]')?.offsetWidth,
    };
  });
  results.push({ name, time: Date.now(), ...metrics });
  await page.screenshot({ path: path.join(data, name + '.png') });
  assert.equal(metrics.drag, true, name + ' must leave the native drag region reachable');
  assert.deepEqual(metrics.controls, [true, true, true]);
  if (metrics.overlayTop !== undefined) assert.equal(metrics.overlayTop, metrics.headerBottom);
  return metrics;
}

async function main() {
  assert.ok((await fetch('http://localhost:1420/')).ok);
  const host = spawn(exe, [], { cwd: path.dirname(exe), stdio: 'ignore', windowsHide: true, env: {
    ...process.env, DEEPAGENT_DATA_ROOT: data, DEEPAGENT_DB_PATH: path.join(data, 'deepagent.db'),
    DEEPAGENT_MANAGED_SETTINGS_DIR: data, WEBVIEW2_USER_DATA_FOLDER: profile,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=0',
  } });
  let browser;
  try {
    const file = path.join(profile, 'EBWebView', 'DevToolsActivePort');
    for (let i = 0; i < 300 && !fs.existsSync(file) && host.exitCode === null; i++) await delay(100);
    const port = Number(fs.readFileSync(file, 'utf8').split('\n')[0]);
    browser = await chromium.connectOverCDP('http://127.0.0.1:' + port);
    const findPage = () => browser.contexts().flatMap(c => c.pages()).find(p => p.url() === 'http://localhost:1420/');
    for (let i = 0; i < 300 && !findPage(); i++) await delay(100);
    const page = findPage();
    assert.ok(page);
    await page.locator('.onboarding-provider-link').waitFor({ timeout: 90000 });
    const logs = await page.evaluate(() => window.__TAURI__.core.invoke('runtime_logs_recent'));
    assert.equal(logs.find(row => row.event === 'data_root')?.data?.root, data);
    await page.locator('.onboarding-provider-link').click();
    await page.locator('.onboarding-provider-sheet').waitFor();
    await checkChrome(page, 'provider');
    await page.locator('.app-titlebar [data-tauri-drag-region]').click();
    await page.waitForTimeout(500);
    assert.ok(await page.locator('.onboarding-provider-sheet').isVisible());
    await page.keyboard.press('Escape');

    // Only the saved-provider lookup is simulated so the isolated profile can enter settings.
    await page.route('**/src/harnessModelsApi.ts*', async route => {
      const response = await route.fetch();
      const body = (await response.text()).replace('return invoke("harness_providers_list");',
        'return Promise.resolve([{id:"fixture", enabled:true, hasApiKey:true}]);');
      await route.fulfill({ response, body });
    });
    await page.evaluate(() => localStorage.setItem('onboarding_complete', 'true'));
    await page.reload({ waitUntil: 'domcontentloaded' });
    await page.locator('[data-nav="search"]').click();
    const panel = page.locator('[data-app-surface="dialog"]');
    await panel.locator('input[type="search"]').waitFor();
    await checkChrome(page, 'search');
    await page.keyboard.press('Escape');
    await panel.waitFor({ state: 'hidden' });
    await page.keyboard.press('Control+,');
    await page.locator('[data-cat="about"]').click();
    await page.getByRole('button', { name: /检查更新|更新可用/ }).click();
    const notices = page.locator('.message-notice');
    await notices.filter({ hasText: /当前已是最新版本|发现新版本|更新检查失败/ }).waitFor({ timeout: 20000 });
    assert.equal(await notices.filter({ hasText: /正在检查更新/ }).count(), 0);
    assert.equal(await panel.count(), 0, 'checking updates must not open a dialog');
    await checkChrome(page, 'update');
    console.log('PASS', results);
  } finally {
    console.log(data);
    fs.writeFileSync(path.join(data, 'metrics.json'), JSON.stringify(results, null, 2));
    await browser?.close();
    if (host.pid && host.exitCode === null) host.kill();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
