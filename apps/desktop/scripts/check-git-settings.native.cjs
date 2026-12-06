// Opt-in real WebView2/Tauri acceptance. Fixtures must be disposable SDK repositories.
// Uses existing user data; restores registration/selection and closes the debug host.
// Relaunch the ordinary desktop separately after this process exits.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { spawn, execFileSync } = require('node:child_process');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');
const exe = path.resolve(process.argv[2] || '');
const fixtureFile = process.env.DEEPAGENT_GIT_NATIVE_FIXTURE;
const helper = process.env.DEEPAGENT_GIT_NATIVE_HELPER;
assert.equal(process.env.DEEPAGENT_GIT_NATIVE_ACCEPTANCE, '1', 'Explicit native acceptance opt-in required');
assert.ok(fixtureFile && helper, 'Supply fixture JSON and SDK helper executable');
const fixture = JSON.parse(fs.readFileSync(fixtureFile, 'utf8'));
const out = path.dirname(path.resolve(fixtureFile));
const projects = [fixture.root, fixture.other].map(p => path.resolve(p));
for (const project of projects) {
  const relative = path.relative(out, project);
  assert.ok(relative && !relative.startsWith('..') && !path.isAbsolute(relative), 'Fixtures must stay inside acceptance output');
}
const port = Number(process.env.DEEPAGENT_GIT_NATIVE_PORT || 9223);
const key = 'deepagent.git.settings.project.v1';
const verifyCandidates = process.env.DEEPAGENT_GIT_NATIVE_VERIFY === '1';
const result = { checks: [], pageErrors: [], cleanupErrors: [], ipc: {} };
let app, browser, page, saved, registered = [];
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
async function until(fn, timeout = 30000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) { try { const value = await fn(); if (value) return value; } catch {} await wait(100); }
  throw Error('Native acceptance condition timed out');
}
const native = (command, args) => page.evaluate(({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args), { command, args });
const helperRun = mode => JSON.parse(execFileSync(helper, [mode, out], { encoding: 'utf8', windowsHide: true }));
function check(name) { result.checks.push(name); console.log(`PASS ${name}`); }
async function launch() {
  const env = { ...process.env };
  delete env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS;
  env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`;
  app = spawn(exe, [], { cwd: path.dirname(exe), env, windowsHide: true, stdio: 'ignore' });
  await Promise.race([until(() => app.pid), new Promise((_, reject) => app.once('error', reject))]);
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(r => r.ok), 60000);
  browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page = await until(() => browser.contexts().flatMap(c => c.pages()).find(p => /localhost:1420\/$/.test(p.url())), 60000);
  page.on('pageerror', e => result.pageErrors.push(e.message));
  const client = await page.context().newCDPSession(page);
  await client.send('Network.enable');
  client.on('Network.requestWillBeSent', event => {
    const match = event.request.url.match(/^http:\/\/ipc\.localhost\/([^?]+)/);
    if (match && event.request.method === 'POST' && match[1].startsWith('git_')) result.ipc[match[1]] = (result.ipc[match[1]] || 0) + 1;
  });
  await page.locator('.app-navigation-rail').waitFor({ timeout: 90000 });
  await page.waitForFunction(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal((await native('list_active_runs')).length, 0, 'Never restart an active generation');
}
async function shutdown() {
  await browser?.close().catch(() => {}); browser = undefined;
  if (app && app.exitCode === null) { const done = new Promise(resolve => app.once('exit', resolve)); app.kill(); await done; }
  app = undefined;
  await until(() => fetch(`http://127.0.0.1:${port}/json/version`).then(() => false).catch(() => true), 15000);
}
const category = id => page.locator(`[data-settings-category="${id}"]`);
async function selectCategory(id) {
  if (!await page.locator(`[data-cat="${id}"]`).isVisible()) await page.keyboard.press('Control+,');
  if (await page.evaluate(() => localStorage.getItem('deepagent:left-sidebar-open') === 'false')) {
    await page.locator('[data-sidebar-toggle="titlebar"]').click();
  }
  await page.locator(`[data-cat="${id}"]`).click();
  await category(id).waitFor({ state: 'visible' });
}
async function openWorkbench(project) {
  await native('set_active_project', { path: project });
  await page.reload(); await page.locator('.app-navigation-rail').waitFor();
  if (await page.locator('[data-cat="git"]').isVisible()) await page.getByRole('button', { name: '返回应用', exact: true }).click();
  await page.getByRole('button', { name: '新对话', exact: true }).first().click();
  await page.getByRole('button', { name: 'main', exact: true }).click();
  await page.getByText('打开 Git', { exact: true }).click();
  await page.getByRole('region', { name: 'Git 工作区', exact: true }).waitFor();
  const layout = await workbench().evaluate(el => {
    const rect = el.getBoundingClientRect();
    return { x: rect.x, y: rect.y, width: rect.width, height: rect.height, viewport: [innerWidth, innerHeight], position: getComputedStyle(el).position, transform: getComputedStyle(el).transform };
  });
  console.log('Git workbench layout:', JSON.stringify(layout));
  assert.ok(layout.x >= 0 && layout.y >= 0 && layout.x + layout.width <= layout.viewport[0] + 1 && layout.y + layout.height <= layout.viewport[1] + 1, 'Git workbench must fit the visible viewport');
}
const workbench = () => page.getByRole('region', { name: 'Git 工作区', exact: true });
async function openResults() {
  await workbench().getByRole('button', { name: '任务成果', exact: true }).click();
  await integration().waitFor();
  await integration().getByRole('button', { name: '恢复与清理', exact: true }).click();
}
const queue = () => native('git_integration_list', { path: projects[0] });
const integration = () => workbench().getByRole('region', { name: 'Git 合并与恢复' });
const row = index => integration().locator(':scope > .divide-y > .py-3').nth(index);
const action = (id, action, reviewedRevision = null) => native('git_integration_action', { path: projects[0], id, action, reviewedRevision });
async function prepare(index) {
  const before = (await queue())[index];
  await row(index).getByRole('button', { name: /^(生成候选|重新生成)$/ }).click();
  await until(async () => {
    const after = (await queue())[index];
    return after.attempts.length > before.attempts.length && after.state !== 'preparing';
  });
}
async function review(index) {
  await row(index).getByRole('button', { name: '审阅', exact: true }).click();
  const dialog = page.getByRole('dialog').filter({ has: page.getByRole('heading', { name: '审阅合并候选', exact: true }) });
  await dialog.waitFor(); return dialog;
}
async function verify(index) {
  const previousRun = (await queue())[index].verification?.run_id;
  await row(index).getByRole('button', { name: /^(重新验证|验证候选)$/ }).click();
  let settled;
  await until(async () => {
    const approval = integration().locator('.approval-card');
    if (await approval.isVisible()) await approval.getByRole('button', { name: '允许一次', exact: true }).click();
    const current = (await queue())[index];
    if (current.verification?.run_id !== previousRun && ['passed', 'failed', 'cancelled'].includes(current.verification?.status)) {
      settled = current;
      return true;
    }
    return false;
  }, 90000);
  if (settled.verification.status !== 'passed') {
    const events = await native('run_events', { runId: settled.verification.run_id, afterSequence: null });
    fs.writeFileSync(path.join(out, 'validation-failure.json'), JSON.stringify({ entry: settled, events }, null, 2));
  }
  assert.equal(settled.verification.status, 'passed', 'Candidate validation must pass; inspect validation-failure.json');
  assert.equal(settled.state, 'prepared');
  await until(() => row(index).getByRole('button', { name: '审阅', exact: true }).isEnabled());
}
async function main() {
  assert.equal(helperRun('inspect').head, fixture.baseline.revision, 'Use a fresh fixture');
  try {
    await launch();
    saved = { active: await native('active_project'), selection: await page.evaluate(key => localStorage.getItem(key), key), sidebar: await page.evaluate(() => localStorage.getItem('deepagent:left-sidebar-open')) };
    const existing = await native('list_projects');
    for (const project of projects) {
      assert.ok(!existing.some(p => path.resolve(p.path) === project), 'Never reuse a registered project');
      await native('add_project', { path: project }); registered.push(project);
    }
    await native('set_active_project', { path: saved.active });
    await page.reload(); await page.locator('.app-navigation-rail').waitFor();
    await selectCategory('git');
    assert.equal(await page.locator('[data-cat="worktree"]').count(), 0);
    await category('git').getByRole('textbox', { name: 'Git 用户名称', exact: true }).waitFor();
    assert.equal(await category('git').getByRole('button', { name: 'Git 项目', exact: true }).count(), 0);
    assert.equal(await category('git').getByRole('button', { name: '生成候选', exact: true }).count(), 0);
    check('settings expose global identity and preferences without repository/worktree operations');
    await openWorkbench(projects[1]);
    await workbench().getByRole('button', { name: '仓库配置', exact: true }).click();
    await workbench().getByLabel('Git 用户名称', { exact: true }).fill('P3 Fixture Edited');
    await workbench().getByRole('button', { name: '保存身份', exact: true }).click();
    await until(async () => (await native('git_connection_settings', { path: projects[1] })).name === 'P3 Fixture Edited');
    await openWorkbench(projects[1]);
    await workbench().getByRole('button', { name: '仓库配置', exact: true }).click();
    await until(async () => (await workbench().getByLabel('Git 用户名称', { exact: true }).inputValue()) === 'P3 Fixture Edited');
    check('repository identity persists in the Git workbench');
    await openWorkbench(projects[0]); await openResults();
    const outputs = ['agent-a', 'agent-b', 'agent-conflict'];
    for (const name of outputs) await action(fixture.outputs[name].revision, 'queue');
    const original = await queue(); assert.equal(original.length, 3);
    assert.ok(original.every(entry => entry.frozen?.branch === 'refs/heads/main'));
    await action(fixture.outputs['agent-a'].revision, 'queue'); assert.equal((await queue()).length, 3);
    await integration().getByRole('button', { name: '刷新', exact: true }).click();
    await until(() => row(2).isVisible());
    assert.equal(await row(1).getByRole('button', { name: '生成候选', exact: true }).count(), 0);
    check('real IPC queue freezes main and rejects duplicate delivery and out-of-order preparation');
    helperRun('source-edit'); helperRun('other');
    await prepare(0); assert.equal((await queue())[0].state, 'blocked');
    assert.match((await queue())[0].error, /branch changed/);
    helperRun('main'); await prepare(0); assert.equal((await queue())[0].state, 'prepared');
    let dialog = await review(0);
    assert.ok((await dialog.innerText()).includes('+agent-a'));
    assert.ok(!(await dialog.innerText()).includes('later source edits'));
    await dialog.getByRole('button', { name: '取消', exact: true }).click();
    assert.equal(helperRun('inspect').head, fixture.baseline.revision);
    check('branch mismatch blocks; exact frozen output survives changed source and deleted source reference; cancel preserves HEAD');
    let stages = (await queue())[0].history;
    assert.deepEqual(stages.map(stage => stage.phase), ['queued', 'preparing', 'blocked', 'preparing', 'prepared']);
    assert.ok(stages.every((stage, i) => stage.sequence === i + 1 && Number.isFinite(stage.at)));
    await row(0).getByRole('button', { name: '阶段记录', exact: true }).click();
    const historyDialog = page.getByRole('dialog', { name: '交付阶段', exact: true });
    await historyDialog.waitFor();
    assert.equal(await historyDialog.locator('li').count(), stages.length);
    await page.screenshot({ path: path.join(out, 'stages.png') });
    await page.keyboard.press('Escape');
    assert.ok(await workbench().isVisible(), 'Closing a stage dialog must keep the Git workbench open');
    check('native queue records ordered delivery stages and renders the actual persisted stage history');
    if (verifyCandidates) {
      await verify(0);
      const verified = (await queue())[0];
      assert.equal(verified.verification.revision, verified.candidate.revision);
      assert.equal(helperRun('inspect').head, fixture.baseline.revision);
      assert.ok(verified.verification.checks.length > 0);
      const events = await native('run_events', { runId: verified.verification.run_id, afterSequence: null });
      assert.ok(events.some(event => event.event_type === 'tool_completed'));
      assert.ok(!events.some(event => event.event_type === 'model_request_started'));
      stages = verified.history;
      await page.screenshot({ path: path.join(out, 'verified.png') });
      check('desktop validation runs the actual candidate build through the kernel and preserves main without a model call');
    }
    const candidate = (await queue())[0].candidate.revision;
    await page.screenshot({ path: path.join(out, 'prepared.png') });
    await shutdown(); await launch();
    await openWorkbench(projects[0]); await openResults();
    assert.equal((await queue())[0].candidate.revision, candidate);
    assert.deepEqual((await queue())[0].history, stages);
    await row(0).getByText('待审阅', { exact: true }).waitFor();
    assert.equal(await native('active_project'), projects[0]);
    check('real application restart preserves selected project, queue, frozen outputs and exact candidate');
    helperRun('advance');
    dialog = await review(0); await dialog.getByRole('button', { name: '确认合并此版本', exact: true }).click();
    await until(async () => (await queue())[0].state === 'stale');
    assert.equal(helperRun('inspect').content, 'first\n1\n2\n3\n4\n5\n6\nlast\n');
    await dialog.getByRole('button', { name: '取消', exact: true }).click();
    check('a changed target HEAD refuses the reviewed candidate without overwriting main');
    await prepare(0);
    if (verifyCandidates) await verify(0);
    dialog = await review(0);
    await dialog.getByRole('button', { name: '确认合并此版本', exact: true }).click();
    await until(async () => (await queue())[0].state === 'merged');
    await prepare(1); dialog = await review(1);
    await dialog.getByRole('button', { name: '确认合并此版本', exact: true }).click();
    await until(async () => (await queue())[1].state === 'merged');
    let actual = helperRun('inspect');
    assert.equal(actual.content, 'agent-a\n1\n2\n3\n4\n5\n6\nagent-b\n');
    assert.equal(actual.mainOnly, 'keep newer main commit\n');
    assert.equal(fs.readFileSync(path.join(fixture.outputs['agent-a'].source, 'shared.txt'), 'utf8'), 'later source edits are not part of delivery\n');
    assert.equal(fs.readFileSync(path.join(fixture.outputs['agent-b'].source, 'shared.txt'), 'utf8'), 'first\n1\n2\n3\n4\n5\n6\nagent-b\n');
    check('serial three-way delivery preserves both edits to the same file and newer main files');
    const delivered = (await queue()).slice(0, 2);
    assert.ok(delivered.every(entry => entry.history.at(-1).phase === 'merged'));
    if (verifyCandidates) {
      assert.equal(delivered[0].verification.status, 'passed');
      assert.equal(delivered[1].verification, null);
    } else assert.ok(delivered.every(entry => entry.verification === null && !entry.verification_required));
    check('manual review stays explicitly unverified and records the final merge stage');
    await prepare(2); const blocked = (await queue())[2];
    assert.equal(blocked.state, 'blocked'); assert.match(blocked.error, /shared.txt/);
    assert.equal(helperRun('inspect').head, actual.head);
    for (const output of Object.values(fixture.outputs)) assert.ok(fs.existsSync(output.source));
    await page.screenshot({ path: path.join(out, 'conflict.png') });
    assert.deepEqual(result.pageErrors, []);
    check('same-position conflict blocks the queue, retains both sources and leaves main unchanged');
    result.native = true; result.binary = { path: exe, modified: fs.statSync(exe).mtime.toISOString() };
    result.queue = (await queue()).map(row => ({ id: row.id, state: row.state, target: row.frozen.branch }));
    result.final = actual;
  } catch (error) {
    if (page) {
      await page.screenshot({ path: path.join(out, 'failure.png') }).catch(() => {});
      result.visibleDialogs = await page.getByRole('dialog').count().catch(() => 0);
    }
    throw error;
  } finally {
    if (page && saved) {
      for (const project of registered) {
        try { await native('remove_project', { path: project }); } catch (e) { result.cleanupErrors.push(String(e)); }
      }
      try { await native('set_active_project', { path: saved.active }); } catch (e) { result.cleanupErrors.push(String(e)); }
      try { await page.evaluate(({ key, value }) => value === null ? localStorage.removeItem(key) : localStorage.setItem(key, value), { key, value: saved.selection }); }
      catch (e) { result.cleanupErrors.push(String(e)); }
      try { await page.evaluate(value => value === null ? localStorage.removeItem('deepagent:left-sidebar-open') : localStorage.setItem('deepagent:left-sidebar-open', value), saved.sidebar); }
      catch (e) { result.cleanupErrors.push(String(e)); }
    }
    try { await shutdown(); } catch (e) { result.cleanupErrors.push(String(e)); }
    fs.writeFileSync(path.join(out, 'result.json'), JSON.stringify(result, null, 2));
  }
  assert.deepEqual(result.cleanupErrors, []);
  console.log(JSON.stringify({ passed: result.checks.length, pageErrors: result.pageErrors, cleanupErrors: result.cleanupErrors }));
}
main().catch(error => { result.failure = String(error.stack || error); fs.writeFileSync(path.join(out, 'result.json'), JSON.stringify(result, null, 2)); console.error(error); process.exitCode = 1; });
