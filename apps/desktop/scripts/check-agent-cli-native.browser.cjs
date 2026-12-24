// Real Tauri WebView + existing database. Each mutation phase is explicit.
// Never logs account data, installs a user-selected executable or sends prompts.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = path.resolve(__dirname, '../target/agent-cli-p4-native');
fs.mkdirSync(output, {recursive:true});
const phase = process.env.CLI_NATIVE_PHASE || 'inspect';
const cliId = process.env.CLI_NATIVE_ID || 'gemini';
const save = (name,value) => fs.writeFileSync(path.join(output,name+'.json'),JSON.stringify(value,null,2));

async function main(){
  const browser=await chromium.connectOverCDP(process.env.DESKTOP_AUDIT_CDP||'http://127.0.0.1:9223');
  try{
    const page=browser.contexts().flatMap(c=>c.pages()).find(p=>/^http:\/\/(localhost|127\.0\.0\.1):1420\/$/.test(p.url()));
    assert(page,'existing native main WebView');
    const errors=[];page.on('pageerror',error=>errors.push(error.message));
    const invoke=(command,args)=>page.evaluate(({command,args})=>window.__TAURI__.core.invoke(command,args),{command,args});
    assert.deepEqual(await invoke('list_active_runs'),[],'no active user runs');
    const initial=await invoke('agent_cli_status');
    assert(initial.plugin_enabled,'manager must already be enabled');
    assert(initial.management_available,'new native management backend is present');
    assert.equal(initial.entries.length,JSON.parse(fs.readFileSync(path.resolve(__dirname,'../../../crates/deepagent-app-core/src/execution/agent_cli/catalog.json'),'utf8')).length);
    await page.locator('.app-navigation-rail').waitFor({timeout:120000});
    await page.keyboard.press('Escape');await page.keyboard.press('Control+,');
    await page.locator('[data-settings-viewport]:visible').waitFor();
    const bounds=await page.locator('[data-cat="general"]').boundingBox();
    if(bounds&&bounds.x<56)await page.locator('[data-sidebar-toggle="titlebar"]').click();
    await page.locator('[data-cat="subagents"]').click();
    const panel=page.locator('[data-agent-cli-settings]');await panel.waitFor();
    assert.equal(await panel.locator('[data-agent-cli]').count(),initial.entries.length);
    const card=panel.locator(`[data-agent-cli="${cliId}"]`);
    const entry=initial.entries.find(entry=>entry.id===cliId);assert(entry);
    if(phase==='inspect'){
      save('initial',initial);
      await page.evaluate(()=>{
        window.__nativeCliOriginal=window.__TAURI_INTERNALS__.invoke;
        window.__nativeCliCounts={};
        window.__TAURI_INTERNALS__.invoke=function(command,...args){
          if(command.startsWith('agent_cli_'))window.__nativeCliCounts[command]=(window.__nativeCliCounts[command]||0)+1;
          return window.__nativeCliOriginal.call(this,command,...args);
        };
      });
      const start=performance.now();
      for(let i=0;i<3;i++){
        await page.locator('[data-cat="general"]').click();await page.locator('[data-cat="subagents"]').click();await panel.waitFor();
      }
      const counts=await page.evaluate(()=>window.__nativeCliCounts);
      await page.evaluate(()=>{window.__TAURI_INTERNALS__.invoke=window.__nativeCliOriginal;});
      assert.equal(counts.agent_cli_refresh||0,0);assert.equal(counts.agent_cli_status||0,0);
      const navigationMs=Math.round(performance.now()-start);
      const before=entry.installations.filter(row=>row.source==='managed');assert.equal(before.length,0,'test CLI must not have a managed install');
      await card.getByRole('button',{name:'安装',exact:true}).click();
      const dialog=page.getByRole('dialog');await dialog.getByText(/^版本：/).waitFor({timeout:120000});
      assert.equal(await dialog.getByRole('button',{name:'确认安装'}).isEnabled(),true);
      const text=await dialog.innerText();
      await page.screenshot({path:path.join(output,'install-preview.png')});
      save('inspect',{cliId,navigationMs,counts,preview:text,errors});
      assert.deepEqual(errors,[]);
      console.log(JSON.stringify({phase,navigationMs,counts,preview:text}));
      return;
    }
    if(phase==='install'){
      // Authorization for this concrete installation must precede this phase.
      assert.equal(entry.installations.filter(row=>row.source==='managed').length,0);
      await card.getByRole('button',{name:'安装',exact:true}).click();
      const dialog=page.getByRole('dialog');await dialog.getByText(/^版本：/).waitFor({timeout:120000});
      await page.evaluate(async()=>{
        window.__nativeCliProgress=[];
        const {listen}=await import('/node_modules/@tauri-apps/api/event.js');
        window.__nativeCliUnlisten=await listen('agent-cli:changed',()=>{
          const node=document.querySelector('[data-agent-cli="gemini"] [role="status"]');
          window.__nativeCliProgress.push({at:performance.now(),text:node?.textContent||''});
        });
      });
      const started=performance.now();await dialog.getByRole('button',{name:'确认安装',exact:true}).click();
      await dialog.locator('[data-cli-management-result], [role="alert"]').first().waitFor({timeout:900000});
      const result=await dialog.innerText();const status=await invoke('agent_cli_status');
      const installed=status.entries.find(e=>e.id===cliId);
      save('install',{durationMs:Math.round(performance.now()-started),result,entry:installed,events:await page.evaluate(()=>window.__nativeCliProgress),errors});
      await page.screenshot({path:path.join(output,'installed.png')});
      assert(installed.installations.some(row=>row.source==='managed'&&row.probe_status==='detected'),result);
      assert.equal(installed.enabled,entry.enabled,'installation preserves enablement');
      assert.equal(status.operations.length,0);
      await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
      await card.getByRole('button',{name:'卸载',exact:true}).waitFor();
      await card.getByRole('button',{name:`检查更新 ${installed.name}`,exact:true}).click();
      await page.getByRole('dialog').getByText('当前受管实例已是官方最新版本').waitFor({timeout:120000});
      assert(await page.getByRole('dialog').getByRole('button',{name:'确认更新'}).isDisabled());
      await page.screenshot({path:path.join(output,'current-version.png')});
      await page.getByRole('dialog').getByRole('button',{name:/^(关闭|完成)$/}).click();
      assert.deepEqual(errors,[]);console.log(JSON.stringify({phase,installed:installed.installations.filter(row=>row.source==='managed'),errors}));return;
    }
    if(phase==='reopen'){
      const saved=JSON.parse(fs.readFileSync(path.join(output,'install.json'),'utf8'));
      const identity=rows=>rows.filter(r=>r.source==='managed').map(({path,version,source,probe_status})=>({path,version,source,probe_status}));
      assert.deepEqual(identity(entry.installations),identity(saved.entry.installations));
      assert.equal(entry.enabled,saved.entry.enabled);
      await card.getByRole('button',{name:'卸载',exact:true}).click();
      const dialog=page.getByRole('dialog');await dialog.getByText(/^版本：/).waitFor({timeout:120000});
      await dialog.getByRole('tab',{name:'完全卸载',exact:true}).click();
      const shared=dialog.getByRole('checkbox');await shared.waitFor();assert.equal(await shared.isChecked(),false);
      await dialog.getByRole('button',{name:'确认卸载',exact:true}).waitFor({state:'visible'});
      await page.screenshot({path:path.join(output,'uninstall-preview.png')});
      save('reopen',{persisted:true,disabledPreserved:!entry.enabled,preview:await dialog.innerText(),errors});
      console.log(JSON.stringify({phase,persisted:true,preview:await dialog.innerText()}));return;
    }
    if(phase==='uninstall'){
      const installed=entry.installations.find(row=>row.source==='managed');assert(installed);
      const saved=JSON.parse(fs.readFileSync(path.join(output,'install.json'),'utf8'));
      assert(saved.entry.installations.some(row=>row.path===installed.path),'only this test created instance');
      await card.getByRole('button',{name:'卸载',exact:true}).click();
      const dialog=page.getByRole('dialog');await dialog.getByText(/^版本：/).waitFor({timeout:120000});
      const before=await dialog.innerText();assert(before.includes('仅卸载 CLI，保留数据'));
      await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();
      await dialog.locator('[data-cli-management-result]').waitFor({timeout:120000});
      const status=await invoke('agent_cli_status');
      assert.equal(status.entries.find(e=>e.id===cliId).installations.filter(row=>row.source==='managed').length,0);
      await page.screenshot({path:path.join(output,'uninstalled.png')});
      save('uninstall',{result:await dialog.innerText(),status,errors});
      await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();await card.getByRole('button',{name:'安装',exact:true}).waitFor();
      assert.deepEqual(errors,[]);console.log(JSON.stringify({phase,removed:true}));return;
    }
    throw new Error('unknown native test phase');
  }finally{await browser.close();}
}
main().catch(error=>{console.error(error);process.exitCode=1;});
