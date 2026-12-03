// Native regression against the existing Tauri window and current user data.
// Saves only layout metrics; no model request, isolated conversation or DB copy.
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const {chromium}=require(process.env.TERMINAL_PLAYWRIGHT||'playwright');
async function main(){
 const out=path.resolve(__dirname,'../target/window-restore');fs.mkdirSync(out,{recursive:true});
 const browser=await chromium.connectOverCDP(process.env.DESKTOP_AUDIT_CDP||'http://127.0.0.1:9223');
 const page=browser.contexts().flatMap(c=>c.pages()).find(p=>/localhost:1420\/$/.test(p.url()));assert.ok(page);
 const result={cycles:[]},errors=[];let saved;
 page.on('pageerror',e=>errors.push(e.message));
 page.on('console',message=>{if(message.type()==='error'&&message.text().startsWith('directory viewport state'))errors.push(message.text())});
 const native=action=>page.evaluate(action=>window.__TAURI__.window.getCurrentWindow()[action](),action);
 const panel=page.locator('#app-directory-panel');
 const toggle=page.locator('[data-sidebar-toggle="titlebar"]');
 const settle=()=>page.waitForTimeout(850);
 try{
  await page.reload();await page.locator('.app-navigation-rail').waitFor({timeout:120000});
  saved=await page.evaluate(()=>({sidebar:localStorage.getItem('deepagent:left-sidebar-open'),debug:localStorage.getItem('deepagent:project-map-debug-button-visible'),debugEnabled:localStorage.getItem('deepagent:project-map-debug')}));
  const originallyCollapsed=await panel.getAttribute('data-collapsed')!==null;
  result.originallyCollapsed=originallyCollapsed;
  for(const collapsed of [false,true]){
   if((await panel.getAttribute('data-collapsed')!==null)!==collapsed){await toggle.click();await settle();}
   const before=await panel.evaluate(n=>({width:n.getBoundingClientRect().width,grow:n.style.flexGrow,collapsed:n.hasAttribute('data-collapsed')}));
   for(const delay of [500,50,500]){
    await page.evaluate(()=>{
     const panel=document.getElementById('app-directory-panel');const events=[];
     const sample=kind=>{const group=panel.closest('[data-slot="resizable-panels"]');events.push({kind,w:innerWidth,h:innerHeight,width:panel.getBoundingClientRect().width,grow:panel.style.flexGrow,collapsed:panel.hasAttribute('data-collapsed'),free:panel.hasAttribute('data-free'),overlay:group.getAttribute('data-overlay')})};
     const observer=new MutationObserver(()=>sample('mutation'));observer.observe(panel,{attributes:true,attributeFilter:['style','data-collapsed','data-free']});
     const resize=()=>sample('resize');window.addEventListener('resize',resize);
     window.__windowRestore={events,stop(){observer.disconnect();window.removeEventListener('resize',resize)}};
    });
    await native('minimize');await new Promise(resolve=>setTimeout(resolve,delay));await native('unminimize');await settle();
    const events=await page.evaluate(()=>{window.__windowRestore.stop();return window.__windowRestore.events});
    const after=await panel.evaluate(n=>({width:n.getBoundingClientRect().width,grow:n.style.flexGrow,collapsed:n.hasAttribute('data-collapsed')}));
    result.cycles.push({collapsed,delay,before,after,events});
    assert.equal(after.collapsed,collapsed);assert.ok(Math.abs(after.width-before.width)<1,'restore keeps the previous width');
    assert.ok(events.every(e=>e.collapsed===collapsed),'native minimize must not toggle collapsed state');
    assert.ok(events.every(e=>e.grow===before.grow&&!e.free),'native restore must not start a collapse/expand spring');
   }
  }
  // Settings need their directory visible; finally restores the original preference.
  if(await panel.getAttribute('data-collapsed')!==null){await toggle.click();await settle();}
  // The global radius transform must preserve the semantic pill token.
  await page.keyboard.press('Control+,');await page.locator('[data-cat="project_map_debug"]').click();
  const section=page.locator('[data-settings-category="project_map_debug"]'),control=section.getByRole('switch');await control.waitFor();
  const previous=await control.getAttribute('aria-checked');result.switches=[];
  for(let i=0;i<2;i++){
   await control.click();await page.waitForTimeout(400);
   const geometry=await control.evaluate(n=>{const track=n.querySelector('span'),thumb=track.firstElementChild,a=track.getBoundingClientRect(),b=thumb.getBoundingClientRect();return{checked:n.getAttribute('aria-checked'),trackRadius:getComputedStyle(track).borderRadius,trackCorner:getComputedStyle(track).getPropertyValue('corner-shape'),thumbCorner:getComputedStyle(thumb).getPropertyValue('corner-shape'),inside:b.left>=a.left&&b.right<=a.right}});
   // Chromium may serialize the round keyword as its equivalent superellipse(1).
   result.switches.push(geometry);assert.match(geometry.trackCorner,/^(?:round|superellipse\(1\))$/);assert.match(geometry.thumbCorner,/^(?:round|superellipse\(1\))$/);assert.ok(geometry.inside);
   await page.screenshot({path:path.join(out,`switch-${i}.png`)});
  }
  assert.equal(await control.getAttribute('aria-checked'),previous);assert.equal(errors.length,0);result.errors=errors;
 }finally{
  await native('unminimize').catch(()=>{});
  await page.evaluate(()=>window.__windowRestore?.stop()).catch(()=>{});
  if(saved)await page.evaluate(saved=>{for(const [key,value]of [['deepagent:left-sidebar-open',saved.sidebar],['deepagent:project-map-debug-button-visible',saved.debug],['deepagent:project-map-debug',saved.debugEnabled]]){if(value===null)localStorage.removeItem(key);else localStorage.setItem(key,value)}},saved).catch(()=>{});
  fs.writeFileSync(path.join(out,'result.json'),JSON.stringify(result,null,2));await page.reload().catch(()=>{});await browser.close();
 }
 console.log(JSON.stringify({cycles:result.cycles.map(({collapsed,delay,before,after,events})=>({collapsed,delay,before,after,layoutEvents:events.length})),switches:result.switches,errors}));
}
main().catch(e=>{console.error(e);process.exitCode=1});
