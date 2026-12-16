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
  assert.deepEqual(await list(),[])
  await page.locator('[data-nav=other]').click()
  await page.locator('[data-nav-surface=automation]').click()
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
      await button('关闭侧栏')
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
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  const draft=page.locator('.au-thread .composer-textarea')
  await draft.fill('only for the scheduled session')
  await page.screenshot({path:path.join(root,'history.png')})
  await rows.first().click()
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor({state:'hidden'})
  assert.equal(await draft.inputValue(),'')
  await rows.nth(1).click()
  await thread.getByText('Scheduled fixture done.',{exact:true}).first().waitFor()
  assert.equal(await draft.inputValue(),'only for the scheduled session')
  await button('关闭侧栏')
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
  await button('关闭侧栏')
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
  await button('关闭侧栏')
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
