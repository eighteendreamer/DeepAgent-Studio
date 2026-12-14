// Windows: start the desktop Vite server, build the Tauri debug host, then run
// node scripts/check-project-environment.native.cjs from apps/desktop.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { setTimeout: delay } = require('node:timers/promises');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

const exe = path.resolve(__dirname, '../src-tauri/target/debug/deepagent-desktop.exe');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'deepagent-env-test-'));
const data = path.join(root, 'data');
const profile = path.join(root, 'webview');
const project = path.join(root, 'EnvDemo');
const file = path.join(project, 'environment.toml');
const events = [];
const record = (kind, values) => events.push({ ts_ms: Date.now(), kind, ...values });
const report = { status: 'failed', simulated: ['onboarding provider list'], events };
let host, browser, page, isolated = false;
const invoke = (command, args = {}) =>
  page.evaluate(([cmd, input]) => window.__TAURI__.core.invoke(cmd, input), [command, args]);
const button = name => page.getByRole('button', { name, exact: true });
async function capture(name) {
  const image = name + '.png';
  await page.screenshot({ path: path.join(root, image), animations: 'disabled' });
  record('ui', { image });
}

async function launch() {
  assert.ok(fs.existsSync(exe), 'Build the debug desktop first');
  assert.ok((await fetch('http://localhost:1420/src/components/settings/EnvSettings.tsx')).ok);
  host = spawn(exe, [], {
    cwd: path.dirname(exe), stdio: 'ignore', windowsHide: true,
    env: { ...process.env, DEEPAGENT_DATA_ROOT: data, WEBVIEW2_USER_DATA_FOLDER: profile,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=0' },
  });
  await once(host, 'spawn');
  const portFile = path.join(profile, 'EBWebView', 'DevToolsActivePort');
  for (let i = 0; !fs.existsSync(portFile) && i < 300 && host.exitCode === null; i++) await delay(100);
  const port = Number(fs.readFileSync(portFile, 'utf8').split('\n')[0]);
  assert.ok(port > 0);
  browser = await chromium.connectOverCDP('http://127.0.0.1:' + port);
  for (let i = 0; !page && i < 300; i++) {
    page = browser.contexts().flatMap(c => c.pages()).find(p => p.url() === 'http://localhost:1420/');
    if (!page) await delay(100);
  }
  assert.ok(page, 'Missing desktop WebView');
  page.setDefaultTimeout(15000);
  await page.waitForFunction(() => !!window.__TAURI__?.core?.invoke);
  const logs = await invoke('runtime_logs_recent');
  assert.equal(logs.find(row => row.event === 'data_root')?.data?.root, data);
  assert.equal((await invoke('list_projects')).length, 0);
  isolated = true;
  record('isolation', { verified: true });
  const session = await page.context().newCDPSession(page);
  await session.send('Network.enable');
  const requests = new Map();
  session.on('Network.requestWillBeSent', ({ requestId, request }) => {
    const match = request.url.match(/^https?:\/\/ipc\.localhost\/(\w+)/);
    if (request.method !== 'POST' || !match || !/environment|project$|pty_|worktree/.test(match[1])) return;
    const entry = { ts_ms: Date.now(), kind: 'ipc', command: match[1], requestId };
    requests.set(requestId, entry);
    events.push(entry);
  });
  session.on('Network.responseReceived', ({ requestId, response }) => {
    const entry = requests.get(requestId);
    if (entry) Object.assign(entry, { transportStatus: response.status, response_ms: Date.now() });
  });
  // Keep setup independent of accounts. Never issue a model request.
  await page.route('**/src/harnessModelsApi.ts*', async route => {
    const resp = await route.fetch();
    const body = await resp.text();
    const original = 'return invoke("harness_providers_list");';
    assert.ok(body.includes(original), 'Onboarding API changed');
    await route.fulfill({ response: resp, body: body.replace(original,
      'return Promise.resolve([{ id:"fixture", enabled:true, hasApiKey:true }]);') });
  });
  fs.mkdirSync(project);
  await invoke('add_project', { path: project });
  await page.evaluate(() => localStorage.setItem('onboarding_complete', 'true'));
}

async function openSettings() {
  await page.reload({ waitUntil: 'domcontentloaded' });
  await button('设置').click();
  await page.locator('[data-menu-item="settings"]').click();
  await page.locator('[data-cat="env"]').click();
  await button('将环境添加到“EnvDemo”').waitFor();
}

async function test() {
  await launch();
  await openSettings();
  await button('将环境添加到“EnvDemo”').click();
  const tab = page.locator('[data-settings-category="env"]');
  const setup = tab.locator('[data-env-script="setup"]');
  const cleanup = tab.locator('[data-env-script="cleanup"]');
  const command = name => 'echo ' + name + ' > env-' + name + '.txt';
  await setup.getByRole('textbox').fill(command('default'));
  await setup.getByRole('tab', { name: 'Windows' }).click();
  await setup.getByRole('textbox', { name: '设置脚本 · Windows' }).fill(command('windows'));
  await cleanup.getByRole('textbox').fill(command('cleanup'));
  await button('添加操作').click();
  await tab.locator('input[id^="env-action-"]').fill('ProbeAction');
  await tab.getByRole('textbox', { name: '操作脚本' }).fill(command('action'));
  await button('保存').scrollIntoViewIfNeeded();
  assert.ok(!fs.existsSync(file));
  await capture('01-edit');
  record('click', { button: 'save' });
  await button('保存').click();
  await tab.getByText('ProbeAction', { exact: true }).waitFor();
  await capture('02-saved');
  assert.equal(events.filter(e => e.command === 'save_project_environment').length, 1);
  const disk = fs.readFileSync(file, 'utf8');
  const snapshot = await invoke('get_project_environment', { path: project });
  const { setup: initial, cleanup: end, actions } = snapshot.value;
  assert.deepEqual([initial.default, initial.windows, end.default, actions[0].script],
    ['default', 'windows', 'cleanup', 'action'].map(command));
  for (const name of ['default', 'windows', 'cleanup', 'action']) assert.ok(disk.includes(command(name)));
  record('backend-readback', { revision: snapshot.revision, scriptsMatchDisk: true, actions: actions.length });
  await openSettings();
  await tab.getByText('environment.toml').click();
  await tab.getByText('ProbeAction', { exact: true }).waitFor();
  for (const name of ['default', 'windows', 'cleanup', 'action']) {
    await tab.getByText(command(name), { exact: true }).waitFor();
  }
  await capture('03-reloaded');
  await button('返回应用').click();
  await button('本地模式').waitFor();
  const actionButtons = await page.getByRole('button', { name: /ProbeAction/ }).count();
  await button('本地模式').click();
  await page.locator('[data-menu-item="remote"]').waitFor();
  await page.locator('[data-menu-item="local"]').waitFor();
  await capture('04-start');
  const markers = fs.readdirSync(project).filter(name => /^env-.*\.txt$/.test(name));
  record('observation', {
    actionButtons,
    worktreeOptions: await page.getByText('工作树', { exact: true }).count(),
    markers,
  });
  assert.deepEqual(markers, [], 'Saving or viewing configuration must be inert');
  report.status = 'passed';
}

async function main() {
  console.log(root);
  try {
    await test();
  } finally {
    if (isolated) {
      if (report.status !== 'passed') await capture('failed').catch(() => {});
      try {
        const rows = await invoke('runtime_logs_recent');
        report.runtime = rows.map(({ id, ts_ms, category, event, level }) => ({ id, ts_ms, category, event, level }));
      } catch {
        report.runtimeUnavailable = true;
      }
    }
    await browser?.close().catch(() => {});
    if (host?.pid && host.exitCode === null) host.kill();
    fs.writeFileSync(path.join(root, 'trace.json'), JSON.stringify(report, null, 2));
  }
  console.log('PASS: save, disk readback, reopen, no execution on save');
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });
