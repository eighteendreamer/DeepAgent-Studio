// Real React components, synthetic data, no user database or model requests.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
const baseline=process.argv.includes('--baseline');
const production=process.argv.includes('--production');
const reuseBuild=process.argv.includes('--reuse-build');
const samples=Number(process.env.QUERY_PERF_SAMPLES||1);
async function main(){
  const root=path.resolve(__dirname,'..'),repo=path.resolve(root,'../..');
  const output=path.join(root,'target/query-rendering',(baseline?'before':'after')+(production?'-production':''));fs.mkdirSync(output,{recursive:true});
  fs.writeFileSync(path.join(output,'index.html'),'<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output,'fixture.tsx'),`
    import React from 'react';import {createRoot} from 'react-dom/client';
    import '/src/styles.css';import '/src/i18n';import '/src/icons';
    import {Sidebar} from '/src/components/Sidebar';
    import {ChatTimeline} from '/src/components/chat-timeline/ChatTimeline';
    import {useTimelineScroll} from '/src/components/chat-timeline/useTimelineScroll';
    import {ModelsSettings} from '/src/components/settings/ModelsSettings';
    import {useSidebarPreferences} from '/src/components/sidebarPreferences';
    import {paletteToTokens} from '/src/theme/themeTokens';import {getPresetById} from '/src/theme/themePresets';
    for(const [key,value] of Object.entries(paletteToTokens(getPresetById('codex')!.variants.light!))) document.documentElement.style.setProperty(key,value);
    const noop=()=>{};
    function App(){const [scenario,setScenario]=React.useState({mode:'empty',count:0});const [active,setActive]=React.useState(null);
      const [grouped,setGrouped]=React.useState(false);
      window.__scenario=(mode,count)=>{window.__scenarioStart=performance.now();window.__modelCount=count;setScenario({mode,count});};
      React.useLayoutEffect(()=>{window.__commitMs=performance.now()-window.__scenarioStart;requestAnimationFrame(()=>requestAnimationFrame(()=>{window.__paintMs=performance.now()-window.__scenarioStart}))},[scenario]);
      window.__groupSessions=()=>{const session_sections=Object.fromEntries(Array.from({length:scenario.count/2},(_,i)=>['s'+i,'fixture-section']));
        useSidebarPreferences.setState({preferences:{version:1,revision:1,sections:[{id:'fixture-section',name:'合成分区',pinned:false}],session_sections,unread:{},default_open_target:'VS Code'}});setGrouped(true)};
      const sessions=React.useMemo(()=>Array.from({length:scenario.count},(_,i)=>({id:'s'+i,title:'合成会话 '+i,mode:'normal',project:grouped&&i>=scenario.count/2?'合成项目':null,created_at:scenario.count-i,updated_at:scenario.count-i,ended:false,pinned:false})),[scenario.count,grouped]);
      const history=React.useMemo(()=>sessions.flatMap((s,i)=>[{id:s.id+'u',role:'user',content:'问题 '+i},{id:s.id+'a',role:'assistant',content:'合成回答 '+i,parts:[{kind:'text',text:'合成回答 '+i}]}]),[sessions]);
      const container=React.useRef(null),content=React.useRef(null);const [scroll,setScroll]=React.useState(null);
      const attach=React.useCallback(node=>{container.current=node;setScroll(node)},[]);
      const navigate=useTimelineScroll(container,content,history,100,'fixture');
      return <div style={{display:'flex',height:'100vh'}} data-perf-ready={scenario.mode} data-perf-count={scenario.count}>
        {scenario.mode==='sidebar'&&<Sidebar sessions={sessions} projects={grouped?[{path:'C:/synthetic',name:'合成项目',pinned:false}]:[]} activeProjectPath={null} activeId={active} onSelect={setActive}
          onSelectProject={noop} onNewChat={noop} onAddProject={noop} onPinSession={noop} onArchiveSession={noop} onArchiveAllSessions={noop}
          onRemoveProject={noop} onPinProject={noop} onOpenProject={noop} onOpenProjectMap={noop} onEditProject={noop} onAddProjectSection={noop} onArchiveProject={noop} onCollapse={noop}/>}
        {scenario.mode==='chat'&&<div ref={attach} data-perf-chat style={{height:'100vh',overflow:'auto',width:'100%'}}><div ref={content}>
          <ChatTimeline messages={history} busy={false} scrollContainer={scroll} navigateTo={navigate}/></div></div>}
        {scenario.mode==='models'&&<div style={{height:'100vh',width:900}}><ModelsSettings/></div>}
      </div>;
    }createRoot(document.getElementById('root')!).render(<App/>);
  `);
  const frozen=new Map();
  if(baseline)for(const file of ['Sidebar.tsx','ui/VirtualList.tsx','chat-timeline/groupTurns.ts','chat-timeline/chatMessageMapper.ts']){
    const relative='apps/desktop/src/components/'+file;frozen.set(path.join(repo,relative).replaceAll('\\','/'),execFileSync('git',['show','f2abc65b:'+relative],{cwd:repo,encoding:'utf8'}));
  }
  const api=`
    export async function searchHarnessModelCatalog(){return []}
    export async function listHarnessProviders(){return [{id:'fixture',channel:'合成服务商',enabled:true,hasApiKey:true,revision:1}]}
    export async function listHarnessModels(){return Array.from({length:window.__modelCount},(_,i)=>({providerId:'fixture',modelName:'model-'+i,displayName:'合成模型 '+i,contextWindow:128000,outputLimit:8192,active:false,thinkingLevels:[],thinkingDistinct:[],thinkingDisable:false}))}
    export const HARNESS_PROTOCOLS=['responses'];export const HARNESS_THINKING_LEVELS=[];export const HARNESS_BALANCE_KINDS=['none'];
    export async function fetchHarnessModels(){return []}export async function removeHarnessProvider(){}export async function saveHarnessProvider(){}export async function saveHarnessModel(){}export async function setHarnessModelActive(){}
    export async function listActiveHarnessModels(){return []}export async function getHarnessModelSelection(){return null}
    export async function selectHarnessModel(){}export async function fetchSelectedHarnessBalance(){return null}
  `;
  const {createServer,build,preview}=await import('vite');
  const config={root,base:'./',configFile:false,cacheDir:path.join(output,'.vite'),optimizeDeps:{entries:[path.join(output,'index.html')]},plugins:[{name:'query-fixture',enforce:'pre',load(id){const key=id.replaceAll('\\','/');return frozen.get(key)??(key===path.join(root,'src/harnessModelsApi.ts').replaceAll('\\','/')?api:null);}}],server:{host:'127.0.0.1',port:0,watch:{ignored:['**/target/**','**/src-tauri/**']}}};
  let server;
  if(production){if(!reuseBuild)await build({...config,build:{outDir:path.join(output,'dist'),copyPublicDir:false,reportCompressedSize:false,rollupOptions:{input:path.join(output,'index.html')}}});server=await preview({root,configFile:false,build:{outDir:path.join(output,'dist')},preview:{host:'127.0.0.1',port:0}})}
  else {server=await createServer(config);await server.listen()}
  let browser;const results=[],errors=[];
  try{
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});const page=await browser.newPage({viewport:{width:1440,height:1000},reducedMotion:'reduce'});page.setDefaultTimeout(120000);page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
    await page.goto(server.resolvedUrls.local[0]+path.relative(root,path.join(output,'index.html')).replaceAll('\\','/'));
    await page.locator('[data-perf-ready]').waitFor({state:'attached'});
    await page.evaluate(()=>{window.__queryLongTasks=[];new PerformanceObserver(list=>window.__queryLongTasks.push(...list.getEntries().map(entry=>entry.duration))).observe({type:'longtask'})});
    for(let sample=0;sample<samples;sample++)for(const count of baseline?[1000]:[1000,10000])for(const mode of process.argv.includes('--sidebar-only')?['sidebar']:['sidebar','chat','models']){
      const start=performance.now();await page.evaluate(({mode,count})=>window.__scenario(mode,count),{mode,count});
      await page.locator('[data-perf-ready="'+mode+'"][data-perf-count="'+count+'"]').waitFor();
      const selector=mode==='sidebar'?'[data-session-id]':mode==='chat'?'[data-timeline-turn]':'[data-model-name]';await page.locator(selector).first().waitFor();
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const row={sample,mode,count,mountMs:performance.now()-start,...await page.evaluate(()=>({commitMs:window.__commitMs,paintMs:window.__paintMs})),mounted:await page.locator(selector).count(),dom:await page.locator('*').count()};
      if(mode==='sidebar'){
        if(!baseline)assert.ok(row.mounted<100,'sidebar must window its session rows');
        const scrolling=page.locator('.app-conversation-sidebar .custom-scrollbar');
        const scrollStart=performance.now();await scrolling.evaluate(el=>{el.scrollTop=el.scrollHeight});
        await page.locator('[data-session-id="s'+(count-1)+'"]').waitFor();
        await page.locator('[data-session-id="s'+(count-1)+'"] .sidebar-session-trigger').click();
        await page.waitForFunction(id=>document.querySelector('[data-session-id="'+id+'"] [aria-current="page"]'),'s'+(count-1));
        row.scrollSelectMs=performance.now()-scrollStart;
      }
      if(mode==='models'){
        const search=page.getByRole('textbox').first();const queryStart=performance.now();await search.fill('model-'+(count-1));
        await page.locator('[data-model-name="model-'+(count-1)+'"]').waitFor();row.filterMs=performance.now()-queryStart;
      }
      if(mode==='chat'){
        assert.ok(row.mounted<30,'chat history must remain windowed');
        await page.locator('[data-perf-chat]').evaluate(el=>{el.scrollTop=el.scrollHeight});
        await page.getByText('合成回答 '+(count-1),{exact:true}).waitFor();
        row.mountedAtEnd=await page.locator(selector).count();
      }
      await page.screenshot({path:path.join(output,mode+'-'+count+'.png')});
      results.push(row);console.log(JSON.stringify(row));await page.evaluate(()=>window.__scenario('empty',0));await page.locator('[data-perf-ready="empty"]').waitFor();
    }
    if(!baseline){
      for (const count of [48,49,149,1000,10000]) {
        await page.evaluate(n=>window.__scenario('sidebar',n),count);
        const list=page.locator('.app-conversation-sidebar .custom-scrollbar');
        await page.locator('[data-session-id="s0"]').waitFor();
        const gaps=await list.evaluate(async el=>{
          const gaps=[];
          for(const fraction of [1,0,0.65,0,1,0]){
            el.scrollTop=(el.scrollHeight-el.clientHeight)*fraction;
            await new Promise(resolve=>requestAnimationFrame(resolve));
            const box=el.getBoundingClientRect();
            if(!Array.from(el.querySelectorAll('.sidebar-session-row')).some(row=>{
              const r=row.getBoundingClientRect();
              return r.bottom>box.top && r.top<box.bottom;
            })) gaps.push(fraction);
          }
          return gaps;
        });
        assert.deepEqual(gaps,[],`blank sidebar frame at ${count} sessions`);
        await page.evaluate(()=>window.__scenario('empty',0));
        await page.locator('[data-perf-ready="empty"]').waitFor();
      }
      await page.evaluate(()=>{window.__scenario('sidebar',1000)});await page.locator('[data-session-id]').first().waitFor();
      await page.evaluate(()=>window.__groupSessions());
      await page.locator('.sidebar-project-title').getByText('合成项目',{exact:true}).waitFor();
      const scrolling=page.locator('.app-conversation-sidebar .custom-scrollbar');
      await scrolling.evaluate(el=>{el.scrollTop=el.scrollHeight});await page.locator('[data-session-id="s499"]').waitFor();
      assert.ok(await page.locator('[data-session-id]').count()<100,'offscreen groups must not mount their tails');
      await scrolling.evaluate(el=>{el.scrollTop=0});await page.locator('[data-session-id="s500"]').waitFor();
      await page.locator('.sidebar-project-title').getByText('合成项目',{exact:true}).click();
      await page.locator('[data-session-id="s0"]').waitFor();
      await page.locator('[data-session-id="s0"] .sidebar-session-trigger').focus();
      await scrolling.evaluate(el=>{el.scrollTop=el.scrollHeight});
      assert.equal(await page.locator('[data-session-id="s0"]').count(),1,'focused controls remain mounted when scrolled away');
      await page.keyboard.press('Tab');await page.keyboard.press('Shift+Tab');
      await page.screenshot({path:path.join(output,'grouped-sidebar.png')});
      results.push({mode:'grouped-sidebar',count:1000,mounted:await page.locator('[data-session-id]').count(),focusRetained:true});
    }
    results.push({mode:'long-tasks',durations:await page.evaluate(()=>window.__queryLongTasks)});
    assert.deepEqual(errors,[]);await page.screenshot({path:path.join(output,'final.png')});
  }finally{fs.writeFileSync(path.join(output,'results.json'),JSON.stringify({baseline,production,results,errors},null,2));await browser?.close();if(server.close)await server.close();else await new Promise(resolve=>server.httpServer.close(resolve));}
}main().catch(e=>{console.error(e);process.exitCode=1});
