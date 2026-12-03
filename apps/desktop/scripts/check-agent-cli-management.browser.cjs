// Production React components + official Tauri mockIPC. No native mutations.
// Run against the existing Vite server; only fixture files under target are written.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = path.resolve(__dirname, '../target/agent-cli-p4-ui');
const catalog = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../crates/deepagent-app-core/src/agent_cli/catalog.json'), 'utf8'));
fs.mkdirSync(output, {recursive:true});
fs.writeFileSync(path.join(output, 'fixture.html'), `<!doctype html><html style="--theme-bg:#ffffff;--theme-fg:#1f2937;--theme-border:#e5e7eb;--theme-hover:#f3f4f6"><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./entry.tsx?run=${Date.now()}"></script></body></html>`);
fs.writeFileSync(path.join(output, 'entry.tsx'), `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {mockIPC,mockWindows} from '@tauri-apps/api/mocks';
import {emit} from '@tauri-apps/api/event';
import {SubagentSettings} from '/src/components/settings/SubagentSettings';
import '/src/styles.css';
mockWindows('main');
const entries=${JSON.stringify(catalog)}.map(entry=>({...entry,enabled:false,installations:[]}));
const state={plugin_enabled:true,management_available:true,operations:[],entries,checked_at:1,last_error:null,refreshing:false};
const fixture=window.fixture={state,calls:[],previews:new Map(),failNextPreview:false};
mockIPC(async(command,args)=>{
  fixture.calls.push({command,args});
  if(command==='agent_cli_status')return structuredClone(state);
  if(command==='agent_cli_set_enabled'){entries.find(e=>e.id===args.id).enabled=args.enabled;return structuredClone(state);}
  if(command==='agent_cli_preview'){
    if(fixture.failNextPreview){fixture.failNextPreview=false;throw new Error('fixture network unavailable');}
    const request=args.request,entry=entries.find(e=>e.id===request.cli_id),id=crypto.randomUUID();
    const plan={id,cli_id:entry.id,operation:request.operation,version:'1.2.3',source:'official fixture',warnings:[],blockers:[],items:[{path:'D:/fixture/managed/'+entry.id,kind:'managed_program',shared:false,selected:true}]};
    if(request.operation==='update')plan.blockers=['当前受管实例已是官方最新版本'];
    if(request.operation==='uninstall')plan.items.push({path:'D:/fixture/user/'+entry.id,kind:'user_data',shared:true,selected:request.remove_scope==='full'&&request.include_shared_data});
    fixture.previews.set(id,plan);await new Promise(r=>setTimeout(r,50));return structuredClone(plan);
  }
  if(command==='agent_cli_apply'){
    const plan=fixture.previews.get(args.previewId);if(!plan)throw new Error('preview already used');fixture.previews.delete(args.previewId);
    state.operations=[{cli_id:plan.cli_id,phase:'downloading',downloaded:1048576,total:2097152}];await emit('agent-cli:changed');
    await new Promise(r=>setTimeout(r,150));
    const entry=entries.find(e=>e.id===plan.cli_id),result={installed:[],removed_paths:[],removed:[],preserved:[],failed:[],notes:['fixture: shared SDK retained']};
    if(plan.operation==='uninstall'){entry.installations=[];result.removed=plan.items.filter(i=>i.selected).map(i=>i.path);result.preserved=plan.items.filter(i=>!i.selected).map(i=>i.path);}
    else{entry.installations=[{cli_id:entry.id,path:'D:/fixture/managed/'+entry.id,version:'1.2.3',source:'managed',probe_status:'detected',checked_at:1}];result.installed=entry.installations;}
    state.operations=[];await emit('agent-cli:changed');return structuredClone(result);
  }
  throw new Error('unexpected IPC '+command);
},{shouldMockEvents:true});
createRoot(document.getElementById('root')).render(<main className="p-8"><SubagentSettings/></main>);
`);

async function main(){
  const browser=await chromium.launch({headless:true,channel:process.env.BROWSER_CHANNEL||'msedge'});
  try{
    const page=await browser.newPage({viewport:{width:1280,height:1000}}),errors=[];
    page.on('pageerror',e=>errors.push(String(e)));
    await page.goto((process.env.DESKTOP_UI_URL||'http://127.0.0.1:1420')+'/target/agent-cli-p4-ui/fixture.html');
    await page.locator('[data-agent-cli]').first().waitFor();assert.equal(await page.locator('[data-agent-cli]').count(),7);
    const card=page.locator('[data-agent-cli="gemini"]');
    await card.getByRole('button',{name:'安装',exact:true}).click();
    let dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'确认安装',exact:true}).waitFor();
    await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();
    await dialog.getByText('fixture: shared SDK retained',{exact:true}).waitFor();
    await dialog.getByRole('button',{name:'关闭',exact:true}).click();await card.getByRole('button',{name:'检查更新'}).waitFor();
    assert.equal(await card.getByRole('switch').getAttribute('aria-checked'),'false','install does not enable');
    await card.getByRole('button',{name:'检查更新'}).click();dialog=page.getByRole('dialog');await dialog.getByText('当前受管实例已是官方最新版本').waitFor();assert.equal(await dialog.getByRole('button',{name:'确认更新'}).isDisabled(),true);await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await card.getByRole('button',{name:'卸载',exact:true}).click();dialog=page.getByRole('dialog');
    await dialog.getByText('保留 · 共享数据',{exact:true}).waitFor();assert.equal(await dialog.getByRole('checkbox').count(),0);
    await page.screenshot({path:path.join(output,'keep-data.png')});
    await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();await dialog.getByText('已保留：D:/fixture/user/gemini',{exact:true}).waitFor();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await card.getByRole('button',{name:'安装',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await card.getByRole('button',{name:'卸载',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('tab',{name:'完全卸载',exact:true}).click();await dialog.getByRole('checkbox').check();
    await dialog.getByText('将删除 · 共享数据',{exact:true}).waitFor();
    await page.screenshot({path:path.join(output,'full-removal.png')});
    await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();await dialog.getByText('已删除：D:/fixture/user/gemini',{exact:true}).waitFor();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await page.evaluate(()=>window.fixture.failNextPreview=true);await card.getByRole('button',{name:'安装',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'重新预览'}).click();await dialog.getByText('版本：1.2.3').waitFor();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    const calls=await page.evaluate(()=>window.fixture.calls);assert.equal(calls.filter(c=>c.command==='agent_cli_apply').length,4);assert.equal(calls.filter(c=>c.command==='agent_cli_refresh').length,0);assert.deepEqual(errors,[]);
    fs.writeFileSync(path.join(output,'result.json'),JSON.stringify({cards:7,installKeepsDisabled:true,currentVersionBlocksUpdate:true,keepData:true,explicitSharedRemoval:true,previewRetry:true,applyCalls:4,globalScans:0,pageErrors:errors},null,2));
    console.log('CLI management production UI fixture passed');
  }finally{await browser.close();}
}
main().catch(error=>{console.error(error);process.exitCode=1;});
