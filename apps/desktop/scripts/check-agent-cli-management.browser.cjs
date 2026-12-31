// Production React components + official Tauri mockIPC. No native mutations.
// Run against the existing Vite server; only fixture files under target are written.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = path.resolve(__dirname, '../target/agent-cli-p4-ui');
const catalog = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../../crates/deepagent-app-core/src/execution/agent_cli/catalog.json'), 'utf8'));
fs.mkdirSync(output, {recursive:true});
fs.writeFileSync(path.join(output, 'fixture.html'), `<!doctype html><html style="--theme-bg:#ffffff;--theme-fg:#1f2937;--theme-border:#e5e7eb;--theme-hover:#f3f4f6"><head><meta charset="utf-8"></head><body class="bg-bg-base font-sans text-text-base"><div id="root"></div><script type="module" src="./entry.tsx?run=${Date.now()}"></script></body></html>`);
fs.writeFileSync(path.join(output, 'entry.tsx'), `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {mockIPC,mockWindows} from '@tauri-apps/api/mocks';
import {emit} from '@tauri-apps/api/event';
import {SubagentSettings} from '/src/components/settings/SubagentSettings';
import i18n from '/src/i18n';
import '/src/styles.css';
window.changeLanguage=async language=>{await i18n.changeLanguage(language)};
mockWindows('main');
const entries=${JSON.stringify(catalog)}.map(entry=>({...entry,enabled:false,installations:[]}));
entries.find(entry=>entry.id==='codex').installations=[{cli_id:'codex',path:'D:/fixture/external/codex.exe',version:'0.171.0-alpha.13.2',source:'path',probe_status:'detected',checked_at:1},{cli_id:'codex',path:'D:/fixture/other/codex.exe',version:'0.166.0',source:'known_location',probe_status:'detected',checked_at:1}];
const state={plugin_enabled:true,management_available:true,operations:[],entries,checked_at:1,last_error:null,refreshing:false};
const fixture=window.fixture={state,calls:[],previews:new Map(),failNextPreview:false};
mockIPC(async(command,args)=>{
  fixture.calls.push({command,args});
  if(command==='plugin:opener|open_url'){fixture.openedUrl=args.url;return;}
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
    const logs=[{sequence:1,timestamp_ms:1,message:'正在下载依赖'},{sequence:2,timestamp_ms:2,message:'下载来源：official fixture'}];
    state.operations=[{cli_id:plan.cli_id,phase:'downloading',downloaded:1048576,total:2097152,logs}];await emit('agent-cli:changed');
    await new Promise(r=>setTimeout(r,500));
    const entry=entries.find(e=>e.id===plan.cli_id),result={installed:[],removed_paths:[],removed:[],preserved:[],failed:[],notes:['fixture: shared SDK retained'],logs:[...logs,{sequence:3,timestamp_ms:3,message:'操作完成'}]};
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
    await page.locator('[data-agent-cli]').first().waitFor();assert.equal(await page.locator('[data-agent-cli]').count(),catalog.length);
    const {browserLanguages,testI18n}=require('./test-i18n.cjs');
    for(const language of browserLanguages) {
      const {t}=testI18n(language);
      await page.evaluate(lng=>window.changeLanguage(lng),language);
      await page.getByRole('heading',{name:t('settings.agentCli.title'),exact:true}).waitFor();
      const search=page.getByRole('textbox',{name:t('settings.agentCli.search'),exact:true});
      assert.equal(await search.getAttribute('placeholder'),t('settings.agentCli.searchPlaceholder'));
      const description=t('settings.agentCli.descriptions.rclone');
      await page.locator('[data-agent-cli="rclone"]').getByText(description,{exact:true}).waitFor();
      await search.fill(description);
      await page.waitForFunction(()=>document.querySelectorAll('[data-agent-cli]').length===1);
      assert.equal(await page.locator('[data-agent-cli]').getAttribute('data-agent-cli'),'rclone',language);
      await search.fill('no-matching-cli-fixture');
      await page.getByText(t('settings.agentCli.noMatches'),{exact:true}).waitFor();
      await search.clear();
    }
    await page.waitForFunction(count=>[...document.querySelectorAll('[data-agent-cli] img')].length===count&&[...document.querySelectorAll('[data-agent-cli] img')].every(img=>img.complete&&img.naturalWidth>0),catalog.length);
    const external=page.locator('[data-agent-cli="codex"]');
    assert.equal(await external.getByRole('button',{name:'安装',exact:true}).count(),0);
    assert.equal(await external.getByRole('button',{name:'卸载',exact:true}).count(),1);
    assert.equal(await external.getByRole('switch').count(),1);
    assert.equal(await external.getByText('D:/fixture/external/codex.exe',{exact:true}).count(),0);
    await page.getByRole('button',{name:'CLI 领域'}).click();
    await page.getByRole('menuitem',{name:'建模渲染',exact:true}).click();
    assert.equal(await page.locator('[data-agent-cli]').count(),2);
    await page.locator('[data-agent-cli="blender"]').getByRole('button',{name:'官网安装',exact:true}).click();
    await page.waitForFunction(()=>!!window.fixture.openedUrl);
    assert.equal(await page.evaluate(()=>window.fixture.openedUrl),'https://www.blender.org/download/');
    await page.getByRole('button',{name:'CLI 领域'}).click();
    await page.getByRole('menuitem',{name:'全部领域',exact:true}).click();
    const verifyLayout=async(width)=>{
      await page.setViewportSize({width,height:1100});
      const layout=await page.locator('[data-agent-cli]').evaluateAll(cards=>cards.map(card=>({
        overflow:card.scrollWidth>card.clientWidth,
        actions:[...card.querySelector('[data-agent-cli-actions]').children].map(node=>{const r=node.getBoundingClientRect();return{top:r.top,bottom:r.bottom};}),
      })));
      assert(layout.every(card=>!card.overflow),`no card overflow at ${width}px`);
      assert(layout.every(card=>card.actions.every(action=>Math.abs((action.top+action.bottom)/2-(card.actions[0].top+card.actions[0].bottom)/2)<2)),`actions share one row at ${width}px`);
    };
    for(const width of [1280,800,390])await verifyLayout(width);
    await page.screenshot({path:path.join(output,'catalog-mobile.png'),fullPage:true});
    await page.setViewportSize({width:1280,height:1100});
    await page.screenshot({path:path.join(output,'catalog.png'),fullPage:true});
    const lightStyle=await page.locator('html').getAttribute('style');
    await page.emulateMedia({colorScheme:'dark'});
    await page.evaluate(()=>{document.documentElement.classList.add('dark');document.documentElement.setAttribute('style','--theme-bg:#000;--theme-fg:#ededed;--theme-text-secondary:#a1a1a1;--theme-border:#292929;--theme-hover:#222;--theme-elevated:#191919;--theme-sidebar:#121212');});
    await page.screenshot({path:path.join(output,'catalog-dark.png'),fullPage:true});
    await page.emulateMedia({colorScheme:'light'});
    await page.evaluate(style=>{document.documentElement.classList.remove('dark');document.documentElement.setAttribute('style',style);},lightStyle);
    const card=page.locator('[data-agent-cli="gemini"]');
    assert.equal(await card.getByRole('switch').count(),0,'missing CLI offers install only');
    await card.getByRole('button',{name:'安装',exact:true}).click();
    let dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'确认安装',exact:true}).waitFor();
    await dialog.getByRole('button',{name:'确认安装',exact:true}).click();
    await dialog.getByRole('log',{name:'安装日志'}).waitFor();
    await dialog.locator('[data-cli-management-result]').waitFor();
    assert(!((await dialog.innerText()).includes('D:/fixture/managed/gemini')),'completed view hides paths');
    assert(!((await dialog.innerText()).includes('fixture: shared SDK retained')),'completed view hides diagnostics');
    await dialog.getByRole('button',{name:'查看详情',exact:true}).click();
    await dialog.getByText('fixture: shared SDK retained',{exact:true}).waitFor();
    assert.equal(await dialog.getByText('fixture: shared SDK retained',{exact:true}).count(),1,'notes are not duplicated');
    await page.screenshot({path:path.join(output,'install-details.png')});
    await dialog.getByRole('button',{name:'收起详情',exact:true}).click();
    await page.screenshot({path:path.join(output,'install-success.png')});
    const update=card.getByRole('button',{name:`${testI18n('zh').t('settings.agentCli.update')} Gemini CLI`,exact:true});
    await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();await update.waitFor();
    assert.equal(await card.getByRole('switch').getAttribute('aria-checked'),'false','install does not enable');
    assert.equal(await card.getByRole('button',{name:'安装',exact:true}).count(),0,'installed CLI replaces install action');
    await verifyLayout(390);await verifyLayout(1280);
    await page.screenshot({path:path.join(output,'catalog-installed.png'),fullPage:true});
    await card.getByRole('switch').click();
    await page.waitForFunction(()=>document.querySelector('[data-agent-cli="gemini"] [role="switch"]').getAttribute('aria-checked')==='true');
    await card.getByRole('switch').click();
    await page.waitForFunction(()=>document.querySelector('[data-agent-cli="gemini"] [role="switch"]').getAttribute('aria-checked')==='false');
    await update.click();dialog=page.getByRole('dialog');await dialog.getByText('当前受管实例已是官方最新版本').waitFor();assert.equal(await dialog.getByRole('button',{name:'确认更新'}).isDisabled(),true);await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    await card.getByRole('button',{name:'卸载',exact:true}).click();dialog=page.getByRole('dialog');
    await dialog.getByRole('button',{name:'查看详情',exact:true}).click();await dialog.getByText('保留 · 共享数据',{exact:true}).waitFor();assert.equal(await dialog.getByRole('checkbox').count(),0);
    await page.screenshot({path:path.join(output,'keep-data.png')});
    await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:'查看详情',exact:true}).click();await dialog.getByText('已保留：D:/fixture/user/gemini',{exact:true}).waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    await card.getByRole('button',{name:'安装',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    await card.getByRole('button',{name:'卸载',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('tab',{name:'完全卸载',exact:true}).click();await dialog.getByRole('checkbox').check();
    await dialog.getByRole('button',{name:'查看详情',exact:true}).click();await dialog.getByText('将删除 · 共享数据',{exact:true}).waitFor();
    await page.screenshot({path:path.join(output,'full-removal.png')});
    await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:'查看详情',exact:true}).click();await dialog.getByText('已删除：D:/fixture/user/gemini',{exact:true}).waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    await page.evaluate(()=>window.fixture.failNextPreview=true);await card.getByRole('button',{name:'安装',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'重新预览'}).click();await dialog.getByText('版本：1.2.3').waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    const mail=page.locator('[data-agent-cli="himalaya"]');
    await mail.getByRole('button',{name:'安装',exact:true}).click();dialog=page.getByRole('dialog');await dialog.getByRole('button',{name:'确认安装',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    assert.equal(await mail.getByRole('switch').getAttribute('aria-checked'),'false');
    await mail.getByRole('button',{name:'卸载',exact:true}).click();dialog=page.getByRole('dialog');
    assert.equal(await dialog.getByRole('tab',{name:'完全卸载',exact:true}).count(),0,'utility credentials have no unverified removal path');
    await dialog.getByRole('button',{name:'确认卸载',exact:true}).click();await dialog.locator('[data-cli-management-result]').waitFor();await dialog.getByRole('button',{name:/^(关闭|完成)$/}).click();
    const calls=await page.evaluate(()=>window.fixture.calls);assert.equal(calls.filter(c=>c.command==='agent_cli_apply').length,6);assert.equal(calls.filter(c=>c.command==='agent_cli_refresh').length,0);assert.deepEqual(errors,[]);
    fs.writeFileSync(path.join(output,'result.json'),JSON.stringify({cards:catalog.length,officialLogosLoaded:catalog.length,responsiveWidths:[1280,800,390],categoryFilter:true,officialInstallLink:true,utilityKeepData:true,externalHasNoInstallAction:true,installKeepsDisabled:true,currentVersionBlocksUpdate:true,keepData:true,explicitSharedRemoval:true,previewRetry:true,applyCalls:6,globalScans:0,pageErrors:errors},null,2));
    console.log('CLI management production UI fixture passed');
  }finally{await browser.close();}
}
main().catch(error=>{console.error(error);process.exitCode=1;});
