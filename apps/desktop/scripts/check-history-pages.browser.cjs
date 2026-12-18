// Production timeline, scroll owner and page control; synthetic history only.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');
async function main(){
  const root=path.resolve(__dirname,'..');process.chdir(root);
  const output=path.join(root,'target/history-pages');fs.mkdirSync(output,{recursive:true});
  fs.writeFileSync(path.join(output,'index.html'),'<html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output,'fixture.tsx'),`
    import React from 'react';import {createRoot} from 'react-dom/client';import '/src/styles.css';import '/src/i18n';import '/src/icons';
    import {ChatTimeline} from '/src/components/chat-timeline/ChatTimeline';
    import {createTranscriptFrame} from '/src/components/chat-timeline/transcriptFrame';
    import {HistoryPageControl} from '/src/components/chat-timeline/HistoryPageControl';
    import {useTimelineScroll} from '/src/components/chat-timeline/useTimelineScroll';
    import {paletteToTokens} from '/src/theme/themeTokens';import {getPresetById} from '/src/theme/themePresets';
    for(const [key,value] of Object.entries(paletteToTokens(getPresetById('codex')!.variants.light!)))document.documentElement.style.setProperty(key,value);
    const messages=(from,to)=>Array.from({length:to-from},(_,j)=>{const i=from+j;const turn={id:'turn-'+i,phase:'settled',generation:0,finalAnswer:'Answer '+i};
      return [{id:'u'+i,turn,role:'user',content:'Question '+i},{id:'a'+i,turn,role:'assistant',content:'Answer '+i}]}).flat();
    function liveRows(id,text) {
      const turn={id,phase:'answering',generation:0};
      return [{id:'user-'+id,role:'user',content:'question '+id,turn},
        {id:'reply-'+id,role:'assistant',content:'',parts:[{kind:'text',text}],turn}];
    }
    const frames = {a:createTranscriptFrame(liveRows('a','initial A')),b:createTranscriptFrame(liveRows('b','initial B'))};
    window.__publish=(id,text)=>frames[id].publishText(liveRows(id,text));
    window.__renders=0;
    function App(){const [items,setItems]=React.useState(messages(9980,10000));const [loading,setLoading]=React.useState(false);const [error,setError]=React.useState(null);
      const [frame,select]=React.useState(null);
      window.__switch=id=>select(frames[id]);
      window.__renders++;
      const scroll=React.useRef(null),content=React.useRef(null);const [container,setContainer]=React.useState(null);const [available,setAvailable]=React.useState(true);
      const navigate=useTimelineScroll(scroll,content,items,20,'fixture');
      const attach=React.useCallback(node=>{scroll.current=node;setContainer(node)},[]);
      const load=()=>{setLoading(true);setError(null);window.__pending=true;window.__resolve=()=>{setLoading(false);setItems(previous=>[...messages(Number(previous[0].id.slice(1))-20,Number(previous[0].id.slice(1))),...previous]);window.__pending=false};
        window.__reject=()=>{setLoading(false);setError('synthetic read failed');window.__pending=false}};
      window.__reset=(count)=>{setItems(messages(10000-count,10000));setAvailable(true);setError(null)};
      return <div ref={attach} data-scroll style={{height:'100vh',overflowY:'auto',padding:24,overflowAnchor:'none'}}><div ref={content}>
        <HistoryPageControl available={available} loading={loading} error={error} onLoad={load}/>
        <ChatTimeline messages={frame?[...messages(0,1),...frame.initial]:items} transcriptFrame={frame} busy={!!frame} scrollContainer={container} navigateTo={navigate} preserveAnchor={loading}/>
      </div></div>}
    createRoot(document.getElementById('root')).render(<App/>);
  `);
  const {build,preview}=await import('vite');
  if(!process.argv.includes('--reuse-build'))await build({root,configFile:false,base:'./',build:{outDir:path.join(output,'dist'),copyPublicDir:false,reportCompressedSize:false,rollupOptions:{input:path.join(output,'index.html')}}});
  const server=await preview({root,configFile:false,build:{outDir:path.join(output,'dist')},preview:{host:'127.0.0.1',port:0}});
  let browser;const results=[],errors=[];
  try{
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});
    const page=await browser.newPage({viewport:{width:1300,height:800},reducedMotion:'reduce'});page.setDefaultTimeout(30000);page.on('pageerror',e=>errors.push(e.message));
    await page.goto(server.resolvedUrls.local[0]+path.relative(root,path.join(output,'index.html')).replaceAll('\\','/'));
    await page.locator('[data-process-turn="turn-9999"]').waitFor({state:'attached'});
    for(const count of [20,40,60]){
      await page.locator('[data-scroll]').evaluate(el=>{el.dispatchEvent(new WheelEvent('wheel',{deltaY:-1000,bubbles:true}));el.scrollTop=0;el.dispatchEvent(new Event('scroll'))});
      await page.locator(`[data-process-turn="turn-${10000-count}"]`).waitFor({state:'attached'});
      await page.getByRole('button',{name:'加载更早的对话',exact:true}).click();
      await page.waitForFunction(()=>window.__pending);
      const anchor=await page.evaluate(()=>{const box=document.querySelector('[data-scroll]').getBoundingClientRect();const el=[...document.querySelectorAll('[data-process-turn]')].find(el=>el.getBoundingClientRect().bottom>box.top&&el.getBoundingClientRect().top<box.bottom);return {key:el.dataset.processTurn,top:el.getBoundingClientRect().top}});
      const started=Date.now();await page.evaluate(()=>window.__resolve());
      await page.getByRole('button',{name:'加载更早的对话',exact:true}).waitFor();
      await page.waitForFunction(({key,top})=>{const el=[...document.querySelectorAll('[data-process-turn]')].find(el=>el.dataset.processTurn===key);return el&&Math.abs(el.getBoundingClientRect().top-top)<3},anchor);
      const mounted=await page.locator('[data-process-turn]').count();
      if(count>=40)assert.ok(mounted<25,'virtualized turns remain bounded after prepending');
      results.push({beforeTurns:count,afterTurns:count+20,mounted,prependMs:Date.now()-started,anchor});
    }
    await page.locator('[data-scroll]').evaluate(el=>{el.dispatchEvent(new WheelEvent('wheel',{deltaY:-1000,bubbles:true}));el.scrollTop=0;el.dispatchEvent(new Event('scroll'))});
    await page.getByRole('button',{name:'加载更早的对话',exact:true}).click();await page.waitForFunction(()=>window.__pending);await page.evaluate(()=>window.__reject());
    await page.getByRole('status').filter({hasText:'synthetic read failed'}).waitFor();assert.ok(await page.locator('[data-process-turn]').count()>0);
    await page.screenshot({path:path.join(output,'pagination.png')});
    await page.evaluate(()=>window.__switch('a'));
    await page.getByText('initial A',{exact:true}).waitFor();
    const renders=await page.evaluate(()=>window.__renders);
    await page.evaluate(()=>window.__publish('a','live A'));
    await page.getByText('live A',{exact:true}).waitFor();
    assert.equal(await page.evaluate(()=>window.__renders),renders,'text deltas only update the timeline');
    await page.evaluate(()=>window.__switch('b'));
    await page.getByText('initial B',{exact:true}).waitFor();
    await page.evaluate(()=>{window.__publish('a','background A');window.__publish('b','live B')});
    await page.getByText('live B',{exact:true}).waitFor();
    assert.equal(await page.getByText('background A',{exact:true}).count(),0);
    await page.evaluate(()=>window.__switch('a'));
    await page.getByText('background A',{exact:true}).waitFor();
    assert.equal(await page.locator('[data-process-turn="turn-0"]').count(),1,'preserve the task intro exactly once');
    assert.deepEqual(errors,[]);console.log(JSON.stringify(results));
  }finally{fs.writeFileSync(path.join(output,'results.json'),JSON.stringify({results,errors},null,2));await browser?.close();await new Promise(resolve=>server.httpServer.close(resolve));}
}
main().catch(error=>{console.error(error);process.exitCode=1});
