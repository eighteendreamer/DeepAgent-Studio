// Exercise the actual knowledge view and Arc drawer without accessing user data.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict'),ts=require('typescript');
const {chromium}=require(process.env.THEME_TEST_PLAYWRIGHT || 'playwright');
delete process.env.NODE_PATH;
const root=path.resolve(__dirname,'..'),output=path.join(root,'target/knowledge-drawer');
fs.mkdirSync(output,{recursive:true});
fs.writeFileSync(path.join(output,'index.html'),'<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./main.tsx"></script></body></html>');
fs.writeFileSync(path.join(output,'main.tsx'),`
import React,{useState} from 'react';import {createRoot} from 'react-dom/client';
import '../../src/i18n';import '../../src/icons';import '../../src/styles.css';
import {KnowledgeView} from '../../src/components/KnowledgeView';
import {SurfaceVisibility} from '../../src/components/ui/SurfaceVisibility';
import {ThemeProvider} from '../../src/theme/ThemeProvider';
import {bootstrapTheme} from '../../src/theme/themeBootstrap';import {defaultV2State} from '../../src/theme/themeStorage';
const params=new URLSearchParams(location.search),state=defaultV2State();state.mode=params.get('mode')||'light';
const canvas=document.createElement('canvas');canvas.width=64;canvas.height=64;const ctx=canvas.getContext('2d');ctx.fillStyle='#477992';ctx.fillRect(0,0,32,64);ctx.fillStyle='#a17548';ctx.fillRect(32,0,32,64);
state.preferences.backgroundImage=params.get('wallpaper')==='on'?{name:'fixture.png',dataUrl:canvas.toDataURL()}:null;state.preferences.backgroundStrength=70;
localStorage.setItem('deepagent:theme:v2',JSON.stringify(state));localStorage.setItem('i18nextLng','zh');bootstrapTheme();
function Fixture(){const [visible,setVisible]=useState(true);window.setFixtureVisible=setVisible;
return <div className="h-screen app-content-frame"><main className="app-main-surface flex-1 h-full"><SurfaceVisibility.Provider value={visible}><div hidden={!visible} className="h-full"><KnowledgeView/></div></SurfaceVisibility.Provider></main></div>}
createRoot(document.getElementById('root')).render(<ThemeProvider><Fixture/></ThemeProvider>);
`);
const entries=Array.from({length:60},(_,i)=>({id:`global:fixture-${i}`,title:`知识条目 ${i}：抽屉覆盖测试`,body:'正文内容，用于检查独立滚动。\n'.repeat(80),tags:['fixture','drawer'],kind:'note',scope:'global',created_at:0,updated_at:0}));
async function run(){
 const {createServer}=await import('vite');
 const server=await createServer({root,configFile:path.join(root,'vite.config.ts'),logLevel:'error',cacheDir:path.join(output,'vite-cache'),optimizeDeps:{entries:[path.join(output,'index.html')]},server:{host:'127.0.0.1',port:1436,strictPort:true,watch:null},plugins:[{name:'drawer-fixture',enforce:'pre',transform(source,id){
  id=id.replace(/\\/g,'/');
  if(id.endsWith('/src/components/KnowledgeView.tsx')) return source.replace('useState<ViewMode>("graph")','useState<ViewMode>("list")');
  if(!id.endsWith('/src/api.ts')) return null;
  const ast=ts.createSourceFile(id,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS),edits=[];
  for(const node of ast.statements) if(ts.isFunctionDeclaration(node)&&node.body&&['kbList','kbListDrafts'].includes(node.name?.text)) edits.push({start:node.body.getStart(ast),end:node.body.end,text:`{return ${JSON.stringify(node.name.text==='kbList'?entries:[])};}`});
  for(const edit of edits.reverse())source=source.slice(0,edit.start)+edit.text+source.slice(edit.end);return source;
 }}]});
 let browser,page;
 try{await server.listen();browser=await chromium.launch({headless:true,executablePath:'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'});page=await browser.newPage({viewport:{width:1440,height:900}});
 const errors=[];page.on('pageerror',error=>errors.push(error.message));
 for(const mode of ['light','dark'])for(const wallpaper of ['on','off']){
  const label=`${mode}-${wallpaper}`;await page.goto(`http://127.0.0.1:1436/target/knowledge-drawer/index.html?mode=${mode}&wallpaper=${wallpaper}`,{waitUntil:'networkidle',timeout:180000});
  const list=page.locator('.knowledge-list');let row=list.locator(':scope > button').first();await row.waitFor();
  const before=await list.evaluate(node=>({width:node.getBoundingClientRect().width,columns:getComputedStyle(node).gridTemplateColumns}));
  await page.screenshot({path:path.join(output,`${label}-before.png`)});await row.click();
  const drawer=page.locator('[data-slot="arc-drawer"]');await drawer.waitFor();await page.waitForTimeout(450);
  const after=await list.evaluate(node=>({width:node.getBoundingClientRect().width,columns:getComputedStyle(node).gridTemplateColumns}));assert.deepEqual(after,before,'opening must not reflow the list');
  const rect=await drawer.boundingBox();assert.ok(rect.width<=480.5);assert.ok(Math.abs(rect.x+rect.width-1440)<1);
  const coveredListVisible=await list.evaluate((node,x)=>document.elementsFromPoint(x,200).some(element=>node.contains(element)),rect.x+20);
  assert.equal(coveredListVisible,false,'list pixels underneath the translucent drawer must be clipped');
  const scrollBefore=await list.evaluate(node=>node.parentElement.scrollTop);
  await drawer.locator('pre').hover();await page.mouse.wheel(0,300);await page.waitForTimeout(150);
  assert.equal(await list.evaluate(node=>node.parentElement.scrollTop),scrollBefore,'drawer scroll must not move the list');
  await page.screenshot({path:path.join(output,`${label}-open.png`)});
  row=list.locator(':scope > button').nth(1);await row.click();
  await drawer.getByRole('heading',{name:entries[1].title,exact:true}).waitFor();
  await drawer.getByRole('button',{name:'编辑',exact:true}).click();await drawer.locator('textarea').waitFor();
  await drawer.locator('[aria-labelledby="knowledge-field-kind"]').click();await page.getByRole('menuitem',{name:'命令',exact:true}).click();
  assert.equal(await drawer.count(),1,'nested select must retain the drawer');await drawer.getByRole('button',{name:'取消',exact:true}).click();await drawer.locator('pre').waitFor();
  await drawer.getByRole('button',{name:'删除',exact:true}).click();await page.locator('#knowledge-delete-title').waitFor();await page.keyboard.press('Escape');
  await page.locator('#knowledge-delete-title').waitFor({state:'detached',timeout:3000});assert.equal(await drawer.count(),1,'Escape must only dismiss delete confirmation');
  await drawer.getByRole('button',{name:'关闭',exact:true}).click();await drawer.waitFor({state:'detached'});
  assert.equal(await row.evaluate(node=>node===document.activeElement),true,'closing returns focus');
  await row.click();await drawer.waitFor();await page.waitForTimeout(450);
  const heading=await drawer.getByRole('heading').boundingBox();await page.mouse.move(heading.x+20,heading.y+15);await page.mouse.down();await page.mouse.move(heading.x+260,heading.y+15,{steps:10});await page.mouse.up();await drawer.waitFor({state:'detached'});
  await page.getByRole('button',{name:'新建条目',exact:true}).click();await drawer.locator('textarea').waitFor();await drawer.locator('input').first().fill('新建知识');await drawer.locator('textarea').fill('知识正文');await drawer.getByRole('button',{name:'保存',exact:true}).click();await drawer.locator('pre').waitFor();assert.match(await drawer.locator('pre').textContent(),/知识正文/);
  await page.evaluate(()=>window.setFixtureVisible(false));await drawer.waitFor({state:'detached'});await page.evaluate(()=>window.setFixtureVisible(true));
  console.log(label+': layout, nested select/delete, focus, drag, save, hidden view passed');
 }
 for(const width of [760,420]){await page.setViewportSize({width,height:760});await page.goto('http://127.0.0.1:1436/target/knowledge-drawer/index.html?mode=light&wallpaper=on',{waitUntil:'networkidle'});const list=page.locator('.knowledge-list');const before=await list.evaluate(node=>node.getBoundingClientRect().width);await list.locator(':scope > button').first().click();const drawer=page.locator('[data-slot="arc-drawer"]');await drawer.waitFor();await page.waitForTimeout(450);assert.equal(await list.evaluate(node=>node.getBoundingClientRect().width),before);const rect=await drawer.boundingBox();assert.ok(rect.x>=-.5&&rect.x+rect.width<=width+.5);await page.screenshot({path:path.join(output,`width-${width}.png`)});await page.keyboard.press('Escape');await drawer.waitFor({state:'detached'});console.log('width '+width+': passed');}
 assert.deepEqual(errors,[]);console.log(JSON.stringify({output,errors}));
 }catch(error){if(page){await page.screenshot({path:path.join(output,'failure.png')});fs.writeFileSync(path.join(output,'failure.html'),await page.content());}throw error;}finally{await browser?.close();await server.close();}
}
run().catch(error=>{console.error(error);process.exitCode=1;});
