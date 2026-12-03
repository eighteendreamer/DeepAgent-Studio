// Production components, synthetic fixtures and delayed API responses only.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),ts=require('typescript');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
async function main(){
  const root=path.resolve(__dirname,'..');process.chdir(root);
  const output=path.join(root,'target/search-integrity');fs.mkdirSync(output,{recursive:true});
  fs.writeFileSync(path.join(output,'index.html'),'<html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output,'fixture.tsx'),`
    import React from 'react';import {createRoot} from 'react-dom/client';import '/src/styles.css';import '/src/i18n';import '/src/icons';
    import {SearchModal} from '/src/components/SearchModal';import {UsageSettings} from '/src/components/settings/UsageSettings';
    import {SubagentConversationPanel} from '/src/components/plugins/SubagentConversationPanel';
    import {paletteToTokens} from '/src/theme/themeTokens';import {getPresetById} from '/src/theme/themePresets';
    for(const [key,value] of Object.entries(paletteToTokens(getPresetById('codex')!.variants.light!)))document.documentElement.style.setProperty(key,value);
    window.__calls=[];window.__pending=[];window.__locate=0;window.__failSubagent=false;
    const agent={id:'synthetic-child',parent_run_id:'synthetic-parent',agent_type:'review',description:'Synthetic full subagent title',state:'succeeded',summary:'Synthetic answer'};
    window.__api=(name,args)=>{
      if(name==='getUsageStatistics'){const now=new Date(),date=now.getFullYear()+'-'+String(now.getMonth()+1).padStart(2,'0')+'-'+String(now.getDate()).padStart(2,'0');
        return [{date,models:{'synthetic-model-full-name':{input:100,output:10,cacheRead:20,cacheMiss:80,cacheWrite:0,costUsd:null,unpricedRequests:1}}}]}
      if(name==='getSubagentConversation'){if(window.__failSubagent)throw Error('Synthetic record read failure');return {version:1,agent,assignment:'Synthetic assignment',parts:[]}}
      const [query,,,validateAll]=args;window.__calls.push({query,validateAll});
      return new Promise((resolve,reject)=>window.__pending.push({query,validateAll,resolve,reject}));
    };
    function App(){const [mode,setMode]=React.useState('search'),[key,setKey]=React.useState(0);window.__show=(value)=>{setMode(value);setKey(k=>k+1)};
      return <main style={{height:'100vh',padding:30,overflow:'auto'}} key={key}>
        {mode==='search'?<SearchModal isOpen onClose={()=>setMode('closed')} sessions={[]} projects={[]} onSelectSession={()=>{}}/>
          :mode==='usage'?<UsageSettings/>:mode==='subagent'?<SubagentConversationPanel sessionId="synthetic-session" agent={agent} agents={[agent]} visible onSelect={()=>{}} onLocate={()=>window.__locate++}/>:null}
      </main>}
    createRoot(document.getElementById('root')).render(<App/>);
  `);
  const api=path.join(root,'src/api.ts').replaceAll('\\','/');
  const {build,preview}=await import('vite');
  if(!process.argv.includes('--reuse-build'))await build({root,configFile:false,base:'./',plugins:[{name:'synthetic-integrity-api',enforce:'pre',load(id){
    if(id.replaceAll('\\','/')===path.join(root,'src/theme/ThemeProvider.tsx').replaceAll('\\','/'))return "export const useThemeContext=()=>({activePalette:{accent:'#111827'}})";
    if(id.replaceAll('\\','/')!==api)return;
    let source=fs.readFileSync(api,'utf8');const ast=ts.createSourceFile(api,source,ts.ScriptTarget.Latest,true);
    const names=new Set(['getUsageStatistics','getSubagentConversation','searchSessions']);
    const nodes=ast.statements.filter(node=>ts.isFunctionDeclaration(node)&&names.has(node.name?.text)).reverse();
    for(const node of nodes){const name=node.name.text;source=source.slice(0,node.getStart(ast))+'export async function '+name+'(...args:any[]){return window.__api("'+name+'",args)}'+source.slice(node.end)}
    return source;
  }}],build:{outDir:path.join(output,'dist'),copyPublicDir:false,reportCompressedSize:false,rollupOptions:{input:path.join(output,'index.html')}}});
  const server=await preview({root,configFile:false,build:{outDir:path.join(output,'dist')},preview:{host:'127.0.0.1',port:0}});
  let browser;const errors=[];
  try{
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});
    const page=await browser.newPage({viewport:{width:1300,height:1000},reducedMotion:'reduce'});page.setDefaultTimeout(20000);page.on('pageerror',e=>errors.push(e.message));
    await page.goto(server.resolvedUrls.local[0]+path.relative(root,path.join(output,'index.html')).replaceAll('\\','/'));
    const input=page.locator('input[type="search"]');await input.fill('needle');
    await page.waitForFunction(()=>window.__pending.length===1);
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'matching_histories',unavailable:[],results:[{session:{id:'good',title:'Synthetic good hit'},sequence:1,snippet:'needle result'}]}));
    await page.getByText('needle result',{exact:true}).waitFor();
    await input.fill('cached-other');await page.waitForFunction(()=>window.__pending.length===1);
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'matching_histories',unavailable:[],results:[]}));
    await page.getByRole('button',{name:'校验历史',exact:true}).waitFor();
    await input.fill('needle');await page.getByText('needle result',{exact:true}).waitFor();
    assert.equal(await page.evaluate(()=>window.__calls.length),2,'ordinary repeated queries use cached indexed results');
    await page.getByRole('button',{name:'校验历史',exact:true}).click();
    await page.waitForFunction(()=>window.__pending.length===1);assert.equal(await page.evaluate(()=>window.__pending[0].validateAll),true);
    assert.ok(await page.getByText('needle result',{exact:true}).isVisible(),'keep results while auditing');
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:false,validation:'all_histories',unavailable:[{session_id:'damaged',kind:'corrupt'}],results:[{session:{id:'good',title:'Synthetic good hit'},sequence:1,snippet:'needle result'}]}));
    await page.getByRole('status').filter({hasText:'1'}).waitFor();
    assert.equal(await page.getByText('当前范围历史校验完成',{exact:true}).count(),0);
    assert.equal(await page.evaluate(()=>window.__calls.length),3,'no automatic full audit or duplicate search after settlement');
    await page.getByRole('button',{name:'校验历史',exact:true}).click();await page.waitForFunction(()=>window.__pending.length===1);
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'all_histories',unavailable:[],results:[]}));
    await page.getByRole('status').filter({hasText:'当前范围历史校验完成'}).waitFor();
    await page.getByRole('button',{name:'校验历史',exact:true}).click();await page.waitForFunction(()=>window.__pending.length===1);
    await input.fill('new-query');await page.waitForFunction(()=>window.__pending.length===2);
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'all_histories',unavailable:[],results:[{session:{id:'late',title:'LATE AUDIT'},sequence:1,snippet:'stale audit'}]}));
    assert.equal(await page.getByText('stale audit',{exact:true}).count(),0,'late audit cannot replace changed query');
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'matching_histories',unavailable:[],results:[]}));
    await input.fill('cached-other');await page.waitForFunction(()=>window.__pending.length===1);
    await page.evaluate(()=>window.__pending.shift().resolve({version:1,complete:true,validation:'matching_histories',unavailable:[],results:[]}));
    const calls=await page.evaluate(()=>window.__calls.length);
    await input.fill('new-query');await page.waitForTimeout(250);
    assert.equal(await page.evaluate(()=>window.__calls.length),calls,'normal query caching remains available after an audit');
    await page.screenshot({path:path.join(output,'search.png')});
    await page.evaluate(()=>window.__show('usage'));
    const model=page.getByRole('rowheader',{name:'synthetic-model-full-name',exact:true});await model.waitFor();await model.locator('span').hover();
    await page.locator('[data-slot="hover-card-content"]').filter({hasText:'synthetic-model-full-name'}).waitFor();
    assert.equal(await model.locator('[title]').count(),0);await page.screenshot({path:path.join(output,'model-hover.png')});
    await page.mouse.move(0,0);await page.evaluate(()=>window.__show('subagent'));
    const heading=page.getByRole('heading',{name:'Synthetic full subagent title',exact:true});await heading.waitFor();await heading.hover();
    await page.locator('[data-slot="hover-card-content"]').filter({hasText:'Synthetic full subagent title'}).waitFor();
    const locate=page.getByRole('button',{name:/Locate task in main chat|主对话/});await locate.click();assert.equal(await page.evaluate(()=>window.__locate),1);
    await page.evaluate(()=>{window.__failSubagent=true;window.__show('subagent')});
    const failure=page.locator('[data-subagent-conversation] [role="status"]').filter({has:page.locator('span[tabindex="0"]')});await failure.waitFor();await failure.locator('span[tabindex="0"]').hover();
    await page.locator('[data-slot="hover-card-content"]').filter({hasText:'Synthetic record read failure'}).waitFor();
    assert.equal(await page.locator('main [title]').count(),0);await page.screenshot({path:path.join(output,'subagent-hover.png')});
    assert.deepEqual(errors,[]);console.log('search audit, stale replies, no repeat requests, usage/subagent hover and locate: passed');
  }finally{fs.writeFileSync(path.join(output,'results.json'),JSON.stringify({errors},null,2));await browser?.close();await new Promise(resolve=>server.httpServer.close(resolve));}
}
main().catch(error=>{console.error(error);process.exitCode=1});
