// Opt-in native acceptance with existing user data. No model request or SSH probe.
// Temporary pin/shortcut/debug changes are restored in finally.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
async function main(){
 const out=path.resolve(__dirname,'../target/live-navigation');fs.mkdirSync(out,{recursive:true});
 const browser=await chromium.connectOverCDP(process.env.DESKTOP_AUDIT_CDP||'http://127.0.0.1:9223');
 const page=browser.contexts().flatMap(c=>c.pages()).find(p=>/localhost:1420\/$/.test(p.url()));assert.ok(page);
 const client=await page.context().newCDPSession(page);await client.send('Network.enable');
 const calls=[],pending=new Map(),errors=[],result={};let saved,chosen;
 client.on('Network.requestWillBeSent',e=>{const match=e.request.url.match(/^http:\/\/ipc\.localhost\/([^?]+)/);if(match&&e.request.method==='POST'){const row={command:decodeURIComponent(match[1]),at:Date.now()};calls.push(row);pending.set(e.requestId,row)}});
 client.on('Network.loadingFinished',e=>{const row=pending.get(e.requestId);if(row)row.ms=Date.now()-row.at});
 page.on('pageerror',e=>errors.push(e.message));
 const native=(command,args)=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});
 const frames=()=>page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
 const category=id=>page.locator(`[data-settings-category="${id}"]`);
 const select=async id=>{await page.locator(`[data-cat="${id}"]`).click();await category(id).waitFor({state:'visible',timeout:30000});await frames()};
 try{
  await page.reload();await page.locator('.app-navigation-rail').waitFor({timeout:120000});
  saved=await page.evaluate(()=>({shortcuts:localStorage.getItem('deepagent.keyboard-shortcuts.v1'),debug:localStorage.getItem('deepagent:project-map-debug-button-visible'),debugEnabled:localStorage.getItem('deepagent:project-map-debug')}));
  await page.keyboard.press('Escape');await page.keyboard.press('Control+,');
  await select('project_map_debug');const toggle=category('project_map_debug').getByRole('switch',{name:'显示面板 Debug 按钮'});
  const prior=await toggle.getAttribute('aria-checked');await toggle.click();await page.waitForTimeout(400);
  assert.notEqual(await toggle.getAttribute('aria-checked'),prior);
  result.switchGeometry=await toggle.evaluate(n=>{const a=n.querySelector('span').getBoundingClientRect(),b=n.querySelector('span').firstElementChild.getBoundingClientRect();return {trackWidth:a.width,thumbWidth:b.width,inside:b.left>=a.left&&b.right<=a.right}});assert.ok(result.switchGeometry.inside);
  await page.screenshot({path:path.join(out,'switch.png')});await toggle.click();await page.waitForTimeout(400);
  await select('shortcuts');const shortcut=category('shortcuts').locator('[data-shortcut-command="openBrowserTab"]');await shortcut.waitFor();
  const recorder=shortcut.getByRole('button').first();assert.ok(await recorder.isEnabled());await recorder.click();await page.keyboard.press('Control+Alt+T');
  await page.waitForFunction(()=>JSON.parse(localStorage.getItem('deepagent.keyboard-shortcuts.v1')||'{}').openBrowserTab?.[0]==='mod+alt+t');result.shortcutEditable=true;
  assert.equal(await category('shortcuts').locator('[disabled]').count(),0);await page.screenshot({path:path.join(out,'shortcuts.png')});
  const snapshots=await page.evaluate(async()=>{const api=await import('/src/api.ts');const q=await import('/src/queryDispatcher.ts');q.invoke.invalidate();await api.getSettings();const at=performance.now();for(let i=0;i<20;i++)await api.getSettings();return {repeated20Ms:performance.now()-at}});
  result.localSnapshots=snapshots;
  await select('connections');await page.evaluate(async()=>{const api=await import('/src/api.ts');await api.sshListConnections()});
  result.connectionErrorLines=await category('connections').locator('.text-red-500').count();assert.equal(result.connectionErrorLines,0);
  await select('models');await page.evaluate(async()=>{const api=await import('/src/harnessModelsApi.ts');const providers=await api.listHarnessProviders();await Promise.all(providers.map(p=>api.listHarnessModels(p.id)))});await page.waitForTimeout(150);
  const before=calls.length,at=Date.now();
  for(let i=0;i<3;i++){await select('connections');await select('project_map_debug');await select('models')}
  result.settingsRoundTrips={ms:Date.now()-at,reads:calls.slice(before).filter(c=>['get_settings','ssh_list_connections','harness_providers_list','harness_models_list'].includes(c.command))};assert.equal(result.settingsRoundTrips.reads.length,0);
  await page.getByRole('button',{name:'返回应用',exact:true}).click();
  const sessions=await native('list_sessions');chosen=sessions.find(s=>s.pinned)||sessions[0];assert.ok(chosen);
  const row=page.locator(`[data-session-id="${chosen.id}"]`).first();await row.waitFor();await row.locator('.sidebar-session-trigger').click();await page.waitForTimeout(300);
  const pin=row.getByRole('button',{name:chosen.pinned?'取消置顶':'置顶',exact:true});await row.hover();
  await pin.evaluate(button=>button.addEventListener('click',()=>{const at=performance.now();requestAnimationFrame(()=>{window.__pinPaintMs=performance.now()-at})},{once:true}));
  const beforePin=calls.length,pinAt=Date.now();await pin.click();await row.getByRole('button',{name:chosen.pinned?'置顶':'取消置顶',exact:true}).waitFor();
  result.pinAutomationMs=Date.now()-pinAt;result.pinPaintMs=await page.evaluate(()=>window.__pinPaintMs);await page.waitForTimeout(250);
  result.pinNativeCalls=calls.slice(beforePin).map(c=>c.command);assert.ok(result.pinNativeCalls.includes('set_session_pinned'));assert.ok(!result.pinNativeCalls.some(c=>['list_sessions','list_projects'].includes(c)));
  await row.hover();await row.getByRole('button',{name:chosen.pinned?'置顶':'取消置顶',exact:true}).click();
  await page.locator('.composer-textarea').first().click();await page.keyboard.press('Control+Alt+T');await page.getByRole('textbox',{name:'浏览器地址',exact:true}).waitFor({timeout:30000});result.browserShortcutExecuted=true;
  const beforeHistory=calls.length;await page.keyboard.press('Control+,');await page.getByRole('button',{name:'返回应用',exact:true}).click();await frames();await page.waitForTimeout(300);
  result.historyReturnCalls=calls.slice(beforeHistory).filter(c=>/get_session_detail/.test(c.command)).length;assert.equal(result.historyReturnCalls,0);
  result.errors=errors;assert.equal(errors.length,0);
 }finally{
  result.lastCalls=calls.slice(-30);fs.writeFileSync(path.join(out,'result.json'),JSON.stringify(result,null,2));
  if(chosen)await native('set_session_pinned',{sessionId:chosen.id,pinned:!!chosen.pinned}).catch(()=>{});
  if(saved)await page.evaluate(saved=>{for(const [key,value]of [['deepagent.keyboard-shortcuts.v1',saved.shortcuts],['deepagent:project-map-debug-button-visible',saved.debug],['deepagent:project-map-debug',saved.debugEnabled]]){if(value===null)localStorage.removeItem(key);else localStorage.setItem(key,value)}window.dispatchEvent(new Event('deepagent:keyboard-shortcuts-changed'))},saved).catch(()=>{});
  await client.detach();await page.reload().catch(()=>{});await browser.close();
 }
 console.log(JSON.stringify(result));
}
main().catch(e=>{console.error(e);process.exitCode=1});
