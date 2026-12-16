const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname,'..'), output = path.join(root,'target/file-workspace-menu');
  fs.mkdirSync(output,{recursive:true});
  fs.writeFileSync(path.join(output,'index.html'),'<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output,'fixture.tsx'),`
    import React from 'react'; import { createRoot } from 'react-dom/client'; import '/src/styles.css'; import '/src/i18n';
    import { FileWorkspace } from '/src/components/remote/FileWorkspace'; import { AppContextMenu } from '/src/components/AppContextMenu';
    const record = (name,...args) => window.__files.calls.push({name,args});
    createRoot(document.getElementById('root')!).render(<><AppContextMenu /><div style={{width:1100,height:620,display:'flex'}}>
      <FileWorkspace connection={{id:'fixture',name:'测试服务器',host:'127.0.0.1',username:'fixture',port:22,status:'connected'}}
        onOpenTerminal={(...args) => record('terminal',...args)} onOpenFile={(...args) => record('open',...args)}
        onCopy={(...args) => record('transfer',...args)} onExternalEdit={(...args) => record('editor',...args)} onExtract={(...args) => record('extract',...args)} />
    </div></>);
  `);
  const api = `
    const state = window.__files = {calls:[], local:[{name:'local.txt',path:'D:/fixture/local.txt',isDir:false,isSymlink:false,sizeBytes:'42'}], remote:[
      {name:'alpha.txt',path:'/home/fixture/alpha.txt',isDir:false,isSymlink:false,sizeBytes:'42'},
      {name:'beta.txt',path:'/home/fixture/beta.txt',isDir:false,isSymlink:false,sizeBytes:'42'},
      {name:'folder',path:'/home/fixture/folder',isDir:true,isSymlink:false,sizeBytes:null},
      {name:'link',path:'/home/fixture/link',isDir:true,isSymlink:true,sizeBytes:null}]};
    export const sshListConnections = async () => [{id:'fixture',name:'测试服务器',host:'127.0.0.1',port:22,status:'connected'}];
    export const terminalCwd = async () => 'D:/fixture';
    export const getInvoke = () => async (command,args) => {
      state.calls.push({name:command,args});
      if(command==='file_panel_list') return {endpoint:args.endpoint,path:args.path==='.'?'/home/fixture':args.path,parent:'/',entries:args.endpoint.kind==='local'?state.local:state.remote};
      if(command==='ssh_file_metadata') return {connection_id:args.connectionId,path:args.path,kind:'file',followed_symlinks:false};
      throw Error('unexpected command '+command);
    };
    export const sshFileMetadata = async (connectionId,path) => ({connection_id:connectionId,path,kind:'file',followed_symlinks:false});
    export const sshRealpath = async () => ({});
    export const sshCreateDir = async (connectionId,path) => {state.calls.push({name:'mkdir',args:[connectionId,path]});};
    export const sshCreateFile = async (connectionId,path) => {state.calls.push({name:'create',args:[connectionId,path]});};
    export const sshRenamePath = async (connectionId,oldPath,newPath) => {state.calls.push({name:'rename',args:[connectionId,oldPath,newPath]});state.remote=state.remote.map(e=>e.path===oldPath?{...e,path:newPath,name:newPath.split('/').pop()}:e);};
    export const sshRemovePath = async (connectionId,path) => {state.calls.push({name:'remove',args:[connectionId,path]});state.remote=state.remote.filter(e=>e.path!==path);};
  `;
  const { createServer } = await import('vite');
  const server = await createServer({root,configFile:false,cacheDir:path.join(output,'.vite'),
    optimizeDeps:{entries:[]},
    plugins:[{name:'file-menu-fixture',enforce:'pre',load(id){
    const file=id.replaceAll('\\','/');
    if(file===path.join(root,'src/api.ts').replaceAll('\\','/')) return api;
    if(file===path.join(root,'src/remoteTransferObserver.ts').replaceAll('\\','/')) return 'export function observeRemoteTransfers() {return () => {}}';
  }}],server:{host:'127.0.0.1',port:0,watch:null}});
  let browser;const errors=[];
  try {
    await server.listen();
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});
    const page=await browser.newPage({viewport:{width:1140,height:700}});page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript(()=>Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{window.__copied=text;}}}));
    await page.goto(server.resolvedUrls.local[0]+'target/file-workspace-menu/index.html');
    const left=page.getByRole('region',{name:'文件面板 left'}),right=page.getByRole('region',{name:'文件面板 right'});
    const row=name=>right.getByRole('button',{name,exact:true});
    await row('alpha.txt 42 B').waitFor();
    const star=left.getByRole('button',{name:'收藏目录',exact:true});
    const favorites=left.getByRole('button',{name:'已收藏的目录',exact:true});
    const address=left.getByRole('textbox',{name:'路径',exact:true});
    const listTop=panel=>panel.locator('[data-file-list]').evaluate(el=>el.getBoundingClientRect().top);
    const top=await listTop(left);
    await star.click();
    assert.equal(await listTop(left),top,'a favorite must not push the file list down');
    assert.equal(await listTop(right),top);
    assert.equal(await star.getAttribute('aria-pressed'),'true');
    assert.equal(await right.getByRole('button',{name:'已收藏的目录',exact:true}).isDisabled(),true);
    await favorites.click();
    await page.getByRole('menuitem',{name:'D:/fixture',exact:true}).waitFor();
    await page.keyboard.press('Escape');
    await star.click();
    assert.equal(await favorites.isDisabled(),true);
    const longPath='D:/fixture/'+'long-directory/'.repeat(12)+'last';
    await page.evaluate(last=>{
      const key='remote-file-panel:v1:left:local';
      const saved=JSON.parse(localStorage.getItem(key));
      saved.favorites=[...Array.from({length:49},(_,i)=>'D:/fixture/'+i),last];
      localStorage.setItem(key,JSON.stringify(saved));
    },longPath);
    await page.reload();
    await row('alpha.txt 42 B').waitFor();
    assert.equal(await listTop(left),top);
    await favorites.click();
    const last=page.getByRole('menuitem',{name:longPath,exact:true});
    await last.waitFor();
    assert.equal(await page.getByRole('menuitem').count(),50);
    await last.hover();
    assert.ok(await last.evaluate(el=>el.parentElement.scrollTop>0 && el.parentElement.scrollWidth<=el.parentElement.clientWidth));
    await page.screenshot({path:path.join(output,'favorites.png')});
    await last.click();
    assert.equal(await address.inputValue(),longPath);
    await star.click();
    assert.equal(await star.getAttribute('aria-pressed'),'false');
    await left.getByRole('button',{name:'后退',exact:true}).click();
    assert.equal(await address.inputValue(),'D:/fixture');
    await row('alpha.txt 42 B').click({button:'right'});
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).waitFor({timeout:5000});
    assert.equal(await page.getByRole('menuitem',{name:'复制',exact:true}).count(),0,'global copy/select-all menu must not replace the file menu');
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__copied),'/home/fixture/alpha.txt');
    await right.getByRole('checkbox',{name:'选择 beta.txt',exact:true}).click();
    await left.getByRole('checkbox',{name:'选择 local.txt',exact:true}).click();
    for (const panel of [left,right]) {
      const gap = await panel.evaluate(el => el.getBoundingClientRect().bottom - el.querySelector('[data-file-list]').getBoundingClientRect().bottom);
      assert.ok(Math.abs(gap) <= 1, 'file list should reach the panel bottom after selection, gap: '+gap);
    }
    await page.screenshot({path:path.join(output,'selected-files.png')});
    await row('alpha.txt 42 B').click({button:'right'});
    await page.getByRole('menuitem',{name:'复制名称',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__copied),'alpha.txt\nbeta.txt');
    await row('alpha.txt 42 B').click({button:'right'});
    await page.getByRole('menuitem',{name:'复制到左侧',exact:true}).click();
    const transfer=await page.evaluate(()=>window.__files.calls.find(c=>c.name==='transfer'));
    assert.equal(transfer.args[0].endpoint.connectionId,'fixture');assert.equal(transfer.args[1].endpoint.kind,'local');assert.equal(transfer.args[0].selected.length,2);
    await page.getByRole('button',{name:'复制到右侧',exact:true}).click();
    await page.getByRole('button',{name:'复制到左侧',exact:true}).click();
    assert.deepEqual(await page.evaluate(()=>window.__files.calls.filter(c=>c.name==='transfer').slice(1).map(c=>c.args[0].selected.length)),[1,2]);
    await row('folder').click({button:'right'});
    await page.getByRole('menuitem',{name:'在此打开终端',exact:true}).click();
    assert.deepEqual(await page.evaluate(()=>window.__files.calls.find(c=>c.name==='terminal').args),[{kind:'ssh',connectionId:'fixture'},'/home/fixture/folder']);
    await row('link ↗').click({button:'right'});
    assert.equal(await page.getByRole('menuitem',{name:'外部编辑',exact:true}).getAttribute('data-disabled'),'');
    await page.keyboard.press('Escape');
    await left.getByRole('button',{name:'local.txt 42 B',exact:true}).click({button:'right'});
    assert.equal(await page.getByRole('menuitem',{name:'删除',exact:true}).count(),0,'do not invent host mutation APIs');
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__copied),'D:/fixture/local.txt');
    const list=right.locator('[data-file-list]');
    await list.click({button:'right',position:{x:230,y:250}});
    assert.equal(await page.getByRole('menuitem',{name:'重命名',exact:true}).count(),0);
    await page.getByRole('menuitem',{name:'新建文件夹',exact:true}).click();
    const create=page.getByRole('dialog',{name:'新建文件夹',exact:true});
    await create.getByRole('textbox').fill('new-dir');await create.getByRole('button',{name:'新建文件夹',exact:true}).click();
    await create.waitFor({state:'hidden'});
    assert.deepEqual(await page.evaluate(()=>window.__files.calls.find(c=>c.name==='mkdir').args),['fixture','/home/fixture/new-dir']);
    await row('alpha.txt 42 B').click({button:'right'});await page.getByRole('menuitem',{name:'重命名',exact:true}).click();
    const rename=page.getByRole('dialog',{name:'重命名',exact:true});
    await rename.getByRole('textbox').fill('../escape');await rename.getByRole('button',{name:'重命名',exact:true}).click();
    await rename.getByRole('alert').waitFor();assert.equal(await page.evaluate(()=>window.__files.calls.filter(c=>c.name==='rename').length),0);
    await rename.getByRole('textbox').fill('renamed.txt');await rename.getByRole('button',{name:'重命名',exact:true}).click();await rename.waitFor({state:'hidden'});
    await row('renamed.txt 42 B').waitFor();await row('renamed.txt 42 B').click({button:'right'});await page.getByRole('menuitem',{name:'删除',exact:true}).click();
    const remove=page.getByRole('dialog',{name:'删除',exact:true});
    assert.equal(await page.evaluate(()=>window.__files.calls.filter(c=>c.name==='remove').length),0,'opening confirmation must never delete');
    await remove.getByRole('button',{name:'关闭',exact:true}).click();await remove.waitFor({state:'hidden'});
    await row('renamed.txt 42 B').click({button:'right'});await page.getByRole('menuitem',{name:'删除',exact:true}).click();
    await remove.getByRole('button',{name:'再次点击确认删除',exact:true}).click();await remove.waitFor({state:'hidden'});
    assert.deepEqual(await page.evaluate(()=>window.__files.calls.find(c=>c.name==='remove').args),['fixture','/home/fixture/renamed.txt']);
    await page.setViewportSize({width:1140,height:400});
    await row('beta.txt 42 B').click({button:'right'});
    const menu=page.getByRole('menu');await menu.waitFor();
    const dimensions=await menu.evaluate(element=>({height:element.clientHeight,scroll:element.scrollHeight}));
    assert.ok(dimensions.height<=400 && dimensions.scroll>dimensions.height,'long file menu must scroll within a small window');
    await page.getByRole('menuitem',{name:'刷新',exact:true}).click();
    await page.setViewportSize({width:1140,height:700});
    await row('beta.txt 42 B').click({button:'right'});
    await page.getByRole('menuitem',{name:'复制路径',exact:true}).waitFor();
    await page.waitForFunction(() => { const menu=document.querySelector('[role="menu"]');return menu && Number(getComputedStyle(menu).opacity)>0.95; });
    await page.screenshot({path:path.join(output,'context-menu.png')});
    assert.deepEqual(errors,[]);console.log('PASS: real right-click with global menu mounted, local/remote scoping, selection, transfers, CRUD confirmation/validation');
  } finally {await browser?.close();await server.close();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
