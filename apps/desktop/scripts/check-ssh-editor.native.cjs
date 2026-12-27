// Windows: start the desktop Vite server, build the Tauri debug host, then run
// node scripts/check-ssh-editor.native.cjs from apps/desktop.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { setTimeout: delay } = require('node:timers/promises');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

const exe = path.resolve(__dirname, '../src-tauri/target/debug/deepagent-desktop.exe');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'deepagent-ssh-editor-'));
const data = path.join(root, 'data');
const profile = path.join(root, 'webview');
const project = path.join(root, 'SshDemo');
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
    if (request.method !== 'POST' || !match || !/^ssh_/.test(match[1])) return;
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

async function testImport() {
  const config = path.join(project, 'config');
  fs.writeFileSync(config, [
    'Host staging', '  HostName staging.example.invalid', '  User deploy',
    'Host analytics', '  HostName db.example.invalid', '  User analyst', '  Port 2222',
    'Host production-europe-west-1-very-long-host-alias-for-testing',
    'Host build', 'Host docs', 'Host sandbox', 'Host monitoring', 'Host backups',
  ].join('\n'));
  await button('导入 OpenSSH 配置').click();
  const panel = page.getByRole('dialog', { name: '导入 OpenSSH 配置' });
  const source = panel.getByLabel('配置文件', { exact: true });
  const alias = panel.getByLabel('Host 别名');
  await alias.waitFor();
  await panel.screenshot({ path: path.join(root, 'import-empty.png'), animations:'disabled' });
  const checkRows = async () => {
    const first = await alias.boundingBox();
    const second = await source.boundingBox();
    const browse = await button('选择文件').boundingBox();
    assert.ok(first.y + first.height < second.y);
    assert.equal(first.x, second.x);
    assert.equal(second.y, browse.y);
    assert.ok(second.x + second.width < browse.x);
  };
  await checkRows();
  await source.fill(config);
  await source.press('Enter');
  await panel.getByText('staging.example.invalid').waitFor();
  assert.equal(await alias.inputValue(), 'staging');
  await panel.getByRole('button', { name: 'analytics' }).click();
  const endpoint = panel.getByText('db.example.invalid');
  await endpoint.waitFor();
  const nav = panel.getByRole('navigation');
  assert.ok((await nav.boundingBox()).x < (await endpoint.boundingBox()).x);
  assert.equal(await nav.evaluate(el => getComputedStyle(el).scrollbarWidth), 'none');
  await panel.screenshot({ path: path.join(root, 'import-preview.png'), animations:'disabled' });
  const session = await page.context().newCDPSession(page);
  await session.send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 650, deviceScaleFactor: 1, mobile: false,
  });
  await page.waitForFunction(() => innerWidth === 390);
  assert.ok(await panel.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
  await checkRows();
  await panel.screenshot({ path: path.join(root, 'import-narrow.png'), animations:'disabled' });
  await session.send('Emulation.clearDeviceMetricsOverride');
  await session.detach();
  await button('应用到表单').click();
  const editor = page.getByRole('dialog', { name:'新建 SSH 连接' });
  assert.equal(await editor.getByLabel('主机地址').inputValue(), 'db.example.invalid');
  assert.equal(await editor.getByLabel('端口', { exact:true }).inputValue(), '2222');
  assert.equal(await editor.getByLabel('用户名').inputValue(), 'analyst');
  assert.equal((await invoke('ssh_list_connections')).length, 0);
  record('import', { applied:true, saved:false });
  await editor.getByRole('button', { name:'取消', exact:true }).last().click();
  await editor.waitFor({state:'hidden'});
}

async function test() {
  await launch();
  await page.reload({ waitUntil: 'domcontentloaded' });
  await button('设置').click();
  await page.locator('[data-menu-item="settings"]').click();
  await page.locator('[data-cat="connections"]').click();
  await page.emulateMedia({ colorScheme:'dark' });
  await testImport();
  await button('新建 SSH 连接').click();
  const dialog=page.getByRole('dialog', {name:'新建 SSH 连接'});
  const action=name=>dialog.getByRole('button',{name,exact:true});
  const tab=name=>dialog.getByRole('tab',{name,exact:true});
  const field=name=>dialog.getByLabel(name,{exact:true}).and(dialog.locator('input'));
  async function expectCleanClose(scenario, close) {
    await close();
    await page.waitForFunction(() => !document.querySelector('[role="dialog"]') ||
      document.querySelector('[role="dialog"] [role="alert"]'));
    assert.equal(await action('放弃更改').isVisible(), false, scenario);
    await dialog.waitFor({ state: 'hidden' });
    await button('新建 SSH 连接').click();
  }
  await tab('私钥').click();
  await tab('密码').click();
  await expectCleanClose('restored authentication', () => action('取消').first().click());
  await field('端口').fill('2222');
  await field('端口').fill('22');
  await expectCleanClose('restored port', () => page.keyboard.press('Escape'));
  await field('密码').fill('demo-only');
  await field('密码').clear();
  await expectCleanClose('erased password', () => action('取消').last().click());
  await action('网络').click();
  await tab('SOCKS5').click();
  await tab('直连').click();
  await dialog.getByRole('switch').click();
  await dialog.getByRole('switch').click();
  await expectCleanClose('restored route', () => action('取消').first().click());
  const nav = dialog.getByRole('navigation');
  const indicator = nav.locator('.ui-active-highlight');
  const checkIndicator = async (name, selector = '.ui-active-highlight') => {
    await page.waitForFunction(({target, selector}) => {
      const item = document.querySelector(`[data-ssh-section="${target}"]`);
      const pill = item.closest('nav').querySelector(selector);
      if (!pill) return false;
      const bounds = pill.getBoundingClientRect();
      return bounds.height > 0 && Math.abs(bounds.top - item.getBoundingClientRect().top) < 1;
    }, {target: name, selector});
  };
  await indicator.waitFor();
  await action('网络').hover();
  await checkIndicator('network', '.ui-hover-highlight');
  await checkIndicator('general');
  assert.equal(await action('常规').getAttribute('aria-current'), 'page');
  await field('主机地址').hover();
  await checkIndicator('general');
  await dialog.locator('svg.lucide-link').first().waitFor();
  for (const colorScheme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme });
    await page.waitForFunction(dark => document.documentElement.classList.contains('dark') === dark, colorScheme === 'dark');
    const inherited = await dialog.evaluate(el => {
      const root = getComputedStyle(document.documentElement);
      const panel = getComputedStyle(el);
      return ['--theme-bg', '--theme-fg', '--theme-sidebar', '--theme-accent', '--theme-border']
        .every(key => root.getPropertyValue(key) && root.getPropertyValue(key) === panel.getPropertyValue(key));
    });
    assert.ok(inherited, 'SSH editor follows the application palette');
    await dialog.screenshot({ path: path.join(root, colorScheme + '.png'), animations: 'disabled' });
  }
  await field('主机地址').fill('studio.example.invalid');
  await action('取消').first().click();
  await action('继续编辑').click();
  assert.equal(await field('主机地址').inputValue(), 'studio.example.invalid');
  await field('用户名').fill('deploy');
  await field('端口').fill('99999');
  assert.ok(await action('保存').isDisabled());
  await field('端口').fill('2222');
  await field('密码').fill('demo-only');
  await action('显示密码').click();
  assert.equal(await field('密码').getAttribute('type'),'text');
  await action('隐藏密码').click();
  assert.equal(await field('密码').getAttribute('type'),'password');
  await capture('general');
  const session = await page.context().newCDPSession(page);
  await session.send('Emulation.setDeviceMetricsOverride', {
    width: 390, height: 650, deviceScaleFactor: 1, mobile: false,
  });
  await page.waitForFunction(() => innerWidth === 390);
  assert.ok(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
  const footerButton = await action('保存并连接').boundingBox();
  assert.ok(footerButton && footerButton.x >= 0 && footerButton.x + footerButton.width <= 390);
  await capture('narrow');
  await session.send('Emulation.clearDeviceMetricsOverride');
  await session.detach();
  await action('认证选项').click();
  await tab('私钥').click();
  await dialog.getByText('OpenSSH 用户证书（可选）',{exact:true}).waitFor();
  await capture('key');
  await action('网络').click();
  await tab('SOCKS5').click();
  assert.equal(await field('代理端口').inputValue(),'1080');
  await dialog.getByRole('switch').click();
  assert.equal(await dialog.getByRole('tablist').count(),2);
  const pane = dialog.locator('div:has(> fieldset)');
  assert.equal(await pane.evaluate(el => getComputedStyle(el).scrollbarWidth), 'none');
  assert.equal(await nav.evaluate(el => getComputedStyle(el).scrollbarWidth), 'none');
  await pane.hover();
  await page.mouse.wheel(0, 420);
  await page.waitForFunction(() => document.querySelector('[role="dialog"] div:has(> fieldset)').scrollTop > 0);
  await pane.evaluate(el => el.scrollTop = 0);
  await capture('network');
  await dialog.getByRole('switch').click();
  await tab('直连').click();
  await action('转发').click();
  await dialog.getByRole('switch',{name:/X11/}).click();
  await dialog.getByRole('button',{name:/Xauthority/}).waitFor();
  await capture('forward');
  await dialog.getByRole('switch',{name:/X11/}).click();
  await action('身份管理').click();
  await dialog.getByRole('button',{name:/选择文件/}).waitFor();
  await action('常规').click();
  await tab('密码').click();
  assert.equal(await field('密码').inputValue(),'');
  await tab('更多').click();
  await action('保存').click();
  await dialog.waitFor({state:'hidden'});
  const rows=await invoke('ssh_list_connections');
  assert.equal(rows.length,1);
  assert.equal(rows[0].name,'studio.example.invalid');
  assert.equal(rows[0].port,2222);
  assert.equal(rows[0].auth_type,'auto_public_key');
  record('readback',{command:'ssh_list_connections',count:rows.length});
  const editButton = page.locator('[data-settings-category="connections"]').getByRole('button',{name:'编辑',exact:true});
  await editButton.click();
  const edit=page.getByRole('dialog',{name:'编辑 SSH 连接'});
  await edit.getByRole('tab', { name: '密码', exact: true }).click();
  await edit.getByRole('tab', { name: '更多', exact: true }).click();
  await edit.getByRole('button', { name: '取消', exact: true }).first().click();
  await edit.waitFor({ state: 'hidden' });
  await editButton.click();
  await edit.getByLabel(/连接名称/).fill('演示连接');
  await edit.getByRole('button',{name:'保存更改'}).click();
  await edit.waitFor({state:'hidden'});
  assert.equal((await invoke('ssh_list_connections'))[0].name,'演示连接');
  // A loopback peer closes before authentication. Exercise the native
  // connection path without contacting a server or using credentials.
  const peer = require('node:net').createServer(socket => socket.destroy());
  peer.listen(0, '127.0.0.1');
  await once(peer, 'listening');
  try {
    await button('新建 SSH 连接').click();
    await field('主机地址').fill('127.0.0.1');
    await field('用户名').fill('fixture');
    await field('端口').fill(String(peer.address().port));
    await tab('更多').click();
    const accepted = once(peer, 'connection', {signal: AbortSignal.timeout(15000)});
    await action('保存并连接').click();
    await accepted;
    await dialog.waitFor({state:'hidden'});
    const settings = page.locator('[data-settings-category="connections"]:visible');
    await settings.getByText('127.0.0.1',{exact:true}).first().waitFor();
    await settings.getByText('未在线',{exact:true}).first().waitFor();
    assert.equal(await page.locator('[data-active-surface]').first().getAttribute('data-active-surface'), 'settings');
    assert.equal((await invoke('ssh_list_connections')).length, 2);
    await capture('save-connect-settings');
  } finally { peer.close(); }
  report.status='passed';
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
  console.log('PASS SSH editor and native readback');
}
main().catch(error => { console.error(error.stack); process.exitCode = 1; });
