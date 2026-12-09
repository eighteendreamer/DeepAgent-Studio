// Real Tauri process: stream cancellation, durable projection, cold UI recovery.
// Uses only a loopback fixture and a fresh data root; no saved credentials.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { createServer } = require('node:http');
const { spawn } = require('node:child_process');
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');
const exe = path.resolve(process.argv[2]);
const root = path.resolve(process.env.DEEPAGENT_TEST_OUTPUT || 'target/partial-recovery-native');
fs.mkdirSync(root, { recursive: true });
const data = fs.mkdtempSync(path.join(root, 'fixture-data-'));
const port = Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16479);
const model = 'partial-recovery-fixture';
const partial = 'P5_PARTIAL_RECOVERY_BEGIN ' + 'cancelled text 中文 evidence '.repeat(160) + ' P5_PARTIAL_RECOVERY_END';
let app, browser, page, session, runId, mainCalls = 0, fixtureError;
let sequence = 0;
const pageErrors = [];
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
async function until(fn, timeout = 60000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) { const value = await fn(); if (value) return value; await wait(100); }
  throw Error('Native partial-recovery condition timed out');
}
function event(type, fields) { return `event: ${type}\ndata: ${JSON.stringify({ type, sequence_number: sequence++, ...fields })}\n\n`; }
function start(text) {
  const item = { id: 'msg_fixture', type: 'message', role: 'assistant', status: 'in_progress', content: [] };
  return event('response.created', { response: { id: 'resp_fixture', object: 'response', created_at: 1, model, status: 'in_progress', output: [] } }) +
    event('response.output_item.added', { output_index: 0, item }) +
    event('response.content_part.added', { output_index: 0, content_index: 0, item_id: item.id, part: { type: 'output_text', text: '', annotations: [] } }) +
    event('response.output_text.delta', { output_index: 0, content_index: 0, item_id: item.id, delta: text });
}
const server = createServer(async (req, res) => {
  try {
    if (req.url === '/v1/models') { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ data: [{ id: model, object: 'model' }] })); return; }
    if (req.url !== '/v1/responses') { req.resume(); res.writeHead(404).end('{}'); return; }
    const chunks = []; for await (const chunk of req) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks));
    res.setHeader('content-type', 'text/event-stream');
    if (body.tools?.length) { mainCalls++; res.write(start(partial)); return; }
    const text = 'P5 recovery fixture';
    const item = { id: 'msg_fixture', type: 'message', role: 'assistant', status: 'completed', content: [{ type: 'output_text', text, annotations: [] }] };
    res.end(start(text) + event('response.output_item.done', { output_index: 0, item }) + event('response.completed', { response: { id: 'resp_fixture', object: 'response', created_at: 1, model, status: 'completed', output: [item], usage: { input_tokens: 40, output_tokens: 8, total_tokens: 48 } } }));
  } catch (error) { fixtureError = error; res.destroy(); }
});
const invoke = (command, args) => page.evaluate(({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args), { command, args });
async function launch() {
  app = spawn(exe, [], { cwd: path.dirname(exe), env: { ...process.env, DEEPAGENT_DATA_ROOT: data, WEBVIEW2_USER_DATA_FOLDER: path.join(data, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, windowsHide: true, stdio: 'ignore' });
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(r => r.ok).catch(() => false));
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page = await until(() => browser.contexts().flatMap(c => c.pages()).find(p => /(?:tauri\.localhost|localhost:1420|127\.0\.0\.1:1420)\//.test(p.url()) && !/splash|pet/.test(p.url())));
  page.on('pageerror', error => pageErrors.push(error.message));
  await page.waitForFunction(() => !!window.__TAURI_INTERNALS__?.invoke);
}
async function shutdown() {
  await browser?.close().catch(() => {}); browser = undefined;
  if (app && app.exitCode === null) { const exited = new Promise(resolve => app.once('exit', resolve)); app.kill(); await exited; }
  app = undefined;
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(() => false).catch(() => true), 15000);
}
function assistantText(detail) {
  const messages = detail.conversation.filter(message => message.role === 'assistant');
  assert.equal(messages.length, 1, 'cancel/recovery must not duplicate assistant turns');
  return messages[0].parts.filter(part => part.kind === 'text').map(part => part.text).join('');
}
async function main() {
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  try {
    await launch();
    const endpoint = `http://127.0.0.1:${server.address().port}/v1`;
    const provider = await invoke('harness_provider_save', { provider: { channel: 'P5 recovery fixture', logo: '', modelUrl: endpoint, protocol: 'responses', balanceKind: 'none', enabled: true, apiKey: 'fixture-key' } });
    const key = { providerId: provider.id, modelName: model };
    await invoke('harness_models_fetch', { providerId: provider.id });
    await invoke('harness_model_set_active', { ...key, active: true });
    await invoke('harness_model_select', key);
    await invoke('set_tool_search_mode', { mode: 'disabled' });
    await page.evaluate(() => localStorage.setItem('onboarding_complete', '1'));
    await page.reload();
    const editor = page.locator('.composer-textarea');
    await editor.waitFor({ timeout: 60000 });
    await editor.fill('p5-partial-recovery-run: respond until cancelled'); await editor.press('Enter');
    await page.getByText(partial, { exact: true }).waitFor({ timeout: 60000 });
    const run = (await invoke('list_active_runs'))[0];
    assert(run); session = run.session_id; runId = run.run_id;
    await page.getByRole('button', { name: /^(停止|Stop)$/, exact: true }).click();
    await until(async () => (await invoke('list_active_runs')).every(r => r.run_id !== runId));
    const before = await invoke('session_detail', { sessionId: session });
    assert.equal(assistantText(before), partial);
    const terminal = (await invoke('run_events', { runId })).filter(e => e.event_type === 'run_terminal');
    assert.equal(terminal.length, 1); assert.equal(terminal[0].data.kind, 'cancelled');
    await shutdown(); await launch();
    const after = await invoke('session_detail', { sessionId: session });
    assert.equal(assistantText(after), partial);
    const row = page.locator(`.sidebar-session-row[data-session-id="${session}"]`);
    await row.waitFor({ timeout: 60000 }); await row.click();
    await page.getByText(partial, { exact: true }).waitFor({ timeout: 30000 });
    assert.equal(mainCalls, 1, 'reopening history cannot resend the model request');
    assert.equal(fixtureError, undefined); assert.deepEqual(pageErrors, []);
    fs.writeFileSync(path.join(root, 'evidence.json'), JSON.stringify({ cancelled: true, coldProcessRestart: true, exactTextMatch: true, partialChars: partial.length, mainCalls, terminalCount: terminal.length, pageErrors }, null, 2));
    console.log(`PASS cancellation and cold recovery: ${partial.length} characters match exactly; one request and one terminal`);
  } finally { await shutdown(); server.closeAllConnections(); await new Promise(resolve => server.close(resolve)); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
