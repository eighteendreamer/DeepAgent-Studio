const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
async function main(){
  const root=path.resolve(__dirname,'..'),output=path.join(root,'target/mcp-tabs-todos');fs.mkdirSync(output,{recursive:true});
  fs.writeFileSync(path.join(output,'index.html'),'<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output,'fixture.tsx'),`
    import React from 'react';import {createRoot} from 'react-dom/client';import '/src/styles.css';import '/src/i18n';
    import {MCPSettings} from '/src/components/settings/MCPSettings';import {ComposerActivityBar} from '/src/components/ComposerActivityBar';
    import {paletteToTokens} from '/src/theme/themeTokens';import {getPresetById} from '/src/theme/themePresets';
    for(const [key,value] of Object.entries(paletteToTokens(getPresetById('codex')!.variants.light!))) document.documentElement.style.setProperty(key,value);
    function App(){const [active,setActive]=React.useState(true);window.__setRunActive=setActive;
      return <div style={{width:900,padding:24}}><MCPSettings/><div style={{position:'fixed',bottom:20,right:20}}>
        <ComposerActivityBar runActive={active} todos={[{id:'one',text:'fixture task',status:'completed'}]} changes={[{path:'fixture.ts',additions:1,deletions:0,statsAvailable:true}]} gitAvailable/>
      </div></div>}
    createRoot(document.getElementById('root')!).render(<App/>);
  `);
  const api=`
    const state=window.__mcp={saves:[],probes:[],checks:[],servers:[],pending:null};
    export const listMcpServers=async()=>state.servers;
    export const mcpConnectionStatus=async(active)=>{state.checks.push(active);return []};
    export const mcpStatusCheckedSubscribe=async()=>()=>{};
    export const saveMcpServer=async value=>{state.saves.push(value);state.servers.push(value)};
    export const testMcpServer=async value=>{state.probes.push(value);return await new Promise(resolve=>{state.pending=()=>resolve({name:value.name,status:'connected',tools:Array.from({length:8},(_,i)=>({name:'fixture-tool-'+i,description:'fixture tool description that must not be rendered'}))})})};
    export const removeMcpServer=async()=>{};export const setMcpServerEnabled=async()=>{};
  `;
  const {createServer}=await import('vite');const server=await createServer({root,configFile:false,cacheDir:path.join(output,'.vite'),plugins:[{name:'mcp-tabs-fixture',enforce:'pre',load(id){if(id.replaceAll('\\','/')===path.join(root,'src/api.ts').replaceAll('\\','/'))return api}}],server:{host:'127.0.0.1',port:0,watch:{ignored:['**/target/**','**/src-tauri/**']}}});
  let browser;const errors=[];
  try{
    await server.listen();const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});const page=await browser.newPage({viewport:{width:1140,height:960},reducedMotion:'reduce'});page.on('pageerror',e=>errors.push(e.message));
    await page.goto(server.resolvedUrls.local[0]+'target/mcp-tabs-todos/index.html');
    await page.getByRole('button',{name:'添加服务器',exact:true}).click();
    assert.equal(await page.getByRole('tab',{name:'表单配置',exact:true}).getAttribute('aria-selected'),'true');
    await page.getByRole('tab',{name:'JSON 配置',exact:true}).click();
    const json=page.getByRole('textbox',{name:'JSON 配置',exact:true});
    const mysql={command:'cmd.exe',args:['/d','/c','npx','-y','fixture-server'],env:{PASSWORD:'synthetic-only'},cwd:'C:/fixture',response_limit_bytes:4096};
    await json.fill(JSON.stringify({mcpServers:{mysql}}));
    const save=page.getByRole('button',{name:'保存',exact:true}),test=page.getByRole('button',{name:'测试连接',exact:true});
    assert.equal(await save.evaluate(button=>getComputedStyle(button).color===getComputedStyle(button).backgroundColor),false,'primary action text remains readable with the application palette');
    assert.equal(await save.isDisabled(),false);assert.equal(await page.getByRole('button',{name:'填入表单',exact:true}).count(),0);
    await test.click();await page.waitForFunction(()=>!!window.__mcp.pending);
    await json.fill('{invalid');await page.evaluate(()=>window.__mcp.pending());
    await page.waitForFunction(()=>!document.querySelector('button[disabled] svg.fa-spin'));
    assert.equal(await save.isDisabled(),true);assert.equal(await page.locator('.message-notice').count(),0,'late probe must not bless edited JSON');
    await json.fill(JSON.stringify({mcpServers:{mysql}}));
    await page.getByRole('tab',{name:'表单配置',exact:true}).click();
    await page.getByPlaceholder('MCP server name').waitFor();assert.equal(await page.getByPlaceholder('MCP server name').inputValue(),'mysql');
    await page.getByPlaceholder('MCP server name').fill('mysql-edited');
    await page.getByRole('tab',{name:'JSON 配置',exact:true}).click();
    assert.equal(JSON.parse(await json.inputValue()).name,'mysql-edited');
    await json.fill(JSON.stringify({mcpServers:{one:mysql,web:{url:'https://example.invalid/mcp',headers:{Authorization:'synthetic-only'}}}}));
    assert.equal(await save.isDisabled(),true);await page.getByRole('button',{name:'web',exact:true}).click();
    await test.click();await page.waitForFunction(()=>window.__mcp.probes.length===2);await page.evaluate(()=>window.__mcp.pending());
    await page.getByRole('status').filter({hasText:'已连接，共 8 个工具'}).waitFor();
    assert.equal(await page.locator('.message-notice').count(),1);
    assert.equal(await page.getByText('fixture tool description that must not be rendered',{exact:true}).count(),0);
    assert.equal(await page.locator('ul').count(),0,'connection test must not render a tool inventory');
    await page.screenshot({path:path.join(output,'json-config.png')});
    await save.click();await page.getByRole('button',{name:'添加服务器',exact:true}).waitFor();
    const values=await page.evaluate(()=>({save:window.__mcp.saves[0],test:window.__mcp.probes[1],checks:window.__mcp.checks}));
    assert.deepEqual(values.save,values.test);assert.equal(values.save.name,'web');assert.equal(values.save.headers.Authorization,'synthetic-only');assert.ok(values.checks.every(check=>check===false),'editing settings must never initiate status probing');
    await page.getByRole('button',{name:'添加服务器',exact:true}).click();
    await page.screenshot({path:path.join(output,'form-config.png')});
    const todo=page.getByRole('button',{name:'待办，已完成 1 项，共 1 项',exact:true});await todo.click();
    await page.getByText('fixture task',{exact:true}).waitFor();
    await page.evaluate(()=>window.__setRunActive(false));
    await page.getByText('fixture task',{exact:true}).waitFor({state:'hidden'});
    assert.equal(await todo.count(),0);assert.equal(await page.getByRole('button',{name:/^变更，/}).count(),1,'file changes remain available after completion');
    await page.evaluate(()=>window.__setRunActive(true));await todo.waitFor();assert.equal(await page.getByText('fixture task',{exact:true}).count(),0,'new run must not reopen the old todo popover');
    assert.deepEqual(errors,[]);console.log('PASS: Arc tabs, automatic JSON/form sync, stale-probe isolation, multi-server test/save, no active health checks, settled todo dismissal');
  }finally{await browser?.close();await server.close();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
