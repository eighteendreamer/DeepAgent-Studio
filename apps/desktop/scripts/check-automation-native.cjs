// Run with the debug Tauri binary and Vite. The scheduler uses the process cwd.
const { createServer }=require('node:http');
const { chromium }=require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');
const { spawn }=require('node:child_process');
const fs=require('node:fs');
const path=require('node:path');
const assert=require('node:assert/strict');
const exec=path.resolve(process.argv[2]);
assert(fs.existsSync(exec));
const root=path.resolve(process.env.DEEPAGENT_TEST_OUTPUT || 'target/automation-native');
fs.mkdirSync(root, {recursive:true});
const data=fs.mkdtempSync(path.join(root,'native-data-'));
const stress=process.env.DEEPAGENT_AUTOMATION_STRESS==='1';
const duration=Number(process.env.DEEPAGENT_SOAK_SECONDS ?? 60);
let mode='normal',pending=0,peak=0;
if(stress){
 assert(Number.isFinite(duration) && duration>=0 && duration<=86400);
 const createdAt=Date.now();
 const tasks=Array.from({length:1000},(_,i)=>({
   id:crypto.randomUUID(),prompt:'fixture-'+String(i).padStart(4,'0'),cron:'* * * * *',
   createdAt:createdAt-i,recurring:true,permanent:true,
   automation:{revision:1,paused:true,exhausted:false,execution:{notification:'never'}}
 }));
 fs.mkdirSync(path.join(data,'.deepagent'));
 fs.writeFileSync(path.join(data,'.deepagent','scheduled-tasks.json'),JSON.stringify({tasks}),{flag:'wx'});
}
let port=Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16784);

const model='automation-fixture';
const fixed='gpt-5.4';
const project=path.join(data,'scheduled-project');
fs.mkdirSync(project);
const source=path.join(project,'weekly-notes.txt');
fs.writeFileSync(source,'weekly fixture');
let outputRequest;
const calls=[];
let count=0,hold=false;
let finishResponse;
const reply=(text)=>({type:'message',role:'assistant',id:'msg_fixture',status:'completed',content:[{type:'output_text',text,annotations:[]}]});


function completion(id,item){
 const added={...item,status:'in_progress',...(item.type==='function_call'?{arguments:''}:{content:[]})};
 const base={id,object:'response',created_at:1,model};
 const events=[{type:'response.created',response:{...base,status:'in_progress',output:[]}},{type:'response.output_item.added',output_index:0,item:added}];
 if(item.type==='function_call') events.push({type:'response.function_call_arguments.delta',output_index:0,item_id:item.id,delta:item.arguments},{type:'response.function_call_arguments.done',output_index:0,item_id:item.id,arguments:item.arguments});
 events.push({type:'response.output_item.done',output_index:0,item}, {type:'response.completed',response:{...base,status:'completed',output:[item],usage:{input_tokens:25,output_tokens:6,total_tokens:31},error:null,incomplete_details:null}});
 return events.map((e,sequence_number)=>`event: ${e.type}\ndata: ${JSON.stringify({...e,sequence_number})}\n\n`).join('');
}

const server=createServer(async(req,res)=>{
 if(req.url==='/v1/models'){
  res.setHeader('Content-Type','application/json');
  return res.end(JSON.stringify({object:'list',data:[model,fixed].map(id=>({id,object:'model'}))}));
 }
 if(req.url!=='/v1/responses'){res.statusCode=404;return res.end('{}');}
 const chunks=[]; for await(const chunk of req) chunks.push(chunk);
 const body=JSON.parse(Buffer.concat(chunks));
 res.setHeader('Content-Type','text/event-stream');
 if(!body.tools?.length) return res.end(completion('title',reply('Scheduled fixture')));
 count++;
 if(stress){
   if(mode==='disconnect')return res.destroy();
   if(mode==='failure'||mode==='timeout'){
     res.writeHead(mode==='timeout'?408:400,{'Content-Type':'application/json'});
     return res.end(JSON.stringify({error:{message:'Fixture unavailable',type:'invalid_request_error'}}));
   }
   pending++;
   peak=Math.max(peak,pending);
   res.once('close',()=>pending--);
   if(mode==='hold')return res.flushHeaders();
   const response=completion('stress_'+count,reply('Scheduled fixture done.'));
   return setTimeout(()=>res.end(response),mode==='batch'?2000:50);
 }
 calls.push({model:body.model,effort:body.reasoning?.effort});
 const input=JSON.stringify(body.input);
 if(input.includes('weekly-notes.txt')){
   outputRequest ??= input.match(/automation-manual-[a-f0-9-]+\.html/)?.[0];
   if(count===3 && outputRequest){
     console.log('requesting project write, tool advertised:',body.tools.some(tool=>tool.name==='write_file'))
     return res.end(completion('fixture_write',{type:'function_call',name:'write_file',id:'fc_write',
       call_id:'call_write',status:'completed',arguments:JSON.stringify({path:outputRequest,content:'<html>fixture</html>'})}))
   }
 }
 console.log('provider call',count,new Date().toISOString());
 if(hold) return res.flushHeaders();
 const response = completion('response_'+count,reply('Scheduled fixture done.'));
 const split = response.indexOf('event: response.output_item.done');
 res.write(response.slice(0,split));
 const delta = {type:'response.output_text.delta',item_id:'msg_fixture',output_index:0,
   content_index:0,delta:'Scheduled fixture',sequence_number:2};
 res.write('event: response.output_text.delta\ndata: '+JSON.stringify(delta)+'\n\n');
 finishResponse=()=>{
   res.write('event: response.output_text.delta\ndata: '+JSON.stringify({...delta,sequence_number:3,delta:' done.'})+'\n\n');
   res.end(response.slice(split).replace('"sequence_number":3','"sequence_number":5').replace('"sequence_number":2','"sequence_number":4'));
 };
});
const sleep=(ms)=>new Promise(r=>setTimeout(r,ms));
async function until(fn, ms=30000){const until=Date.now()+ms;while(Date.now()<until){try{const v=await fn(); if(v)return v;}catch{}await sleep(200);}throw Error('Timed out waiting for fixture');}
server.listen(0,'127.0.0.1',async()=>{
 let app,browser,page;
 try {
  async function launch(){
  assert(!await fetch(`http://127.0.0.1:${port}/json/version`).then(()=>true).catch(()=>false),'Choose an unused test port');
  const env={...process.env,DEEPAGENT_DATA_ROOT:data,DEEPAGENT_MANAGED_SETTINGS_DIR:data,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`};
  // A process-wide WebView2 folder would override the child WebView's profile.
  env.WEBVIEW2_USER_DATA_FOLDER=path.join(data,'webview');
  env.LOCALAPPDATA=path.join(data,'local');
  env.APPDATA=path.join(data,'roaming');
  app=spawn(exec,[],{cwd:data,env,stdio:['ignore','ignore','inherit'],windowsHide:true});
  await Promise.race([
    until(()=>fetch(`http://127.0.0.1:${port}/json/version`).then(res=>res.ok),60000),
    new Promise((_,reject)=>app.once('exit',code=>reject(Error(`Desktop exited during startup: ${code}`)))),
  ]);
  browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page=await until(()=>browser.contexts().flatMap(c=>c.pages()).find(p=>(p.url().includes('tauri.localhost/')||p.url().startsWith('http://localhost:1420/'))&&!p.url().includes('splash')&&!p.url().includes('pet')),60000);
  await page.waitForFunction(()=>typeof window.__TAURI_INTERNALS__?.invoke==='function');
  // A restored minimized window gives WebView2 a title-bar-sized viewport.
  async function ensureViewport() {
    await page.evaluate(async()=>{
      if(innerWidth>700 && innerHeight>500)return;
      await window.__TAURI_INTERNALS__.invoke('plugin:window|unminimize',{label:'main'});
      await window.__TAURI_INTERNALS__.invoke('plugin:window|maximize',{label:'main'});
    });
    await page.waitForFunction(()=>innerWidth>700 && innerHeight>500);
  }
  await ensureViewport();
  page.setDefaultTimeout(15000)
  }
  await launch()
  const endpoint=`http://127.0.0.1:${server.address().port}/v1`;
  const route=await page.evaluate(async({endpoint,model,fixed,project})=>{
   const call=(cmd,args)=>window.__TAURI_INTERNALS__.invoke(cmd,args);
   const p=await call('harness_provider_save',{provider:{channel:'Capture fixture',logo:'',modelUrl:endpoint,protocol:'responses',balanceKind:'none',enabled:true,apiKey:'fixture-key'}});
   const key={providerId:p.id,modelName:model};
   await call('harness_models_fetch',{providerId:p.id});
   await call('harness_model_set_active',{...key,active:true});
   await call('harness_model_set_active',{providerId:p.id,modelName:fixed,active:true});
   await call('harness_model_select',key);
   const bound=await call('add_project',{path:project});
   await call('set_active_project',{path:null});

   localStorage.setItem('onboarding_complete','1');
   localStorage.setItem('deepagent:left-sidebar-open','true');
   return {providerId:p.id,project:bound.path,active:await call('active_project'),
     selected:(await call('harness_active_models')).find(m=>m.modelName===fixed).displayName};
  },{endpoint,model,fixed,project});
  const invoke=(cmd,args)=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
  await page.reload();
  const editor=page.locator('.composer-textarea'); await editor.waitFor({timeout:60000});
  await page.getByText(model,{exact:true}).first().waitFor();

  page.setDefaultTimeout(10000)
  const list=()=>page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('list_scheduled_tasks'))
  if(stress){
    const result={samples:[],busyRetries:0}
    const report=()=>fs.writeFileSync(path.join(data,'stress.json'),JSON.stringify(result,null,2))
    console.log('stress report',path.basename(data))
    const retryBusy=async action=>{
      for(let attempt=0;;attempt++){
        try{return await action()}catch(error){
          if(attempt>=5 || !String(error).includes('调度器正在更新任务')) throw error
          result.busyRetries++
          report()
          await sleep(100*(attempt+1))
        }
      }
    }
    await page.locator('[data-nav=other]').click()
    const opened=performance.now()
    await page.locator('[data-nav-surface=automation]').click()
    const rows=page.locator('.au-task')
    await rows.nth(29).waitFor()
    result.openMs=Math.round(performance.now()-opened)
    result.rows=await rows.count()
    assert.equal(result.rows,30)
    const readPage=(query='',offset=0)=>invoke('scheduled_task_page',{query,filter:0,offset})
    const start=performance.now()
    const first=await readPage()
    result.pageMs=Math.round(performance.now()-start)
    assert.equal(first.rows.length,30)
    assert(first.more && first.rows.every(row=>!('prompt' in row || 'execution' in row)))
    const second=await readPage('',30)
    assert.equal(new Set([...first.rows,...second.rows].map(r=>r.id)).size,60)
    const match=await readPage('fixture-0999')
    assert.equal(match.rows.length,1)
    const detailStart=performance.now()
    const detail=await invoke('get_scheduled_task',{id:match.rows[0].id})
    result.detailMs=Math.round(performance.now()-detailStart)
    assert.equal(detail.prompt,'fixture-0999')
    const listStart=performance.now()
    const tasks=await list()
    result.fullListMs=Math.round(performance.now()-listStart)
    assert.equal(tasks.length,1000)
    await page.locator('.au-directory .au-scroll > button').last().click()
    await rows.nth(59).waitFor()
    assert.equal(await rows.count(),60)
    await page.getByRole('button',{name:'搜索任务',exact:true}).click()
    const input=page.locator('.au-directory input[type=search]')
    const stats=await page.evaluate(async()=>{
      const search=document.querySelector('.au-directory input[type=search]')
      const setter=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set
      const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve))
      const wait=async (start,check)=>{
        do{
          await frame()
          if(performance.now()-start>5000)throw Error('UI transition timed out')
        }while(!check())
        return Math.round(performance.now()-start)
      }
      let blank=0
      const long=[],searches=[],headings=[],switches=[]
      const observer=new PerformanceObserver(list=>long.push(...list.getEntries().map(e=>Math.round(e.duration))))
      observer.observe({type:'longtask'})
      for(let i=0;i<40;i++){
        const name='fixture-'+String(999-i).padStart(4,'0')
        const searchStart=performance.now()
        setter.call(search,name)
        search.dispatchEvent(new Event('input',{bubbles:true}))
        searches.push(await wait(searchStart,()=>document.querySelector('.au-task button')?.title===name))
        const switchStart=performance.now()
        document.querySelector('.au-task button').click()
        headings.push(await wait(switchStart,()=>{
          if(!document.querySelector('.au-thread,.au-empty'))blank++
          return document.querySelector('.au-bar')?.innerText.includes(name)
        }))
        switches.push(await wait(switchStart,()=>{
          const thread=document.querySelector('.au-thread:not([aria-busy=true])')
          if(!document.querySelector('.au-thread,.au-empty'))blank++
          const editor=thread?.querySelector('.composer-textarea')
          return thread?.querySelector('.au-bar')?.innerText.includes(name) &&
            editor?.getClientRects().length && !editor.disabled
        }))
        if(search.value!==name)throw Error('Search reset on selection')
      }
      observer.disconnect()
      function summarize(a){
        a.sort((x,y)=>x-y)
        return {p50:a[19],p95:a[37],max:a[39]}
      }
      return {searchMs:summarize(searches),headingMs:summarize(headings),switchMs:summarize(switches),blank,long}
    })
    Object.assign(result,stats)
    await page.screenshot({path:path.join(root,'stress.png')})
    await input.fill('')
    console.log('metrics',JSON.stringify(result))
    report()
    const run=(id,requestId=crypto.randomUUID())=>retryBusy(()=>invoke('run_scheduled_task_now',{id,requestId}))
    const history=id=>invoke('list_scheduled_task_runs',{id})
    const settled=id=>until(async()=>{const r=(await history(id))[0];return r?.finished && r},60000)
    result.faults={}
    for(const [fault,index] of [['failure',0],['timeout',998],['disconnect',999]]){
      mode=fault
      const prior=count,taskId=tasks[index].id
      const accepted=await run(taskId)
      const terminal=await settled(taskId)
      result.faults[fault]={state:terminal.state,requests:count-prior}
      report()
      assert.equal(terminal.runId,accepted.runId)
      assert.equal(terminal.state,'failed')
      assert.equal((await history(taskId)).length,1)
      assert(count>prior)
    }
    console.log('faults',result.faults)
    const missing=path.join(data,'missing-project')
    await assert.rejects(retryBusy(()=>invoke('update_scheduled_task',{...tasks[0],execution:{project:missing}})),/项目已移除或目录不可用/)
    result.invalidProjectRejected=true
    mode='batch'
    const ids=[]
    // Leave time to create the entire batch before a common minute boundary.
    if(Date.now()%60000>45000)await sleep(60500-Date.now()%60000)
    let due
    const before=count
    for(let i=0;i<6;i++){
      const t=await retryBusy(()=>invoke('create_scheduled_task',{cron:'* * * * *',recurring:false,prompt:'batch-'+i,execution:{notification:'never'}}))
      due??=t.nextRunAt
      assert.equal(t.nextRunAt,due)
      ids.push(t.id)
    }
    console.log('same-minute batch due in ms',due-Date.now())
    await sleep(Math.max(0,due-Date.now()-500))
    assert.equal(count,before)
    await until(()=>count>=before+ids.length,45000)
    for(const id of ids)assert.equal((await settled(id)).state,'succeeded')
    assert.equal(count-before,ids.length)
    result.batch={runs:ids.length,peak,elapsedMs:Date.now()-due}
    assert(peak<=3,'Exceeded automated run capacity')
    assert.equal(result.blank,0)
    console.log('batch',result.batch)
    report()
    mode='hold'
    const held=tasks.slice(1,4)
    const initialCount=count
    const running=[]
    for(const task of held)running.push(await run(task.id))
    await until(()=>count===initialCount+3)
    const waiting=await run(tasks[4].id)
    const cancel=async runId=>assert((await invoke('cancel_run',{runId})).accepted)
    await cancel(waiting.runId)
    for(const r of running)await cancel(r.runId)
    for(const t of [...held,tasks[4]])assert.equal((await settled(t.id)).state,'cancelled')
    assert.equal(count,initialCount+3)
    result.queuedCancellation=true
    report()
    const id=tasks[7].id,request=crypto.randomUUID()
    const prior=count
    const interrupted=await run(id,request)
    await until(()=>count===prior+1)
    await browser.close()
    const exited=new Promise(resolve=>app.once('exit',resolve))
    app.kill()
    await exited
    port++
    await launch()
    await page.locator('[data-nav=other]').waitFor({timeout:60000})
    result.recovered=(await settled(id)).state
    assert.match(result.recovered,/interrupt|cancel|fail/i)
    assert.equal((await run(id,request)).runId,interrupted.runId)
    assert.equal((await history(id)).length,1)
    assert.equal(count,prior+1)
    console.log('recovered',result.recovered)
    mode='normal'
    await page.locator('[data-nav=other]').click()
    await page.locator('[data-nav-surface=automation]').click()
    await page.locator('.au-task').nth(29).waitFor()
    const soak=performance.now()
    const cdp=await page.context().newCDPSession(page)
    let i=0
    do{
      const taskId=tasks[8+i%990].id
      const token=crypto.randomUUID(),baseline=count
      const accepted=await run(taskId,token)
      assert.equal((await run(taskId,token)).runId,accepted.runId)
      assert.equal((await settled(taskId)).state,'succeeded')
      assert.equal(count,baseline+1)
      const heap=await cdp.send('Runtime.getHeapUsage')
      result.samples.push({seconds:Math.round((performance.now()-soak)/1000),heapMiB:Math.round(heap.usedSize/1048576)})
      report()
      i++
      const remaining=duration*1000-(performance.now()-soak)
      if(remaining>0)await sleep(Math.min(remaining,duration>600?60000:5000))
    }while(performance.now()-soak<duration*1000)
    result.soakSeconds=Math.round((performance.now()-soak)/1000)
    assert.equal((await list()).length,1006)
    for(const batchId of ids)assert.equal((await history(batchId)).length,1)
    result.completed=true
    report()
    fs.writeFileSync(path.join(root,'stress.json'),JSON.stringify(result,null,2))
    console.log('stress passed',result.samples.length,result.soakSeconds)
    return
  }
  assert.deepEqual(await list(),[])
  await page.locator('[data-nav=other]').click()
  await page.locator('[data-nav-surface=automation]').click()
  const directory=page.locator('.au-directory .au-scroll')
  await directory.getByText('暂无自动化任务',{exact:true}).waitFor()
  const changes=await directory.evaluate(async el=>{
    const seen=[]
    const observer=new MutationObserver(()=>seen.push(el.textContent))
    observer.observe(el,{subtree:true,childList:true,characterData:true})
    await new Promise(resolve=>setTimeout(resolve,3500)) // Cover a full polling interval.
    observer.disconnect()
    return seen
  })
  assert.deepEqual(changes,[],'Background refresh should keep the empty state stable')
  await page.locator('.au-empty button').click()
  await page.getByLabel('任务说明').fill('整理项目进展')

  const button=name=>page.getByRole('button',{name,exact:true}).click()
  const menu=name=>page.getByRole('menuitem',{name,exact:true}).click()
  const action=async name=>{
    await page.locator('.au-task .au-trigger').first().click()
    await menu(name)
  }
  const task=async()=> (await list())[0]
  async function management(initial,firstRun){
    console.log('testing two windows')
    await button('任务菜单')
    await menu('在新窗口中打开')
    const other=await until(()=>browser.contexts().flatMap(c=>c.pages()).find(p=>p!==page && p.url().includes('automation='+initial.id)))
    other.setDefaultTimeout(12000)
    await other.locator('.au-thread').waitFor()
    await other.getByRole('button',{name:'任务菜单',exact:true}).click()
    await other.getByRole('menuitem',{name:'编辑定时任务…',exact:true}).click()
    await other.getByLabel('任务说明').fill('stale draft')
    const old=await task()
    await action('置顶')
    await until(async()=> (await task()).pinned)
    await other.locator('.au-task span svg').first().waitFor({state:'attached'})
    await other.getByRole('button',{name:'保存',exact:true}).click()
    await other.getByText(/任务已更新/).first().waitFor()
    assert.equal(await other.getByLabel('任务说明').inputValue(),'stale draft')
    await other.getByRole('button',{name:'取消',exact:true}).click()
    assert.equal((await task()).prompt,old.prompt)
    await assert.rejects(invoke('delete_scheduled_task',{id:old.id,revision:old.revision}),/任务已更新/)
    await action('分叉')
    const copy=await until(async()=> (await list()).find(t=>t.id!==initial.id))
    assert(copy.paused && !copy.archived && !copy.pinned && !copy.lastRun && !copy.nextRunAt)
    assert.deepEqual(copy.execution,old.execution)
    await other.locator('.au-task').filter({hasText:'分叉'}).waitFor()
    await page.locator('.au-task').filter({hasText:'分叉'}).locator('.au-trigger').click()
    await menu('删除')
    await button('删除')
    await until(async()=> (await list()).length===1)
    await page.locator('.au-task button').first().click()
    await action('归档')
    const archived=await until(async()=>{const t=await task();return t.archived && t})
    assert(archived.paused && !archived.nextRunAt)
    await other.locator('.au-directory h2').getByText('已归档').waitFor()
    await assert.rejects(invoke('run_scheduled_task_now',{id:initial.id,requestId:crypto.randomUUID()}),/取消归档/)
    if(firstRun){
      await page.evaluate(async payload=>{
        const {emit}=await import('/node_modules/@tauri-apps/api/event.js')
        await emit('deepagent:open-scheduled-run',payload)
      },[initial.id,firstRun.runId])
      await button('执行记录')
      await page.locator('.au-run[aria-current=true]').filter({hasText:'定时运行'}).waitFor()
      await button('关闭菜单')
    }
    await page.screenshot({path:path.join(root,'archived.png')})
    await action('取消归档')
    await until(async()=>!(await task()).archived)
    assert((await task()).paused)
    await action('取消置顶')
    await until(async()=>!(await task()).pinned)
    console.log('two-window management passed')
  }
  if(process.env.DEEPAGENT_MANAGEMENT_ONLY){
    await button('取消')
    const saved=await invoke('create_scheduled_task',{cron:'0 0 1 1 *',prompt:'管理测试',recurring:true})
    await page.locator('.au-task button').first().click()
    await management(saved)
    return
  }
  await button('任务模式')
  await menu('实际调度')
  await button('重复周期')
  await menu('自定义')
  await page.getByLabel('Cron').fill('* * * * *')
  await page.locator('.au-dialog summary').click()
  await button('选择模型')
  await page.getByRole('menuitem',{name:/Capture fixture/}).hover()
  await menu(route.selected || fixed)
  await button('推理强度')
  await menu('高')
  await button('执行项目')
  await menu('scheduled-project')
  await button('执行权限')
  await menu('只读')
  await button('通知')
  await menu('每次运行后')
  await page.screenshot({path:path.join(root,'execution.png')})
  await button('创建并启用')
  const initial=await until(task)
  const receipt=page.locator('.au-thread [data-chat-scroll]').getByText(/^已启用自定义计划，下次执行时间为/)
  await receipt.waitFor()
  await page.screenshot({path:path.join(root,'receipt.png')})
  assert.deepEqual(initial.execution,{model:{providerId:route.providerId,modelName:fixed,reasoningEffort:'high'},
    project:route.project,readOnly:true,reuseSession:false,notification:'always',sources:[],outputs:[]})
  const due=initial.nextRunAt
  console.log('next slot',new Date(due).toISOString(), 'in ms',due-Date.now())
  assert(due-Date.now()<=60000)
  await until(()=>count===1,85000)
  assert(Date.now()>=due)
  assert.deepEqual(calls[0],{model:fixed,effort:'high'})
  assert.equal((await invoke('harness_model_selection')).modelName,model)
  assert.equal(await invoke('active_project'),route.active)
  const firstSession=(await task()).lastRun.sessionId
  const firstRun=(await task()).lastRun
  assert.equal((await invoke('list_sessions')).find(s=>s.id===firstSession)?.project,path.basename(route.project))
  let thread=page.locator('.au-thread [data-chat-scroll]')
  try {
    await thread.getByText('Scheduled fixture',{exact:true}).first().waitFor()
    assert.equal(await receipt.count(),1)
  } catch(error) {
    console.log('stored events',await page.evaluate(async runId=>
      (await window.__TAURI_INTERNALS__.invoke('run_events',{runId})).map(row=>[row.sequence,row.event_type]),(await task()).lastRun.runId))
    throw error
  }
  assert.equal((await task()).lastRun.finished,false)
  await page.screenshot({path:path.join(root,'stream.png')})
  finishResponse()
  await until(async()=> (await task()).lastRun?.finished)
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  console.log('scheduled result',(await task()).lastRun)
  await page.locator('.au-task').filter({hasText:'已完成'}).waitFor()
  await page.screenshot({path:path.join(root,'completed.png')})
  await action('暂停')
  await until(async()=> (await task()).paused)
  await browser.close()
  const exited=new Promise(resolve=>app.once('exit',resolve))
  app.kill()
  await exited
  port++
  await launch()
  thread=page.locator('.au-thread [data-chat-scroll]')
  await page.locator('[data-nav=other]').click()
  await page.locator('[data-nav-surface=automation]').click()
  await page.locator('.au-directory h2').getByText('已暂停').waitFor()
  await page.evaluate(async()=>{
    window.fixtureNotices=[];
    const {listen}=await import('/node_modules/@tauri-apps/api/event.js');
    await listen('deepagent:scheduled-notice',e=>window.fixtureNotices.push(e.payload));
  })
  await page.locator('.au-task button').first().click()
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  assert.equal((await task()).nextRunAt,null)
  assert.deepEqual((await task()).execution,initial.execution)
  await sleep(Math.max(0,due+67000-Date.now()))
  assert.equal(count,1,'Paused schedule must stay idle across a minute boundary')
  await action('编辑')
  await page.getByLabel('任务说明').fill('整理项目进展 2')
  await button('保存')
  await until(async()=> (await task()).prompt.endsWith('2'))
  assert.equal((await task()).id,initial.id)
  hold=true
  await action('立即运行')
  await until(()=>count===2)
  assert.deepEqual(calls[1],calls[0])
  const secondSession=(await task()).lastRun.sessionId
  assert.notEqual(firstSession,secondSession)
  assert((await task()).paused)
  await action('停止本次运行')
  await until(async()=> (await task()).lastRun?.finished)
  console.log('stopped result',(await task()).lastRun)
  assert.match((await task()).lastRun.state,/cancel/i)
  await page.locator('.au-task').filter({hasText:'已取消'}).waitFor()
  await button('执行记录')
  const rows = page.locator('.au-run')
  await rows.nth(1).waitFor()
  assert.match(await rows.first().innerText(),/手动运行/)
  assert.match(await rows.nth(1).innerText(),/定时运行/)
  await rows.nth(1).click()
  await page.locator('.au-panel').waitFor({state:'hidden'})
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  const draft=page.locator('.au-thread .composer-textarea')
  await draft.fill('only for the scheduled session')
  await button('执行记录')
  await rows.nth(1).waitFor()
  await page.screenshot({path:path.join(root,'history.png')})
  await rows.first().click()
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor({state:'hidden'})
  assert.equal(await draft.inputValue(),'')
  await button('执行记录')
  await rows.nth(1).click()
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  assert.equal(await draft.inputValue(),'only for the scheduled session')
  await page.locator('.au-panel').waitFor({state:'hidden'})
  await page.screenshot({path:path.join(root,'stopped.png')})
  const update=async changes=>{
    const t=await task()
    return invoke('update_scheduled_task',{...t,execution:{...t.execution,...changes}})
  }
  await assert.rejects(update({sources:[{kind:'folder',path:data}]}),/来源/)
  await assert.rejects(update({sources:[{kind:'plugin',id:'missing-fixture'}]}),/插件/)
  await assert.rejects(update({outputs:['site']}),/只读/)
  await update({sources:[{kind:'file',path:source}],readOnly:false})
  await page.waitForTimeout(3500)
  await button('任务信息')
  await page.getByText('weekly-notes.txt',{exact:true}).waitFor()
  await button('添加输出内容')
  await menu('创建站点')
  await until(async()=> (await task()).execution.outputs.includes('site'))
  await page.screenshot({path:path.join(root,'bound.png')})
  await button('关闭菜单')
  await action('编辑')
  await page.locator('.au-dialog summary').click()
  await page.getByLabel('每次运行时都开启新聊天').click()
  await button('保存')
  await until(async()=> (await task()).execution.reuseSession)
  hold=false
  const previous=finishResponse
  await action('立即运行')
  await until(()=>finishResponse!==previous)
  assert.equal((await task()).lastRun.sessionId,secondSession)
  finishResponse()
  await until(async()=> (await task()).lastRun.finished)
  assert.deepEqual(calls[2],calls[0])
  const last=(await task()).lastRun
  assert.equal(outputRequest,'automation-'+last.runId+'.html')
  const files=()=>invoke('scheduled_output_files',{id:initial.id,runId:last.runId})
  const outputPath=path.join(project,outputRequest)
  assert.equal(fs.readFileSync(outputPath,'utf8'),'<html>fixture</html>')
  assert.deepEqual(await files(),[outputPath])
  await button('执行记录')
  const artifact=page.locator('.au-panel').getByTitle('复制路径 · '+outputPath,{exact:true})
  await artifact.waitFor()
  assert.equal(await artifact.evaluate(el=>el.scrollWidth<=el.clientWidth+1),true)
  await page.waitForTimeout(2800)
  await page.screenshot({path:path.join(root,'artifact.png')})
  await button('关闭菜单')
  assert.deepEqual(await page.evaluate(()=>window.fixtureNotices),[[initial.id,last.runId,'completed']])
  await management(initial,firstRun)
  const key={providerId:route.providerId,modelName:fixed}
  await invoke('harness_model_set_active',{...key,active:false})
  await assert.rejects(invoke('run_scheduled_task_now',{id:initial.id,requestId:crypto.randomUUID()}),/任务模型/)
  await invoke('harness_model_set_active',{...key,active:true})
  assert.equal((await invoke('harness_model_selection')).modelName,model)
  await action('恢复')
  await until(async()=> (await task()).nextRunAt>Date.now())
  assert.equal(count,4)
  await action('删除')
  await button('删除')
  await until(async()=>!(await task()))
  assert.equal(count,4)
  console.log('automation lifecycle passed')
 } catch(e) {
  console.error(e)
  if(page)await page.screenshot({path:path.join(root,'failed.png')}).catch(()=>{})
  process.exitCode=1
 } finally {
  if(browser)await browser.close().catch(()=>{})
  app?.kill()
  server.closeAllConnections()
  server.close()
 }
})
