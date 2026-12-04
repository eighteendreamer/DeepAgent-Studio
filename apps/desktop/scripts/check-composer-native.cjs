// Native Tauri acceptance using only a loopback fixture provider and fresh D-disk data.
const { createServer } = require('node:http');
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');
const exe = path.resolve(process.argv[2]);
const root = path.resolve(process.env.DEEPAGENT_TEST_OUTPUT || 'target/composer-native');
fs.mkdirSync(root, { recursive: true });
const data = fs.mkdtempSync(path.join(root, 'fixture-data-'));
const port = Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16475);
const model = 'composer-fixture';
const holds = new Map(), seen = [], errors = [], pageErrors = [];
const queueLayouts = [];
let serial = 0, app, browser, page, session, sessionQueue;
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
async function until(fn, timeout = 30000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) { try { const result = await fn(); if (result) return result; } catch {} await wait(100); }
  throw Error('Timed out waiting for native acceptance condition');
}
function response(text) {
  const id = `resp_${++serial}`;
  const item = { type: 'message', role: 'assistant', id: `msg_${serial}`, status: 'completed', content: [{ type: 'output_text', text, annotations: [] }] };
  const base = { id, object: 'response', created_at: 1, model };
  return [
    { type: 'response.created', response: { ...base, status: 'in_progress', output: [] } },
    { type: 'response.output_item.added', output_index: 0, item: { ...item, status: 'in_progress', content: [] } },
    { type: 'response.output_item.done', output_index: 0, item },
    { type: 'response.completed', response: { ...base, status: 'completed', output: [item], usage: { input_tokens: 40, output_tokens: 8, total_tokens: 48 } } },
  ].map((event, sequence_number) => `event: ${event.type}\ndata: ${JSON.stringify({ ...event, sequence_number })}\n\n`).join('');
}
const server = createServer(async (req, res) => {
  try {
    if (req.url === '/v1/models') { res.setHeader('Content-Type', 'application/json'); res.end(JSON.stringify({ object: 'list', data: [{ id: model, object: 'model', input_modalities: ['text', 'image'] }] })); return; }
    if (req.url !== '/v1/responses') { req.resume(); res.writeHead(404).end('{}'); return; }
    const parts = []; for await (const chunk of req) parts.push(chunk);
    const body = JSON.parse(Buffer.concat(parts));
    const last = body.input?.filter(item => item.role === 'user').at(-1);
    const rawText = typeof last?.content === 'string' ? last.content : last?.content?.map(item => item.text || '').join('') || '';
    const text = rawText.split('\n')[0]; // The runtime appends its stable message-id line.
    res.setHeader('Content-Type', 'text/event-stream');
    if (!body.tools?.length) { res.end(response('Composer fixture')); return; }
    seen.push(text);
    if (text.startsWith('hold-')) {
      await new Promise(resolve => {
        holds.set(text, () => { if (!res.destroyed) res.end(response(`${text}-done`)); resolve(); });
        res.on('close', () => { holds.delete(text); resolve(); });
      });
      return;
    }
    res.end(response(text.startsWith('x'.repeat(30)) ? 'long-prompt-done' : `${text}-done`));
  } catch (error) { errors.push(String(error)); res.writeHead(500).end('{}'); }
});
const invoke = (command, args) => page.evaluate(({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args), { command, args });
async function launch() {
  app = spawn(exe, [], { cwd: path.dirname(exe), env: { ...process.env, DEEPAGENT_DATA_ROOT: data, WEBVIEW2_USER_DATA_FOLDER: path.join(data, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: 'ignore' });
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(res => res.ok), 60000);
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page = await until(() => browser.contexts().flatMap(context => context.pages()).find(page => /(?:tauri\.localhost|localhost:1420|127\.0\.0\.1:1420)\//.test(page.url()) && !page.url().includes('splash') && !page.url().includes('pet')), 60000);
  page.on('pageerror', error => pageErrors.push(error.message));
  await page.waitForFunction(() => !!window.__TAURI_INTERNALS__?.invoke);
}
async function shutdown() {
  await browser?.close().catch(() => {}); browser = undefined;
  if (app && app.exitCode === null) { const exited = new Promise(resolve => app.once('exit', resolve)); app.kill(); await exited; }
  app = undefined;
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(() => false).catch(() => true), 15000);
}
async function openSession() {
  const row = page.locator(`.sidebar-session-row[data-session-id="${session}"]`);
  await row.waitFor({ timeout: 30000 }); await row.click();
  await page.locator('.composer-textarea').waitFor();
}
async function send(text, button) {
  const editor = page.locator('.composer-textarea');
  await editor.fill(text);
  if (button) await page.getByRole('button', { name: button, exact: true }).click();
  else await editor.press('Enter');
}
async function queue() { return invoke('follow_up_list', { sessionId: session }); }
async function noActive() { return (await invoke('list_active_runs')).every(run => run.session_id !== session); }
server.listen(0, '127.0.0.1', async () => {
  try {
    await launch();
    const endpoint = `http://127.0.0.1:${server.address().port}/v1`;
    await page.evaluate(async ({ endpoint, model }) => {
      const call = (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
      const provider = await call('harness_provider_save', { provider: { channel: 'Composer fixture', logo: '', modelUrl: endpoint, protocol: 'responses', balanceKind: 'none', enabled: true, apiKey: 'fixture-key' } });
      const key = { providerId: provider.id, modelName: model };
      await call('harness_models_fetch', { providerId: provider.id }); await call('harness_model_set_active', { ...key, active: true }); await call('harness_model_select', key);
      await call('set_tool_search_mode', { mode: 'disabled' }); await call('set_active_permission_preset', { preset: 'full_access' });
      await call('desktop_notification_save', { settings: { completion: 'never', permission: false, issue: false } });
      localStorage.setItem('onboarding_complete', '1');
    }, { endpoint, model });
    await page.reload();
    await page.locator('.composer-textarea').waitFor({ timeout: 60000 });
    if (process.env.DEEPAGENT_TEST_EXPECT_OLD_HOST === '1') {
      await send('old-host-normal-message');
      await until(() => seen.includes('old-host-normal-message'));
      await page.getByText('重启应用以启用队列', { exact: true }).waitFor();
      assert.equal(await page.getByRole('region', { name: '待发送消息' }).count(), 0);
      assert.equal(await page.getByText(/Command .* not found/).count(), 0);
      await until(() => page.locator('.composer-send-btn[aria-label="发送"]').isVisible());
      await send('hold-old-host'); await until(() => holds.has('hold-old-host'));
      await page.getByRole('button', { name: '停止', exact: true }).click();
      await until(() => !holds.has('hold-old-host'));
      assert.deepEqual(pageErrors, []);
      await page.screenshot({ path: path.join(root, 'old-host-compatible.png') });
      fs.writeFileSync(path.join(root, 'evidence.json'), JSON.stringify({ actualLegacyExecutable: exe, normalSend: true, stop: true, noMissingCommandToast: true, pageErrors }, null, 2));
      console.log('PASS actual old host: ordinary chat and stop remain usable; unavailable queue has one restart notice');
      return;
    }
    const baseline = await invoke('composer_initialize');
    assert.equal(baseline.protocol_version, 1);
    await send('hold-queue'); await until(() => holds.has('hold-queue'));
    session = (await invoke('list_active_runs'))[0].session_id;
    await send('queued-one', '排队发送');
    await until(async () => (await queue()).items.some(item => item.request.prompt === 'queued-one'));
    await send('queued-two', '排队发送');
    await until(async () => (await queue()).items.length === 2);
    const panel = page.getByRole('region', { name: '待发送消息' });
    const editor = page.locator('.composer-textarea');
    await editor.fill('unsent-draft');
    await panel.getByRole('button', { name: '编辑这条消息', exact: true }).first().click();
    await until(async () => (await editor.inputValue()) === 'queued-one');
    assert.equal(await page.getByRole('dialog').count(), 0);
    assert.equal(await panel.locator('[data-follow-up-id]').count(), 1);
    await editor.fill('cancel-this-edit');
    await page.getByRole('button', { name: '取消编辑', exact: true }).click();
    await until(async () => (await editor.inputValue()) === 'unsent-draft');
    assert.equal((await queue()).items[0].request.prompt, 'queued-one');
    await panel.getByRole('button', { name: '编辑这条消息', exact: true }).first().click();
    await until(async () => (await editor.inputValue()) === 'queued-one');
    await editor.fill('queued-edited');
    const heights = await panel.locator('[data-follow-up-id]').evaluateAll(nodes => nodes.map(node => node.getBoundingClientRect().height));
    assert(heights.every(height => height === 28));
    holds.get('hold-queue')(); await until(noActive);
    assert(!seen.includes('queued-one') && !seen.includes('queued-two'), 'editing must block dispatch even when the predecessor completes');
    await panel.getByRole('button', { name: '暂停队列', exact: true }).click();
    await page.getByRole('button', { name: '发送并回到原位', exact: true }).click();
    await until(async () => (await editor.inputValue()) === 'unsent-draft');
    assert.deepEqual((await queue()).items.map(item => item.request.prompt), ['queued-edited', 'queued-two']);
    await page.screenshot({ path: path.join(root, 'compact-queue.png') });
    await until(async () => (await queue()).paused);
    await page.reload(); await openSession();
    await panel.getByText('queued-edited', { exact: true }).waitFor();
    assert((await queue()).paused);
    assert(!seen.includes('queued-edited'), 'paused queue must not execute');
    await panel.getByRole('button', { name: '继续队列', exact: true }).click();
    await until(() => seen.includes('queued-edited')); await until(async () => !(await queue()).items.length); await until(noActive);
    assert.equal(seen.filter(text => text === 'queued-edited').length, 1);
    assert.equal(seen.filter(text => text === 'queued-two').length, 1);
    assert(seen.indexOf('queued-edited') < seen.indexOf('queued-two'));
    console.log('PASS durable queue, edit, pause, reload and ordered single execution');

    await page.locator('.composer-send-btn[aria-label="发送"]').waitFor();
    await send('hold-capacity'); await until(() => holds.has('hold-capacity'));
    assert.equal((await queue()).items.length, 0, 'sending after completion must start a normal turn, without a stale pending entry');
    await invoke('follow_up_control', { sessionId: session, action: { type: 'pause' } });
    const list = panel.locator('.follow-up-rows');
    const rows = panel.locator('[data-follow-up-id]');
    for (let count = 1; count <= 32; count++) {
      await send(`queued-ui-${count}`, '排队发送');
      await until(async () => (await queue()).items.length === count && await rows.count() === count);
      if ([1, 4, 8, 32].includes(count)) {
        const bounds = await list.evaluate(node => ({ height: node.clientHeight, scrollHeight: node.scrollHeight, width: node.clientWidth, scrollWidth: node.scrollWidth }));
        assert.equal(bounds.height, Math.min(count, 4) * 28); assert.equal(bounds.scrollHeight, count * 28);
        assert(bounds.scrollWidth <= bounds.width + 1, 'the queue must not overflow horizontally');
        queueLayouts.push({ count, ...bounds });
        await panel.screenshot({ path: path.join(root, `queue-${count}.png`) });
      }
      if (count === 8) {
        const parentScroll = () => page.locator('[data-chat-scroll]').evaluateAll(nodes => nodes.map(node => node.scrollTop));
        const beforeScroll = await parentScroll();
        await list.hover(); await page.mouse.wheel(0, 300);
        await until(() => list.evaluate(node => node.scrollTop >= node.scrollHeight - node.clientHeight - 1));
        const eighthVisible = await rows.last().evaluate(node => {
          const row = node.getBoundingClientRect(), box = node.parentElement.getBoundingClientRect();
          return row.top >= box.top - 1 && row.bottom <= box.bottom + 1;
        });
        assert(eighthVisible, 'the eighth queued message must be reachable by real mouse-wheel scrolling');
        assert.deepEqual(await parentScroll(), beforeScroll, 'wheel scrolling must remain inside the queue');
        await panel.screenshot({ path: path.join(root, 'queue-8-scrolled.png') });
      }
    }
    await send('queue-overflow', '排队发送');
    await until(async () => await editor.inputValue() === 'queue-overflow' && await page.locator('.composer-send-btn').isEnabled());
    assert.equal((await queue()).items.length, 32);
    await page.getByText(/pending input queue is full/).first().waitFor();
    const middleId = (await queue()).items[15].request.id;
    await rows.nth(15).getByRole('button', { name: '编辑这条消息', exact: true }).click();
    await until(async () => await editor.inputValue() === 'queued-ui-16');
    await editor.fill('edited-ui-middle');
    await page.getByRole('button', { name: '发送并回到原位', exact: true }).click();
    await until(async () => await editor.inputValue() === 'queue-overflow');
    assert.equal((await queue()).items[15].request.id, middleId);
    assert.equal((await queue()).items[15].request.prompt, 'edited-ui-middle');
    await rows.first().getByRole('button', { name: '移除这条消息', exact: true }).click();
    await until(async () => (await queue()).items.length === 31);
    await send('queue-overflow', '排队发送');
    await until(async () => (await queue()).items.length === 32 && await editor.inputValue() === '');
    assert.equal((await queue()).items.at(-1).request.prompt, 'queue-overflow');
    await panel.getByRole('button', { name: '收起待发送消息', exact: true }).click();
    assert.equal(await panel.locator('[data-follow-up-id]').count(), 0);
    await panel.getByRole('button', { name: '展开待发送消息', exact: true }).click();
    const cleanupIds = (await queue()).items.map(item => item.request.id);
    for (const id of cleanupIds) await invoke('follow_up_control', { sessionId: session, action: { type: 'remove', id } });
    holds.get('hold-capacity')(); await until(noActive);
    await invoke('follow_up_control', { sessionId: session, action: { type: 'resume' } });
    assert(!seen.some(text => text.startsWith('queued-ui-') || text === 'edited-ui-middle' || text === 'queue-overflow'));
    console.log('PASS UI submission at 1/4/8/32 items, wheel scrolling, middle edit, capacity rejection, draft retry and collapse');

    await invoke('update_composer_settings', { patch: { long_text_protection: true } });
    await editor.fill('x'.repeat(1000));
    await page.getByRole('status').filter({ hasText: 'Ctrl＋Enter 发送' }).waitFor();
    const before = seen.length; await editor.press('Enter'); assert((await editor.inputValue()).includes('\n')); assert.equal(seen.length, before);
    await editor.press('Control+Enter'); await until(() => seen.length > before); await until(noActive);
    console.log('PASS real composer long-text Enter protection and Ctrl+Enter send');

    await send('hold-guide'); await until(() => holds.has('hold-guide'));
    const oldRun = (await invoke('list_active_runs')).find(run => run.session_id === session).run_id;
    await invoke('update_composer_settings', { patch: { follow_up_behavior: 'guide' } });
    await page.getByRole('button', { name: '引导当前任务', exact: true }).waitFor();
    await send('guided-message', '引导当前任务');
    await until(() => seen.includes('guided-message')); await until(noActive); await until(async () => !(await queue()).items.length);
    const events = await invoke('run_events', { runId: oldRun });
    assert(events.some(event => event.event_type === 'run_terminal' && event.data.kind === 'cancelled'));
    console.log('PASS real guide replacement and predecessor cancellation');

    await send('hold-restart'); await until(() => holds.has('hold-restart'));
    await invoke('update_composer_settings', { patch: { follow_up_behavior: 'queue' } });
    await page.getByRole('button', { name: '排队发送', exact: true }).waitFor();
    await send('after-restart', '排队发送'); await until(async () => (await queue()).items.some(item => item.request.prompt === 'after-restart'));
    await panel.getByRole('button', { name: '编辑这条消息', exact: true }).click();
    await until(async () => (await queue()).items.some(item => item.state === 'editing'));
    await invoke('update_composer_settings', { patch: { follow_up_behavior: 'guide' } });
    await shutdown(); await launch(); await openSession();
    const preferences = await invoke('get_composer_settings');
    assert(preferences.long_text_protection); assert.equal(preferences.follow_up_behavior, 'guide');
    sessionQueue = await queue(); assert(sessionQueue.paused); assert(sessionQueue.items.some(item => item.request.prompt === 'after-restart'));
    assert(sessionQueue.items.some(item => item.state === 'editing' && item.request.prompt === 'after-restart'));
    await until(async () => (await page.locator('.composer-textarea').inputValue()) === 'after-restart');
    assert(!seen.includes('after-restart'), 'restart must not automatically repeat pending work');
    await page.screenshot({ path: path.join(root, 'restarted-queue.png') });
    await page.getByRole('button', { name: /^(设置|Settings)$/ }).click();
    await page.locator('[data-menu-item="settings"]:visible').click(); await page.locator('[data-cat="general"]').click();
    const general = page.locator('[data-settings-category="general"]');
    const toggle = general.getByRole('switch', { name: '长文本使用 Ctrl＋Enter 发送' });
    await until(async () => (await toggle.getAttribute('aria-checked')) === 'true');
    assert.equal(await general.getByRole('button', { name: '引导', exact: true }).getAttribute('aria-pressed'), 'true');
    await page.screenshot({ path: path.join(root, 'restarted-settings.png') });
    assert.deepEqual(errors, []); assert.deepEqual(pageErrors, []);
    fs.writeFileSync(path.join(root, 'evidence.json'), JSON.stringify({ preferences, sessionQueue, seen, pageErrors, queueLayouts, queueCapacity: 32, wheelScroll: true, capacityRejectedDraftRetained: true, middleEditOriginalSlot: true, queueReload: true, longTextKeyboard: true, guideReplacement: true, restartPaused: true, restoredSettingsUi: true, composerEditWithoutDialog: true, editRestoresDraft: true, editBlocksDispatch: true, compactFourRowViewport: true, editingSurvivesRestart: true }, null, 2));
    console.log('PASS process restart: persisted settings restored in real UI; pending work retained and paused');
  } catch (error) {
    console.error(error); console.error('seen:', JSON.stringify(seen));
    if (page) { await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {}); fs.writeFileSync(path.join(root, 'failed-ui.txt'), await page.locator('body').innerText().catch(() => '')); }
    process.exitCode = 1;
  } finally { await shutdown(); server.close(); }
});
