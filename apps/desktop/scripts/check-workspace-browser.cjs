// Native Windows acceptance. Only the loopback provider issues browser tool calls.
// Usage from the repository root: node apps/desktop/scripts/check-workspace-browser.cjs <desktop-exe>
// Set DEEPAGENT_TEST_PLAYWRIGHT to an installed Playwright module if it is not on Node's search path.
const { desktopMainPage } = require('./desktop-main-page.cjs');
const { createServer }=require('node:http');
const { chromium }=require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');
const { spawn }=require('node:child_process');
const fs=require('node:fs');
const path=require('node:path');
const assert=require('node:assert/strict');
const exec=path.resolve(process.argv[2]);
assert(fs.existsSync(exec));
const root=path.resolve(process.env.DEEPAGENT_TEST_OUTPUT || 'target/right-browser-audit');
fs.mkdirSync(root, {recursive:true});
const data=fs.mkdtempSync(path.join(root,'native-data-'));
const port=Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16472);
const toolName='workspace_browser';
const model='desktop-screenshot-fixture';
let image, count=0, providerError, phase='seed', phaseCall, hiddenTurns=0, invokeHost, fixtureLoads=0;
const storageChecks=[];
let siteCalls=0;
const call=(action,args={})=>({type:'function_call',id:`fc_fixture${count}`,call_id:`call_fixture${count}`,name:toolName,arguments:JSON.stringify({action,...args}),status:'completed'});
const reply=(text)=>({type:'message',role:'assistant',id:'msg_fixture',status:'completed',content:[{type:'output_text',text,annotations:[]}]});
const evidence=[];
const policyCases=[];

function completion(id,item){
 const added={...item,status:'in_progress',...(item.type==='function_call'?{arguments:''}:{content:[]})};
 const base={id,object:'response',created_at:1,model};
 const events=[{type:'response.created',response:{...base,status:'in_progress',output:[]}},{type:'response.output_item.added',output_index:0,item:added}];
 if(item.type==='function_call') events.push({type:'response.function_call_arguments.delta',output_index:0,item_id:item.id,delta:item.arguments},{type:'response.function_call_arguments.done',output_index:0,item_id:item.id,arguments:item.arguments});
 events.push({type:'response.output_item.done',output_index:0,item}, {type:'response.completed',response:{...base,status:'completed',output:[item],usage:{input_tokens:25,output_tokens:6,total_tokens:31},error:null,incomplete_details:null}});
 return events.map((e,sequence_number)=>`event: ${e.type}\ndata: ${JSON.stringify({...e,sequence_number})}\n\n`).join('');
}
const server=createServer(async(req,res)=>{
 try {
  if(req.url==='/favicon.ico'){res.statusCode=204; return res.end();}
  if(req.url==='/storage-set'||req.url==='/storage-check'){
    res.setHeader('Content-Type','text/html');
    res.setHeader('Cache-Control','no-store');
    return res.end(`<script>
      ${req.url==='/storage-set'?"localStorage.setItem('testMarker','fixture')":""}
      fetch('/marker-'+(localStorage.getItem('testMarker')==='fixture'?'present':'absent'));
    </script>`);
  }
  if(['/marker-present','/marker-absent'].includes(req.url)){
    storageChecks.push(req.url);
    return res.end('ok');
  }
  if(req.url==='/site-call'){siteCalls++;return res.end('ok');}
  if(req.url==='/download-test'){
    res.setHeader('Content-Disposition','attachment; filename="fixture.txt"');
    return res.end('Browser download fixture');
  }
  if(req.url==='/v1/models'){
   res.setHeader('Content-Type','application/json'); return res.end(JSON.stringify({object:'list',data:[{id:model,object:'model',input_modalities:['text','image']}]}));
  }
  if(['/fixture-start','/fixture-next'].includes(req.url)) {
    fixtureLoads++;
    res.setHeader('Content-Type','text/html');
    return res.end(`<title>Right Browser Fixture</title><script>
      // ModelContext is a fixture. The WebView, approval and tool transport are real.
      const context = new EventTarget();
      const tool = {name:"fixture_echo",description:"Echo",source:window,origin:location.origin,
        inputSchema:{type:"object",properties:{value:{type:"number"}},required:["value"],additionalProperties:false}};
      context.getTools = async () => [tool];
      context.executeTool = async (entry,input,{signal}) => {
        if(entry !== tool || signal.aborted) throw Error();
        await fetch('/site-call');
        return JSON.stringify({echo:input.value});
      };
      Object.defineProperty(document,"modelContext",{value:context});
    </script><main style="background:#1f8bc5;color:white;font:28px Segoe UI;min-height:1200px"><h1>${req.url==='/fixture-start'?'AUDIT ENTRY':'AUDIT TARGET'}</h1><input aria-label="Test input" oninput="document.querySelector('output').textContent=event.target.value"><output></output><button onclick="document.querySelector('h1').textContent='AUDIT ACTION VERIFIED'">Apply test change</button></main>`);
  }
  if(req.url==='/files'||req.url==='/v1/files'){ req.resume(); res.statusCode=404; return res.end('{}'); }
  assert.equal(req.url,'/v1/responses');
  const chunks=[]; for await(const chunk of req) chunks.push(chunk);const body=JSON.parse(Buffer.concat(chunks));
  res.setHeader('Content-Type','text/event-stream');
  const browserTool=body.tools?.find(tool=>tool.name===toolName);
  if (!body.tools?.length) return res.end(completion('resp_title',reply('Browser fixture')));
  if (phase==='seed' || phase==='disabled' || phase==='plugin_disabled' || phase==='ai_off') {
    assert(!browserTool, 'The browser tool must be absent without an open tab or when disabled');
    hiddenTurns++;
    return res.end(completion(`resp_${phase}`,reply(`Fixture ${phase}.`)));
  }
  assert(browserTool, `Native WorkspaceBrowser tool is missing for ${phase}`);
  if (phase==='webmcp'||phase==='webmcp_deny') {
    assert(browserTool.parameters.properties.action.enum.includes('webmcp_list_tools'));
    const previous=body.input.find(item=>item.type==='function_call_output'&&item.call_id===phaseCall?.call_id);
    if (!previous) {
      count++;
      phaseCall=call('webmcp_list_tools');
    } else {
      const raw=previous.output;
      const parsed=JSON.parse(typeof raw==='string'?raw:raw.find(p=>p.type==='input_text').text);
      if (phase==='webmcp_deny'&&JSON.parse(phaseCall.arguments).action==='webmcp_call_tool') {
        assert.match(JSON.stringify(parsed),/approval denied/i);
        return res.end(completion('resp_webmcp_denied',reply('Fixture webmcp_deny.')));
      }
      const value=parsed.action?parsed:parsed.result;
      assert(value?.action,JSON.stringify(parsed).slice(0,300));
      if(value.action==='webmcp_call_tool'){
        assert.equal(value.result.echo,42);
        return res.end(completion('resp_webmcp_done',reply('Fixture webmcp.')));
      }
      assert.equal(value.tools[0].name,'fixture_echo');
      count++;
      phaseCall=call('webmcp_call_tool',{ref:value.tools[0].ref,input:{value:42}});
    }
    return res.end(completion(`resp_webmcp${count}`,phaseCall));
  }
  if (phase==='exercise') assert(!browserTool.parameters.properties.action.enum.includes('webmcp_list_tools'));
  if (phase==='plugin_stale') {
    const previous=body.input.find(item=>item.type==='function_call_output'&&item.call_id===phaseCall?.call_id);
    if (previous) {
      assert.match(JSON.stringify(previous.output), /Browser plugin is disabled|Browser tab was closed|no longer active/i);
      return res.end(completion('resp_plugin_stale',reply('Fixture stale Browser grant rejected.')));
    }
    // Revoke after the current run has already registered its tool, before invoke.
    await invokeHost('set_plugin_enabled',{id:'browser@builtin',enabled:false});
    count++;
    phaseCall=call('snapshot');
    return res.end(completion('resp_plugin_stale_call',phaseCall));
  }
  if (phase!=='exercise') {
    if (phase==='history_hidden') {
      assert(!browserTool.parameters.properties.action.enum.includes('history'));
      return res.end(completion('resp_history_hidden',reply('Fixture history_hidden.')));
    }
    if (phase==='screenshot_off') {
      assert(!browserTool.parameters.properties.action.enum.includes('screenshot'));
      return res.end(completion('resp_screenshot_off',reply('Fixture screenshot disabled.')));
    }
    const previous=body.input.find(item=>item.type==='function_call_output'&&item.call_id===phaseCall?.call_id);
    if (previous) {
      const expected=({
        history_search:/fixture-next/i,
        blocked:/blocked by workspace browser settings/i,
        site_block:/blocked by AI browser permissions/i,
        site_ask:/"loaded"/i,
        site_allow:/"loaded"/i,
        site_default:/blocked by AI browser permissions/i,
        site_stale:/approval revoked/i,
        denied:/denied by permission rule/i,
      })[phase];
      const output=typeof previous.output==='string'?previous.output:previous.output.map(part=>part.text).join('');
      assert.match(output,expected);
      return res.end(completion(`resp_${phase}`,reply(`Fixture ${phase}.`)));
    }
    count++;
    phaseCall=phase==='history_search'?call('history',{query:'fixture-next'}):phase==='blocked' || phase.startsWith('site_') ? call('navigate',{url:`http://${phase==='blocked'?'localhost':'127.0.0.1'}:${server.address().port}/fixture-next`}) : call('snapshot');
    return res.end(completion(`resp_policy${count}`,phaseCall));
  }
  const prior=body.input.find(item=>item.type==='function_call_output'&&item.call_id===`call_fixture${count}`);
  const output=prior && (typeof prior.output==='string'?prior.output:prior.output.find(part=>part.type==='input_text')?.text);
  let result;
  if (output) {
    const parsed=JSON.parse(output);
    assert.notEqual(parsed.status,'error',output);
    result=parsed.result || parsed;
    evidence.at(-1).result=result;
  }
  let next;
  switch(++count) {
   case 1: next=call('navigate',{url:`http://127.0.0.1:${server.address().port}/fixture-next`}); break;
   case 2:
    assert.equal(result.status,'loaded');
    assert(result.url.endsWith('/fixture-next'));
    next=call('snapshot'); break;
   case 3: {
    assert.match(result.text,/AUDIT TARGET/);
    const target=result.elements.find(el=>el.label==='Test input').ref;
    next=call('fill',{target,text:'tool fixture value'}); break;
   }
   case 4: next=call('snapshot'); break;
   case 5: {
    assert.match(result.text,/tool fixture value/);
    const target=result.elements.find(el=>el.label==='Apply test change').ref;
    next=call('click',{target}); break;
   }
   case 6: next=call('scroll',{delta_y:180}); break;
   case 7: assert(result.scroll_y>0); next=call('scroll',{delta_y:-180}); break;
   case 8: next=call('snapshot'); break;
   case 9: assert.match(result.text,/AUDIT ACTION VERIFIED/); next=call('screenshot'); break;
   case 10: {
    assert(Array.isArray(prior.output),'Screenshot output must be structured');
    const parts=prior.output.filter(part=>part.type==='input_image');
    assert.equal(parts.length,1);
    assert.match(parts[0].image_url,/^data:image\/png;base64,/);
    image=Buffer.from(parts[0].image_url.split(',')[1],'base64');
    const width=image.readUInt32BE(16), height=image.readUInt32BE(20);
    assert(width>0&&width<800&&height>0&&height<1200, 'Screenshot must be the WebView viewport');
    evidence.at(-1).png={width,height,bytes:image.length};
    next=reply('Fixture model received right WebView screenshot.'); break;
   }
   default: throw Error('unexpected model request');
  }
  if(next.type==='function_call') evidence.push({tool:next.name,arguments:JSON.parse(next.arguments)});
  res.end(completion(`resp_fixture${count}`,next));
 } catch(error){providerError??=error; console.error('fixture response error:',String(error).slice(0,3500)); res.statusCode=400; res.end(JSON.stringify({error:{message:'fixture assertion failed'}}));}
});
const sleep=(ms)=>new Promise(r=>setTimeout(r,ms));
async function until(fn, ms=30000){const until=Date.now()+ms;while(Date.now()<until){try{const v=await fn(); if(v)return v;}catch{}await sleep(200);}throw Error('Timed out waiting for fixture');}
server.listen(0,'127.0.0.1',async()=>{
 let app,browser,page;
 try {
  const env={...process.env,DEEPAGENT_DATA_ROOT:data,DEEPAGENT_MANAGED_SETTINGS_DIR:data,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`};
  // A process-wide WebView2 folder would override the child WebView's profile.
  delete env.WEBVIEW2_USER_DATA_FOLDER;
  env.LOCALAPPDATA=path.join(data,'local');
  env.APPDATA=path.join(data,'roaming');
  app=spawn(exec,[],{cwd:path.dirname(exec),env,stdio:['ignore','ignore','ignore']});
  await Promise.race([
    until(()=>fetch(`http://127.0.0.1:${port}/json/version`).then(res=>res.ok),60000),
    new Promise((_,reject)=>app.once('exit',code=>reject(Error(`Desktop exited during startup: ${code}`)))),
  ]);
  browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  page=await until(()=>desktopMainPage(browser),60000);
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
  const endpoint=`http://127.0.0.1:${server.address().port}/v1`;
  await page.evaluate(async({endpoint,model})=>{
   const call=(cmd,args)=>window.__TAURI_INTERNALS__.invoke(cmd,args);
   const p=await call('harness_provider_save',{provider:{channel:'Capture fixture',logo:'',modelUrl:endpoint,protocol:'responses',balanceKind:'none',enabled:true,apiKey:'fixture-key'}});
   const key={providerId:p.id,modelName:model};
   await call('harness_models_fetch',{providerId:p.id});
   await call('harness_model_set_active',{...key,active:true});
   await call('harness_model_select',key);
   await call('set_tool_search_mode',{mode:'disabled'});
   await call('set_active_permission_preset',{preset:'full_access'});
   localStorage.setItem('onboarding_complete','1');
   localStorage.setItem('deepagent:left-sidebar-open','true');
  },{endpoint,model});
  await page.reload();
  const editor=page.locator('.composer-textarea'); await editor.waitFor({timeout:60000});
  await page.getByText(model,{exact:true}).first().waitFor();
  async function send(text) {
    await editor.fill(text);
    await page.locator('.composer-send-btn--ready').click();
  }
  await send('Open a conversation for the right browser fixture.');
  await page.locator('span.whitespace-pre-wrap').getByText('Fixture seed.',{exact:true}).waitFor({timeout:60000});
  const settings=page.locator('[data-settings-category="browser"]');
  async function openSettings() {
    await page.getByRole('button',{name:/^(设置|Settings)$/}).click();
    await page.locator('[data-menu-item="settings"]:visible').click();
    const category=page.locator('[data-cat="browser"]');
    await category.waitFor({state:'attached'});
    if(await category.evaluate(el=>!!el.closest('[inert]'))){
      await page.locator('[data-sidebar-toggle="titlebar"]').click();
    }
    await category.click();
    await settings.getByRole('switch',{name:/启用内置浏览器|Enable workspace browser/}).waitFor();
  }
  async function returnToChat() {
    await page.getByRole('button',{name:/^(返回应用|Back to App)$/}).click();
    await editor.waitFor();
  }
  const invoke=(command,args)=>page.evaluate(({command,args}) => window.__TAURI_INTERNALS__.invoke(command,args), {command,args});
  invokeHost=invoke;
  await openSettings();
  const web=settings.getByRole('button',{name:/网页 URL 和链接打开位置|Open web URLs and links in/});
  const local=settings.getByRole('button',{name:/本地 URL 打开位置|Open local URLs in/});
  const full=settings.getByRole('switch',{name:/显示完整 URL|Show full URL/});
  const readPolicy=async()=>(await invoke('get_browser_settings')).policy;
  const profile=()=>invoke('browser_profile',{request:{action:'read'}});
  const initialProfile=await profile();
  assert(Array.isArray(initialProfile.extensions));
  for (const [key,name] of [['autofill',/自动填充联系方式|Autofill contact/],['password_autosave',/提示保存密码|Offer to save passwords/]]) {
    const toggle=settings.getByRole('switch',{name});
    assert.equal(typeof initialProfile[key],'boolean');
    await toggle.click();
    await until(async()=>await toggle.isEnabled() && (await profile())[key]!==initialProfile[key]);
    await toggle.click();
    await until(async()=>await toggle.isEnabled() && (await profile())[key]===initialProfile[key]);
  }
  assert(await settings.getByRole('switch',{name:/开发者模式|developer mode/}).isDisabled());
  await assert.rejects(invoke('browser_profile',{request:{action:'install',english:true,path:'not-a-picker'}}));
  await assert.rejects(invoke('browser_profile',{request:{action:'remove',id:'absent'}}),/no longer installed/);
  await settings.getByRole('button',{name:/加载解压扩展|Load unpacked/}).evaluate(el=>el.scrollIntoView({block:'center'}));
  await page.screenshot({path:path.join(root,'profile-settings.png'),animations:'disabled'});
  const transfer=settings.locator('input[type=file]');
  await transfer.setInputFiles({name:'prefs.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify({
    version:1,preferences:{local_links:'system',show_full_url:false}}))});
  const preferencesDialog=page.getByRole('dialog');
  await preferencesDialog.getByRole('checkbox').last().uncheck();
  await preferencesDialog.getByRole('button',{name:/覆盖所选项|Overwrite selected/}).click();
  await until(async()=>(await readPolicy()).local_links==='system');
  assert((await readPolicy()).show_full_url);
  await local.click();
  await page.getByRole('menuitem',{name:/内置浏览器|Built-in browser/}).click();
  await until(async()=>(await readPolicy()).local_links==='builtin');
  const devices = await invoke("browser_device_status");
  for (const key of ["cameras","microphones"]) assert(["allowed","denied","unknown"].includes(devices[key]));
  await web.click();
  await page.keyboard.press('Escape');
  assert.equal((await readPolicy()).web_links,'builtin');
  await web.click();
  await page.getByRole('menuitem',{name:/系统浏览器|System browser/}).click();
  await until(async()=>(await readPolicy()).web_links==='system');
  assert.equal((await readPolicy()).local_links,'builtin');
  await local.click();
  await page.getByRole('menuitem',{name:/系统浏览器|System browser/}).click();
  await until(async()=>(await readPolicy()).local_links==='system');
  await settings.getByRole('button',{name:/浏览器工具审批|Browser tool approval/}).click();
  await page.getByText(/^(每次人工审批|Require approval each time)$/).last().click();
  await until(async()=>(await invoke('get_browser_settings')).require_approval);
  await returnToChat();
  const addr=page.getByRole('textbox',{name:'浏览器地址'});
  async function openBrowserPanel() {
    await ensureViewport();
    const openSidebar=page.getByRole('button',{name:'打开右侧栏'});
    if (await openSidebar.isVisible()) await openSidebar.click();
    if (!(await addr.isVisible())) {
      const browserButton=page.getByRole('button',{name:/^(?:Browser|浏览器)(?:\s+Ctrl\+T)?$/i});
      await browserButton.click();
    }
  }
  async function waitForBrowserTab() {
    await openBrowserPanel();
    await addr.waitFor();
    await until(async()=> (await invoke('plugin:webview|get_all_webviews'))
      .some(view=>view.label.startsWith('workspace-browser-')),15000);
  }
  await waitForBrowserTab();
  // A native browser tab makes the workspace a multi-WebView window.
  // The desktop's own view must still be able to load the settings sections.
  for (const command of ['list_project_environments','desktop_notification_settings','dictation_snapshot','pet_get_preferences']) {
    await invoke(command);
  }
  assert.equal(await page.getByRole('button',{name:/允许 AI 控制|停止 AI 控制/}).count(),0);
  await page.evaluate(async()=>{
    window.__auditEvents=[];
    window.__auditApprovals=[];
    await window.__TAURI__.event.listen('chat://approval', async e=>{
      const p=e.payload?.payload || e.payload;
      if(p.tool==='workspace_browser') {
        window.__auditApprovals.push(p);
        if (window.__revokeBrowser) {
          window.__revokeBrowser=false;
          const invoke=window.__TAURI_INTERNALS__.invoke;
          const settings=await invoke('get_browser_settings');
          settings.policy.ai_enabled=false;
          await invoke('set_browser_settings',{settings});
          const current=await invoke('get_browser_settings');
          await invoke('set_browser_settings',{settings:{...current,policy:{...current.policy,ai_enabled:true}}});
          window.__revokedCall=p.call_id;
          return;
        }
        const approved=window.__denyAt!==window.__auditApprovals.length;
        void window.__TAURI_INTERNALS__.invoke('resolve_approval',{callId:p.call_id,approved,scope:'single_call'});
      }
    });
    await window.__TAURI__.event.listen('chat://event', e=>{
      const p=e.payload?.payload || e.payload;
      if(['tool_started','tool_completed'].includes(p.type))window.__auditEvents.push(p);
    });
  });
  phase='exercise';
  await send('Use the existing right sidebar browser tab. Navigate, click, and take a screenshot.');
  await page.getByText('Fixture model received right WebView screenshot.',{exact:true}).waitFor({timeout:45000});
  assert(image); assert.equal(count,10); assert.equal(providerError,undefined);
  assert.equal(await page.evaluate(()=>window.__auditApprovals.length),evidence.length,'Browser-specific approval must still prompt under FullAccess');
  const events=await page.evaluate(()=>window.__auditEvents);
  for(const call of evidence) {
    const start=events.find(e=>e.type==='tool_started'&&e.name===toolName&&Object.keys(call.arguments).every(key=>e.arguments?.[key]===call.arguments[key]));
    assert(start,`No start event for ${JSON.stringify(call.arguments)}`);
    const end=events.find(e=>e.type==='tool_completed'&&e.call_id===start.call_id);
    assert(end?.ok&&end.output,`No successful result event for ${start.call_id}`);
  }
  assert((await addr.inputValue()).endsWith('/fixture-next'),'Address bar must follow Harness navigation');
  async function checkDetails() {
    const turn=page.locator('[data-process-turn]').filter({hasText:'Fixture model received right WebView screenshot.'});
    const toggle=turn.locator('[data-process-toggle]');
    if (await toggle.getAttribute('aria-expanded') !== 'true') await toggle.press('Enter');
    const step=turn.getByRole('button',{name:/已查看 1 张图像|Viewed 1 image/});
    if (!(await step.isVisible())) {
      const group=turn.getByRole('button',{name:/\d+ 项操作|\d+ operations/});
      if(await group.isVisible()) await group.press('Enter');
    }
    await step.press('Enter');
    const detail=turn.locator('[data-browser-tool-details]').filter({hasText:'screenshot'});
    assert.match(await detail.getByLabel('浏览器请求参数').innerText(),/"action": "screenshot"/);
    assert.match(await detail.getByLabel('浏览器返回结果').innerText(),/"scope": "viewport"/);
    const thumb=turn.getByRole('button',{name:/预览图片|Preview image/i}).locator('img');
    await thumb.waitFor();
    const bytes=Buffer.from(await thumb.evaluate(async img=>Array.from(new Uint8Array(await (await fetch(img.src)).arrayBuffer()))));
    assert.deepEqual(bytes,image,'Provider and step preview must receive identical bytes');
  }
  await checkDetails();
  await openSettings();
  await settings.getByRole('button',{name:/浏览器工具审批|Browser tool approval/}).click();
  await page.getByText(/^(跟随系统权限|Follow system permissions)$/).last().click();
  const blockedInput=settings.getByRole('textbox',{name:/阻止域名|Blocked domains/});
  await blockedInput.fill('localhost');
  await blockedInput.press('Enter');
  await until(async()=>(await invoke('get_browser_settings')).blocked_domains.includes('localhost'));
  await returnToChat();
  let askCount=await page.evaluate(()=>window.__auditApprovals.length);
  async function runPolicyCase(nextPhase, completion, prompts=0) {
    phase=nextPhase;
    phaseCall=undefined;
    if (phase!=='disabled') await waitForBrowserTab();
    await send(`Verify browser policy: ${phase}.`);
    await page.getByText(completion,{exact:true}).waitFor({timeout:30000});
    assert.equal(providerError,undefined);
    askCount+=prompts;
    assert.equal(await page.evaluate(()=>window.__auditApprovals.length),askCount);
    policyCases.push({phase,prompts,callId:phaseCall?.call_id,completedAt:new Date().toISOString()});
  }
  const origin=`http://127.0.0.1:${server.address().port}`;
  const read=()=>invoke('get_browser_settings');
  const managed=path.join(data,'managed-settings.json');
  fs.writeFileSync(managed,JSON.stringify({browser_use:{allow_webmcp:false}}));
  assert.equal(await invoke('browser_webmcp_permitted'),false);
  const denied=await read();
  denied.policy.webmcp_enabled=true;
  await assert.rejects(invoke('set_browser_settings',{settings:denied}),/administrator/);
  fs.writeFileSync(managed,JSON.stringify({browser_use:{allow_webmcp:true}}));
  await openSettings();
  const discovery=settings.getByRole('switch',{name:/WebMCP/});
  await discovery.click();
  await until(async()=>(await readPolicy()).webmcp_enabled);
  await returnToChat();
  await waitForBrowserTab();
  const loadedBefore=fixtureLoads;
  await addr.fill(origin+'/fixture-next');
  await addr.press('Enter');
  await until(async()=>fixtureLoads>loadedBefore && (await addr.inputValue()).endsWith('/fixture-next'));
  await runPolicyCase('webmcp','Fixture webmcp.',2);
  assert.equal(siteCalls,1);
  const toolEvents=await page.evaluate(()=>window.__auditEvents);
  for (const action of ['webmcp_list_tools','webmcp_call_tool']) {
    const start=toolEvents.find(event=>event.type==='tool_started'&&event.arguments?.action===action);
    assert(start && toolEvents.some(event=>event.type==='tool_completed'&&event.call_id===start.call_id&&event.ok));
  }
  await page.evaluate(()=>{window.__denyAt=window.__auditApprovals.length+2});
  await runPolicyCase('webmcp_deny','Fixture webmcp_deny.',2);
  assert.equal(siteCalls,1,'Denied call must never reach the site');
  await openSettings();
  await discovery.click();
  await until(async()=>!(await readPolicy()).webmcp_enabled);
  await returnToChat();
  await runPolicyCase('history_search','Fixture history_search.',1);
  const initial=await read();
  await invoke('set_browser_settings',{settings:{...initial,policy:{...initial.policy,history_access:'block'}}});
  await runPolicyCase('history_hidden','Fixture history_hidden.');
  const hidden=await read();
  await invoke('set_browser_settings',{settings:{...hidden,policy:{...hidden.policy,history_access:'ask'}}});
  const stale=await read();
  assert.equal(stale.policy.history_access,'ask');
  await openSettings();
  const aiToggle=settings.getByRole('switch',{name:/允许 DeepAgent 控制|Allow DeepAgent to control/});
  await full.click();
  await until(async()=>!(await readPolicy()).show_full_url);
  await aiToggle.click();
  await until(async()=>!(await read()).policy.ai_enabled);
  await assert.rejects(invoke('set_browser_settings',{settings:stale}),/browser_settings_conflict/);
  await returnToChat();
  await waitForBrowserTab();
  await addr.fill(origin+'/fixture-start'); await addr.press('Enter');
  await until(async()=>(await invoke("browser_records")).rows.some(r=>r.url===origin+'/fixture-start'));
  const host=new URL(origin).host;
  await until(async()=>await addr.inputValue()===host);
  await addr.focus();
  await until(async()=>await addr.inputValue()===origin+'/fixture-start');
  await addr.fill(origin+'/fixture-next'); await addr.press('Enter');
  const id=(await invoke('plugin:webview|get_all_webviews')).find(view=>view.label.startsWith('workspace-browser-')).label;
  const state=()=>invoke('browser_tab_history',{id,action:'state'});
  await until(async()=>(await state()).url===origin+'/fixture-next' && (await state()).back);
  const toolbar=addr.locator('../..');
  await toolbar.getByRole('button',{name:/^(后退|Back)$/}).click();
  await until(async()=>(await state()).url===origin+'/fixture-start' && (await state()).forward);
  await toolbar.getByRole('button',{name:/^(前进|Forward)$/}).click();
  await until(async()=>(await state()).url===origin+'/fixture-next');
  const requests=fixtureLoads;
  await toolbar.getByRole('button',{name:/^(重新加载|Reload)$/}).click();
  await until(()=>fixtureLoads>requests);
  await addr.focus();
  await until(async()=>await addr.inputValue()===origin+'/fixture-next');
  await addr.fill('edited but cancelled');
  await addr.press('Escape');
  assert.equal(await addr.inputValue(),host);
  assert.equal((await state()).url,origin+'/fixture-next');
  const records=()=>invoke("browser_records");
  const update=async patch=>{
    const settings=await read();
    await invoke('set_browser_settings',{settings:{...settings,policy:{...settings.policy,...patch}}});
  };
  const directory=path.join(data,'test-downloads');
  fs.mkdirSync(directory);
  await update({selection_only:true,download_dir:directory,ask_destination:false,downloads:{[origin]:'block'}});
  const annotate=toolbar.getByRole('button',{name:/批注网页|Annotate page/});
  await annotate.click();
  const img=page.getByRole('img',{name:/批注网页|Annotate page/});
  await img.waitFor();
  await until(()=>img.evaluate(el=>el.naturalWidth>0));
  const attach=page.getByRole('button',{name:/添加到对话|Attach to conversation/});
  const stage=page.locator('[data-annotation-stage]');
  const note=stage.getByRole('textbox');
  const bubble=stage.getByRole('group');
  assert.equal(await attach.count(),0);
  assert.equal(await page.getByRole('button',{name:/整个可见区域|Entire viewport/}).count(),0);
  const box=await img.boundingBox();
  async function dragSelection(x,y,endX,endY) {
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(endX,endY,{steps:5});
    assert(!await note.isVisible());
    await page.mouse.up();
    await note.waitFor();
    assert(await note.evaluate(el=>document.activeElement===el));
  }
  const selection=stage.locator('[data-annotation-region]');
  await dragSelection(box.x+box.width*.94,box.y+box.height*.95,box.x+box.width*.55,box.y+box.height*.72);
  const above=await bubble.boundingBox();
  assert(above.y+above.height < (await selection.boundingBox()).y);
  assert(above.x+above.width <= box.x+box.width+2);
  await stage.screenshot({path:path.join(root,'annotation-above.png')});
  await note.fill('Fixture annotation');
  await page.keyboard.press('Escape');
  await note.waitFor({state:'hidden'});
  assert(await img.isVisible());
  await dragSelection(box.x+box.width*.1,box.y+box.height*.1,box.x+box.width*.6,box.y+box.height*.6);
  const below=await bubble.boundingBox(), initialRegion=await selection.boundingBox();
  assert(below.y > initialRegion.y+initialRegion.height);
  assert.equal(await note.inputValue(),'Fixture annotation');
  const corner=await stage.locator('[data-corner="se"]').boundingBox();
  await dragSelection(corner.x+corner.width/2,corner.y+corner.height/2,box.x+box.width*.7,box.y+box.height*.6);
  assert((await selection.boundingBox()).width > initialRegion.width+10);
  await dragSelection(box.x+box.width*.7,box.y+box.height*.6,box.x+box.width*.6,box.y+box.height*.6);
  await dragSelection(box.x+box.width*.3,box.y+box.height*.3,box.x+box.width*.4,box.y+box.height*.3);
  assert((await selection.boundingBox()).x > initialRegion.x+10);
  assert.equal(await note.inputValue(),'Fixture annotation');
  await page.screenshot({path:path.join(root,'annotation.png')});
  await stage.screenshot({path:path.join(root,'annotation-panel.png')});
  const original=await img.evaluate(el=>[el.naturalWidth,el.naturalHeight]);
  await note.press('Control+Enter');
  const preview=page.locator('img[alt="annotation.png"]');
  await preview.waitFor();
  const crop=await until(()=>preview.evaluate(el=>el.naturalWidth && [el.naturalWidth,el.naturalHeight]));
  assert(crop.every((size,i)=>Math.abs(size-original[i]/2)<5));
  assert.equal(await editor.inputValue(),'Fixture annotation');
  await img.waitFor({state:'hidden'});
  await page.screenshot({path:path.join(root,'composer.png')});
  await page.getByRole('button',{name:/移除图片.*annotation.png|Remove image.*annotation.png/}).click();
  await preview.waitFor({state:'hidden'});
  await editor.fill('');
  await update({selection_only:false});
  await annotate.click();
  await page.getByRole('button',{name:/整个可见区域|Entire viewport/}).click();
  await attach.click();
  await preview.waitFor();
  assert.deepEqual(await until(()=>preview.evaluate(el=>el.naturalWidth && [el.naturalWidth,el.naturalHeight])),original);
  await page.getByRole('button',{name:/移除图片.*annotation.png|Remove image.*annotation.png/}).click();
  await preview.waitFor({state:'hidden'});
  await update({selection_only:true});
  const stamp=(await invoke('browser_annotation',{id,validate:null})).stamp;
  const latestVisit=async()=>(await records()).rows.find(row=>row.status==='visit' && row.url===origin+'/fixture-next')?.id;
  const beforeReload=await latestVisit();
  assert(beforeReload);
  await toolbar.getByRole('button',{name:/^(重新加载|Reload)$/}).click();
  // The fixture server receives a request before WebView2 commits the document.
  await until(async()=>(await latestVisit())!==beforeReload);
  await assert.rejects(invoke('browser_annotation',{id,validate:stamp}),/Page changed/);
  await invoke('browser_tab_navigate',{id,url:origin+'/download-test'});
  await until(async()=>(await records()).rows.some(r=>r.status==='blocked'));
  assert.equal(fs.readdirSync(directory).length,0);
  await update({downloads:{[origin]:'allow'},download_dir:path.join(directory,'missing-folder')});
  assert.equal((await records()).directoryAvailable,false);
  await invoke('browser_tab_navigate',{id,url:origin+'/download-test'});
  await until(async()=>(await records()).rows.some(r=>r.status==='failed'));
  assert.equal(fs.readdirSync(directory).length,0);
  await update({download_dir:directory});
  assert.equal((await records()).directoryAvailable,true);
  await invoke('browser_tab_navigate',{id,url:origin+'/download-test'});
  const download=await until(async()=>(await records()).rows.find(r=>r.status==='completed'));
  assert.equal(fs.readFileSync(download.path,'utf8'),'Browser download fixture');
  await invoke('browser_clear',{kind:'downloads',since:0,id:null});
  assert(fs.existsSync(download.path));
  assert((await records()).rows.every(r=>r.status==='visit'));
  await update({downloads:{},download_dir:null,ask_destination:true});
  const visit=(await records()).rows.find(row=>row.status==='visit');
  await invoke("browser_clear",{kind:"history",id:visit.id,since:0});
  assert(!(await records()).rows.some(row=>row.id===visit.id));
  await page.evaluate(()=>localStorage.setItem('app-isolation-fixture','keep'));
  await invoke('browser_tab_navigate',{id,url:origin+'/storage-set'});
  await until(()=>storageChecks.length===1);
  assert.equal(storageChecks[0],'/marker-present');
  await invoke("browser_clear",{kind:"cache",id:null,since:0});
  await invoke('browser_tab_navigate',{id,url:origin+'/storage-check'});
  await until(()=>storageChecks.length===2);
  assert.equal(storageChecks[1],'/marker-present');
  await invoke("browser_clear",{kind:"sites",id:null,since:0});
  await invoke('browser_tab_navigate',{id,url:origin+'/storage-check'});
  await until(()=>storageChecks.length===3);
  assert.equal(storageChecks[2],'/marker-absent');
  assert.equal(await page.evaluate(()=>localStorage.getItem('app-isolation-fixture')),'keep');
  assert.equal((await readPolicy()).selection_only,true);
  await runPolicyCase('ai_off','Fixture ai_off.');
  await openSettings();
  await aiToggle.click();
  await until(async()=>(await read()).policy.ai_enabled);
  await settings.getByRole('button',{name:/^(添加|Add)$/}).first().click();
  const dialog=page.getByRole('dialog');
  const browseRule=dialog.getByRole('button',{name:/^(浏览|Browse)$/});
  const submitSite=dialog.getByRole('button',{name:/^(添加|Add)$/});
  const siteField=dialog.getByRole('textbox',{name:/^(网站|Website)$/});
  const moreRules=dialog.getByRole('button',{name:/更多选项|More options/});
  const downloadRule=dialog.getByRole('button',{name:/下载权限|Download permission/});
  assert.match(await browseRule.innerText(),/使用默认设置|Use default settings/);
  assert.equal(await downloadRule.count(),0);
  await browseRule.click({trial:true});
  const [panelBox,heading,description,field,trigger]=await Promise.all(
    [dialog,dialog.getByRole('heading'),dialog.locator('p').first(),siteField,browseRule].map(el=>el.boundingBox()));
  await browseRule.click();
  const menu=page.getByRole('menu');
  await menu.waitFor();
  assert.equal(await menu.getByRole('menuitem').count(),4);
  await page.screenshot({path:path.join(root,'add-site-menu.png'),animations:'disabled'});
  const options=await menu.boundingBox();
  assert(heading.y+heading.height<=description.y && description.y+description.height<=field.y);
  assert(field.x>panelBox.x && field.x===trigger.x && field.width===trigger.width);
  assert(Math.abs(options.x+options.width-trigger.x-trigger.width)<2 && options.width<trigger.width);
  await page.keyboard.press('Escape');
  await menu.waitFor({state:'hidden'});
  await dialog.getByRole('button',{name:/^(关闭|Close)$/}).click();
  await dialog.waitFor({state:'hidden'});
  await settings.getByRole('button',{name:/^(添加|Add)$/}).first().click();
  await siteField.fill(origin);
  assert(await submitSite.isDisabled());
  await moreRules.click();
  await downloadRule.click();
  await page.getByRole('menuitem',{name:/^(阻止|Block)$/}).click();
  assert(await submitSite.isEnabled());
  await downloadRule.click();
  await page.getByRole('menuitem',{name:/使用默认设置|Use default settings/}).click();
  assert(await submitSite.isDisabled());
  await browseRule.click();
  await page.getByRole('menuitem',{name:/^(需要批准|Require approval)$/}).click();
  await submitSite.click();
  await until(async()=>(await read()).policy.origins[origin]==='ask');
  assert.equal((await read()).policy.downloads[origin],undefined);
  await dialog.waitFor({state:'hidden'});
  await settings.locator("summary").first().click();
  const siteDiscovery=settings.getByRole('button',{name:/发现网站工具 http|Discover website tools http/});
  await siteDiscovery.click();
  await page.getByRole('menuitem',{name:/^(始终允许|Always allow)$/i}).click();
  await until(async()=>(await readPolicy()).webmcp_sites[origin]==='allow');
  await siteDiscovery.click();
  await page.getByRole('menuitem',{name:/使用默认权限|Use default permission/}).click();
  await until(async()=>!(await readPolicy()).webmcp_sites[origin] && (await readPolicy()).origins[origin]==='ask');
  await settings.getByRole('button',{name:/麦克风|Microphone/}).first().evaluate(el=>el.scrollIntoView({block:'center'}));
  assert.equal(await page.getByText('current webview is not a WebviewWindow',{exact:true}).count(),0);
  await page.screenshot({path:path.join(root,'site-settings.png'),animations:'disabled'});
  await returnToChat();
  await runPolicyCase('site_ask','Fixture site_ask.',1);
  await page.evaluate(()=>{window.__revokeBrowser=true;});
  await runPolicyCase('site_stale','Fixture site_stale.',1);
  const lateCall=await until(()=>page.evaluate(()=>window.__revokedCall));
  assert.equal(await invoke('resolve_approval',{callId:lateCall,approved:true,scope:'single_call'}).catch(()=>false),false);
  assert.equal((await read()).policy.ai_enabled,true);
  await openSettings();
  await settings.getByRole('button',{name:origin,exact:true}).click();
  await page.getByText(/^(阻止|Block)$/).last().click();
  await until(async()=>(await read()).policy.origins[origin]==='block');
  await returnToChat();
  await runPolicyCase('site_block','Fixture site_block.');
  await openSettings();
  const defaultRule=settings.getByRole('button',{name:/^(浏览|Browse)$/});
  await defaultRule.click();
  await page.getByRole('menuitem',{name:/^(阻止|Block)$/}).click();
  await until(async()=>(await read()).policy.default_access==='block');
  await settings.getByRole('button',{name:origin,exact:true}).click();
  await page.getByRole('menuitem',{name:/^(始终允许|Always allow)$/i}).click();
  await until(async()=>(await read()).policy.origins[origin]==='allow');
  await returnToChat();
  await runPolicyCase('site_allow','Fixture site_allow.');
  await openSettings();
  await settings.getByRole('button',{name:new RegExp('^(移除|Remove) '+origin)}).click();
  await until(async()=>!(await read()).policy.origins[origin]);
  await returnToChat();
  await runPolicyCase('site_default','Fixture site_default.');
  await openSettings();
  await defaultRule.click();
  await page.getByRole('menuitem',{name:/^(始终允许|Always allow)$/i}).click();
  await until(async()=>(await read()).policy.default_access==='allow');
  await returnToChat();
  const beforePluginToggle=await invoke('get_browser_settings');
  await waitForBrowserTab();
  const oldViews=(await invoke('plugin:webview|get_all_webviews')).filter(view=>view.label.startsWith('workspace-browser-'));
  assert.equal(oldViews.length,1);
  await runPolicyCase('plugin_stale','Fixture stale Browser grant rejected.');
  await until(async()=>!(await invoke('plugin:webview|get_all_webviews')).some(view=>view.label.startsWith('workspace-browser-')));
  assert.deepEqual(await invoke('get_browser_settings'),beforePluginToggle,'Plugin revocation must preserve browser policy preferences');
  await assert.rejects(invoke('browser_tab_open',{sessionId:null,url:'',bounds:{x:0,y:0,width:400,height:300}}),/Browser plugin is disabled/i);
  await assert.rejects(invoke('browser_tab_navigate',{id:oldViews[0].label,url:'https://example.com'}),/not owned|closed/i);
  phase='plugin_disabled';
  await send('Verify disabled Browser plugin.');
  await page.getByText('Fixture plugin_disabled.',{exact:true}).waitFor({timeout:30000});
  await page.keyboard.press('Control+t');
  await page.getByText('请先在插件页启用 Browser',{exact:true}).waitFor();
  assert(!(await invoke('plugin:webview|get_all_webviews')).some(view=>view.label.startsWith('workspace-browser-')));
  await invoke('set_plugin_enabled',{id:'browser@builtin',enabled:true});
  await waitForBrowserTab();
  const newViews=(await invoke('plugin:webview|get_all_webviews')).filter(view=>view.label.startsWith('workspace-browser-'));
  assert(newViews.every(view=>view.label!==oldViews[0].label),'Re-enable must create a new tab, not revive revoked references');
  await runPolicyCase('blocked','Fixture blocked.');
  await invoke('set_permission_rules',{rules:{allow:[],ask:[],deny:[toolName]}});
  await runPolicyCase('denied','Fixture denied.');
  await invoke('set_permission_rules',{rules:{allow:[],ask:[],deny:[]}});
  await openSettings();
  await settings.getByRole('switch',{name:/允许 AI 使用浏览器截图|Allow AI browser screenshots/}).click();
  await until(async()=>!(await invoke('get_browser_settings')).screenshots_enabled);
  await returnToChat();
  await runPolicyCase('screenshot_off','Fixture screenshot disabled.');
  await openSettings();
  const historyButton = settings.getByRole('button',{name:/^浏览历史记录$|^Browsing history$/});
  const actionSpacing = await historyButton.evaluate(button => {
    const row = button.closest('footer');
    const actions = [...row.querySelectorAll('button')];
    const first = actions[0].getBoundingClientRect();
    const last = actions.at(-1).getBoundingClientRect();
    const bounds = row.getBoundingClientRect();
    return {
      top: Math.round(first.top - bounds.top),
      bottom: Math.round(bounds.bottom - last.bottom),
      aligned: actions.every(action => action.offsetHeight === 32),
      fits: row.scrollWidth <= row.clientWidth,
    };
  });
  assert.deepEqual(actionSpacing, { top:12, bottom:12, aligned:true, fits:true });
  await historyButton.click();
  await dialog.getByRole('textbox').fill('fixture-start');
  await dialog.getByRole('button',{name:origin+'/fixture-start',exact:true}).first().click();
  await editor.waitFor();
  await until(async()=>{
    const views=(await invoke('plugin:webview|get_all_webviews')).filter(view=>view.label.startsWith('workspace-browser-'));
    for(const view of views){
      const current=await invoke('browser_tab_history',{id:view.label,action:'state'});
      if(current.url===origin+'/fixture-start')return true;
    }
  });
  assert.equal(await page.getByRole('button',{name:/批注网页|Annotate page/}).count(),0);
  await openSettings();
  await settings.getByRole('switch',{name:/启用内置浏览器|Enable workspace browser/}).click();
  await until(async()=>!(await invoke('get_browser_settings')).enabled);
  await returnToChat();
  await openBrowserPanel();
  await page.getByRole('status').filter({hasText:/内置浏览器已在设置中关闭|The workspace browser is disabled/}).waitFor();
  assert(!(await invoke('plugin:webview|get_all_webviews')).some(view=>view.label.startsWith('workspace-browser-')));
  await runPolicyCase('disabled','Fixture disabled.');
  assert(hiddenTurns>=2);
  const sessionId=await page.locator('.sidebar-session-row[data-session-id]').first().getAttribute('data-session-id');
  await page.reload();
  const saved=await invoke('get_browser_settings');
  assert.equal(saved.policy.web_links,'system');
  assert.equal(saved.policy.local_links,'system');
  assert.equal(saved.policy.show_full_url,false);
  assert(!saved.enabled&&!saved.screenshots_enabled&&!saved.require_approval);
  assert.deepEqual(saved.blocked_domains,['localhost']);
  await page.locator(`.sidebar-session-row[data-session-id="${sessionId}"]`).click();
  await page.locator('span.whitespace-pre-wrap').getByText('Fixture model received right WebView screenshot.',{exact:true}).waitFor({timeout:20000});
  await checkDetails();
  const replay=page.locator('[data-process-turn]').filter({hasText:'Fixture webmcp.'});
  const expand=replay.locator('[data-process-toggle]');
  if(await expand.getAttribute('aria-expanded')!=='true') await expand.press('Enter');
  const webCall=replay.getByRole('button',{name:/调用网站工具/}).last();
  if(!(await webCall.isVisible())) {
    const group=replay.getByRole('button',{name:/\d+ 项操作|\d+ operations/});
    if(await group.isVisible()) await group.press('Enter');
  }
  await webCall.press('Enter');
  const replayOutput=replay.locator('[data-browser-tool-details]').filter({hasText:'webmcp_call_tool'});
  assert.match(await replayOutput.getByLabel('浏览器返回结果').innerText(),/fixture_echo/);
  // Leave the timeline's follow-latest mode before positioning the expanded row.
  await page.mouse.move(...await page.evaluate(()=>[innerWidth*0.63,innerHeight*0.5]));
  await until(async()=>{
    const offset=await replayOutput.evaluate(el=>{
      const rect=el.getBoundingClientRect();
      return rect.top+rect.height/2-innerHeight*0.45;
    });
    if(Math.abs(offset)>45) {
      await page.mouse.wheel(0,Math.max(-950,Math.min(950,offset)));
      return false;
    }
    return replayOutput.evaluate(el=>{
      const rect=el.getBoundingClientRect();
      return el.contains(document.elementFromPoint(rect.left+rect.width/2,rect.top+rect.height/2));
    });
  });
  await page.screenshot({path:path.join(root,'webmcp-replay.png'),animations:'disabled'});
  fs.writeFileSync(path.join(root,'native-evidence.json'),JSON.stringify({
    siteCalls,webmcpDenied:true,webmcpReplayed:true,websiteToolReset:true,
    calls:evidence,policyCases,browserApprovalPrompts:askCount,pluginRevocation:true,
    webview2:initialProfile.version,autofillReadback:true,passwordAutosaveReadback:true,extensionList:true,
    importSelected:true,webmcpModelContextFixture:true,managedDeny:true,developerModeDisabled:true,
    staleGrantRejected:true,disabledIpcRejected:true,disabledShortcutRejected:true,
    reEnabledWithNewTab:true,preferencesPreserved:true,blockedDomain:true,globalDeny:true,
    screenshotDisabled:true,browserDisabled:true,replayed:true,staleWriteRejected:true,
    manualNavigationWithAiOff:true,pendingApprovalRevoked:true,removedRuleInheritsDefault:true,
    desktopSettingsWithBrowserOpen:true,
    independentLinkTargets:true,compactAddress:true,fullAddressOnFocus:true,nativeBackForward:true,nativeReload:true,
    annotationCrop:crop,originalViewport:original,blockedDownload:true,completedDownload:true,retainedFile:true,
    removedVisit:true,profileClearPreservesApp:true,historyApproval:true,historyToolHidden:true,
    storageChecks,invalidDirectoryRejected:true,deviceStatusQueried:true,
    annotationInComposer:true,staleAnnotationRejected:true,reopenedHistory:true,
    annotationAutoFocus:true,annotationFlips:true,annotationMoveResize:true,annotationFullViewport:true,
  },null,2));
  fs.writeFileSync(path.join(root,'native-viewport.png'),image);
  console.log('PASS: Browser actions and replay, WebMCP discovery, approval, denial and replay, profile preferences and selective import.');
 } catch(error){console.error(providerError??error); console.error(JSON.stringify(evidence).slice(0,5000));if(page){await page.screenshot({path:path.join(root,'failed.png')}).catch(()=>{});fs.writeFileSync(path.join(root,'failed-ui.txt'),await page.locator('body').innerText().catch(()=>''));}process.exitCode=1;}
 finally{if(browser)await browser.close().catch(()=>{});app?.kill();server.close();}
});
