// Real main WebView and existing user database. No conversations or model calls.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');
const output = path.resolve(__dirname, '../target/agent-cli');
fs.mkdirSync(output, {recursive: true});
let auditBrowser;

async function main() {
  const browser = auditBrowser = await chromium.connectOverCDP(process.env.DESKTOP_AUDIT_CDP || 'http://127.0.0.1:9223');
  const page = browser.contexts().flatMap(context => context.pages()).find(page => /localhost:1420\/$/.test(page.url()));
  assert.ok(page, 'existing native main WebView');
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.locator('.app-navigation-rail').waitFor({timeout:120000});
  const invoke = (command, args) => page.evaluate(({command,args}) => window.__TAURI__.core.invoke(command,args), {command,args});
  const before = await invoke('agent_cli_status');
  let sidebarWasClosed = false;
  const openSettings = async () => {
    await page.keyboard.press('Escape'); await page.keyboard.press('Control+,'); await page.locator('[data-settings-viewport]:visible').waitFor();
    const bounds = await page.locator('[data-cat="general"]').boundingBox();
    if (bounds && bounds.x < 56) {
      sidebarWasClosed = true;
      await page.locator('[data-sidebar-toggle="titlebar"]').click();
      await page.waitForFunction(()=>document.querySelector('[data-cat="general"]').getBoundingClientRect().x>=56);
    }
  };
  const openPlugins = async () => {
    await page.keyboard.press('Escape'); await page.locator('[data-nav="other"]').click();
    await page.locator('[data-nav-surface="plugins"]').click();
    await page.getByPlaceholder('搜索插件、能力或来源').waitFor();
  };
  if (process.env.AGENT_CLI_AUDIT_PHASE === 'reopen') {
    const saved = JSON.parse(fs.readFileSync(path.join(output, 'before-restart.json'), 'utf8'));
    assert.equal(before.plugin_enabled, true);
    assert.equal(before.entries.find(entry => entry.id === 'codex').enabled, saved.codexEnabled);
    await openSettings(); await page.locator('[data-cat="subagents"]').click();
    await page.locator('[data-agent-cli-settings]').waitFor();
    assert.equal(await page.locator('[data-agent-cli]').count(), before.entries.length);
    assert.ok(before.entries.some(entry => entry.installations.length), 'persisted discoveries immediately available');
    await page.screenshot({path:path.join(output,'reopened.png')});
    await invoke('agent_cli_set_enabled', {id:'codex',enabled:saved.originalCodexEnabled});
    await openPlugins();
    await page.getByRole('switch',{name:'禁用 子代理管理',exact:true}).first().click();
    await page.waitForFunction(async()=>!(await window.__TAURI__.core.invoke('agent_cli_status')).plugin_enabled);
    await openSettings();
    await page.locator('[data-cat="subagents"]').waitFor({state:'detached'});
    await assert.rejects(invoke('agent_cli_refresh'));
    if (saved.sidebarWasClosed) await page.locator('[data-sidebar-toggle="titlebar"]').click();
    fs.writeFileSync(path.join(output,'reopen-result.json'),JSON.stringify({persisted:true,disabledGate:true,errors},null,2));
    assert.deepEqual(errors,[]); await browser.close(); return;
  }
  assert.equal(before.plugin_enabled,false,'manager starts disabled');
  assert.ok(before.entries.every(entry=>!entry.enabled),'every CLI starts disabled');
  await openSettings();
  assert.equal(await page.locator('[data-cat="subagents"]').count(),0);
  await openPlugins();
  await page.getByRole('switch',{name:'启用 子代理管理',exact:true}).first().click();
  await openSettings();
  await page.locator('[data-cat="subagents"]').waitFor();
  await page.locator('[data-cat="subagents"]').click();
  const panel=page.locator('[data-agent-cli-settings]'); await panel.waitFor();
  assert.equal(await panel.locator('[data-agent-cli]').count(),before.entries.length);
  await page.waitForFunction(async()=>!(await window.__TAURI__.core.invoke('agent_cli_status')).refreshing,null,{timeout:40000});
  const discovered=await invoke('agent_cli_status');
  assert.ok(discovered.entries.every(entry=>!entry.enabled),'discovery does not enable any CLI');
  await panel.getByRole('textbox',{name:'搜索子代理'}).fill('codex');
  assert.equal(await panel.locator('[data-agent-cli]').count(),1);
  await panel.getByRole('textbox',{name:'搜索子代理'}).fill('');
  await panel.getByRole('tab',{name:'已启用',exact:true}).click();
  assert.equal(await panel.locator('[data-agent-cli]').count(),0);
  await panel.getByRole('tab',{name:'全部',exact:true}).click();
  await panel.getByRole('switch',{name:'启用 Codex',exact:true}).click();
  await page.waitForFunction(async()=>(await window.__TAURI__.core.invoke('agent_cli_status')).entries.find(entry=>entry.id==='codex').enabled);
  await page.evaluate(()=>{
    window.__agentCliAuditCounts={};
    const original=window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke=function(command,args,...rest){
      if(command.startsWith('agent_cli_'))window.__agentCliAuditCounts[command]=(window.__agentCliAuditCounts[command]||0)+1;
      return original.call(this,command,args,...rest);
    };
  });
  await page.waitForTimeout(200);
  await page.evaluate(()=>window.__agentCliAuditCounts={});
  for(let index=0;index<3;index++){
    await page.locator('[data-cat="general"]').click();
    await page.locator('[data-cat="subagents"]').click(); await panel.waitFor();
  }
  const navigation=await page.evaluate(()=>window.__agentCliAuditCounts);
  assert.equal(navigation.agent_cli_refresh||0,0);
  assert.equal(navigation.agent_cli_status||0,0,'retained settings do not requery on navigation');
  const oldChecked=discovered.checked_at;
  await panel.getByRole('button',{name:'刷新状态',exact:true}).click();
  await panel.getByRole('button',{name:'刷新状态',exact:true}).waitFor({timeout:40000});
  const refreshed=await invoke('agent_cli_status');
  assert.ok(refreshed.checked_at>oldChecked);
  const client=await page.context().newCDPSession(page);
  await client.send('Emulation.setDeviceMetricsOverride',{width:1280,height:800,deviceScaleFactor:1,mobile:false});
  await page.screenshot({path:path.join(output,'catalog.png')});
  await client.send('Emulation.clearDeviceMetricsOverride'); await client.detach();
  fs.writeFileSync(path.join(output,'before-restart.json'),JSON.stringify({codexEnabled:true,originalCodexEnabled:false,sidebarWasClosed}));
  fs.writeFileSync(path.join(output,'result.json'),JSON.stringify({entries:refreshed.entries.length,
    discovered:refreshed.entries.map(entry=>({name:entry.name,instances:entry.installations.length})),navigation,
    manualRefreshUpdated:true,errors},null,2));
  assert.deepEqual(errors,[]); await browser.close();
}
main().catch(async error=>{console.error(error);await auditBrowser?.close().catch(()=>{});process.exitCode=1;});
