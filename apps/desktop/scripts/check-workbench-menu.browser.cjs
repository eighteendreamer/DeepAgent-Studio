// Existing native main window; no isolated conversation, model or shell input.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
async function main(){
 const browser=await chromium.connectOverCDP(process.env.DESKTOP_AUDIT_CDP||'http://127.0.0.1:9223');
 const page=browser.contexts().flatMap(c=>c.pages()).find(p=>/localhost:1420\/$/.test(p.url()));assert.ok(page);
 const client=await page.context().newCDPSession(page),out=path.resolve(__dirname,'../target/workbench-menu');fs.mkdirSync(out,{recursive:true});
 const section=page.getByRole('region',{name:'底部终端',exact:true});
 const results=[],errors=[];page.on('pageerror',e=>errors.push(e.message));let opened=false;
 try{
  await page.locator('.app-navigation-rail').waitFor({timeout:120000});await page.keyboard.press('Escape');
  if(await page.locator('[data-workbench-bottom-toggle]').first().getAttribute('aria-expanded')!=='true'){
   await page.locator('[data-workbench-bottom-toggle]').first().click();opened=true;
  }
  await section.waitFor();
  // A tab's close button must keep its own inset, independent of the panel actions.
  for (const tab of await section.locator('[data-workbench-tab]').all()) {
   const geometry=await tab.evaluate(label=>{
    const outer=label.parentElement.getBoundingClientRect(), close=label.nextElementSibling.getBoundingClientRect();
    return {width:close.width,height:close.height,top:close.top-outer.top,bottom:outer.bottom-close.bottom,right:outer.right-close.right};
   });
   assert.equal(geometry.width,20);
   assert.equal(geometry.height,20);
   assert.ok([geometry.top,geometry.bottom,geometry.right].every(value=>Math.abs(value-3)<0.5),'close button is inset on all three sides');
  }
  for(const height of [800,600,360]){
   await client.send('Emulation.setDeviceMetricsOverride',{width:1280,height,deviceScaleFactor:1,mobile:false});await page.waitForTimeout(300);
   await section.getByRole('button',{name:'打开工具',exact:true}).click();
   const menu=page.locator('[role="menu"][aria-label="添加工作区工具"]');await menu.waitFor();await page.waitForTimeout(650);
   const geometry=await menu.evaluate(n=>{const shell=n.querySelector('[data-spring-shell]'),a=(shell??n).getBoundingClientRect();return{side:n.getAttribute('data-side'),top:a.top,bottom:a.bottom,left:a.left,right:a.right,viewportHeight:innerHeight,scrollHeight:shell?.scrollHeight,clientHeight:shell?.clientHeight}});
   assert.ok(geometry.top>=7&&geometry.bottom<=height-7,'menu fits vertically');assert.ok(geometry.left>=7&&geometry.right<=1273,'menu fits horizontally');
   assert.equal(geometry.side,'top','bottom workbench flips its picker above');
   const anchor=await section.getByRole('button',{name:'打开工具',exact:true}).boundingBox();
   assert.ok(geometry.bottom<=anchor.y+anchor.height+1,'animated shell follows the resolved top placement');
   const items=menu.getByRole('menuitem'),count=await items.count();assert.ok(count>0);
   await items.first().focus();await page.keyboard.press('End');
   await page.waitForTimeout(80);
   const last=await items.last().boundingBox();assert.ok(last.y>=0&&last.y+last.height<=height,'last menu item is reachable');
   await page.screenshot({path:path.join(out,`height-${height}.png`)});
   results.push({height,count,...geometry});await page.keyboard.press('Escape');
   await menu.waitFor({state:'hidden'});
  }
  assert.equal(errors.length,0);console.log(JSON.stringify({results,errors}));
 }finally{
  await page.keyboard.press('Escape').catch(()=>{});await client.send('Emulation.clearDeviceMetricsOverride');
  if(opened)await section.getByRole('button',{name:'收起底部终端',exact:true}).click().catch(()=>{});
  fs.writeFileSync(path.join(out,'result.json'),JSON.stringify({results,errors},null,2));await client.detach();await browser.close();
 }
}
main().catch(e=>{console.error(e);process.exitCode=1});
