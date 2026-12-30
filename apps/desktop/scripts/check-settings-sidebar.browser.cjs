// Real settings layout, instrumented only for observation; never reads user data.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require(process.env.THEME_TEST_PLAYWRIGHT || 'playwright');
delete process.env.NODE_PATH;
const root = path.resolve(__dirname, '..');
const output = path.join(root, 'target/settings-sidebar');
const baseline = process.argv.includes('--baseline');
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./main.tsx"></script></body></html>');
fs.writeFileSync(path.join(output, 'main.tsx'), `
import React,{useState,useMemo} from 'react';import {createRoot} from 'react-dom/client';
import '../../src/i18n';import '../../src/icons';import '../../src/styles.css';
import {SettingsSidebar} from '../../src/components/SettingsSidebar';
import {UsageSettings} from '../../src/components/settings/UsageSettings';
import {GeneralSettings} from '../../src/components/settings/GeneralSettings';
import {ResizablePanel,ResizablePanels} from '../../src/components/arc/resizable-panels/resizable-panels';
import {ThemeProvider} from '../../src/theme/ThemeProvider';
import {bootstrapTheme} from '../../src/theme/themeBootstrap';import {defaultV2State} from '../../src/theme/themeStorage';
window.__audit={sidebarRenders:0,chartResizes:0,chartMs:0};
const params=new URLSearchParams(location.search), state=defaultV2State();state.mode=params.get('mode')||'light';
const canvas=document.createElement('canvas');canvas.width=64;canvas.height=64;const ctx=canvas.getContext('2d');
ctx.fillStyle='#477992';ctx.fillRect(0,0,32,64);ctx.fillStyle='#a17548';ctx.fillRect(32,0,32,64);
state.preferences.backgroundImage=params.get('wallpaper')==='off'?null:{name:'fixture.png',dataUrl:canvas.toDataURL()};state.preferences.backgroundStrength=70;
localStorage.setItem('deepagent:theme:v2',JSON.stringify(state));localStorage.setItem('i18nextLng','zh');bootstrapTheme();
function Fixture(){const [open,setOpen]=useState(false);const [category,setCategory]=useState('usage');
const content=useMemo(()=>category==='usage'?<UsageSettings/>:<GeneralSettings/>,[category]);
return <div className="h-screen flex flex-col"><button data-toggle onClick={()=>setOpen(value=>!value)}>切换边栏</button>
<ResizablePanels label="设置工作区" className="app-content-frame">
<ResizablePanel id="fixture-sidebar" label="目录" defaultSize={22} minSize={200} maxSize={360} overlaySize={240} collapsible collapsed={!open} onCollapsedChange={collapsed=>setOpen(!collapsed)}>
<div className="app-sidebar-region"><SettingsSidebar activeCategoryId={category} onSelectCategory={setCategory} onBack={()=>{}}/></div></ResizablePanel>
<ResizablePanel id="fixture-main" label="主工作区" defaultSize={78} minSize={360}><main className="app-main-surface h-full overflow-y-auto p-10"><div className="settings-section">{content}</div></main></ResizablePanel>
</ResizablePanels></div>}
createRoot(document.getElementById('root')).render(<ThemeProvider><Fixture/></ThemeProvider>);
`);
async function run() {
  const { createServer } = await import('vite');
  const server = await createServer({root,configFile:path.join(root,'vite.config.ts'),logLevel:'error',cacheDir:path.join(output,'vite-cache'),
    optimizeDeps:{entries:[path.join(output,'index.html')]}, server:{host:'127.0.0.1',port:1437,strictPort:true,watch:null},
    plugins:[{name:'settings-observation',enforce:'pre',transform(source,id){
      id=id.replace(/\\/g,'/');
      if(id.endsWith('/src/components/SettingsSidebar.tsx')) return source.replace('const { t } = useTranslation();','window.__audit.sidebarRenders++; const { t } = useTranslation();');
      if(id.endsWith('/src/components/arc/line-chart/line-chart.tsx')) {
        const hook = 'new ResizeObserver(read)';
        assert.ok(source.includes(hook), 'Arc chart resize observer changed');
        return source.replace(hook, `new ResizeObserver(() => {
          const start = performance.now();
          read();
          window.__audit.chartResizes++;
          window.__audit.chartMs += performance.now() - start;
        })`);
      }
    }}]});
  let browser;
  try {
    await server.listen();
    browser=await chromium.launch({headless:true,executablePath:'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'});
    const page=await browser.newPage({viewport:{width:1600,height:1000}}),errors=[];
    page.on('pageerror',error=>errors.push(error.message));
    const cdp=await page.context().newCDPSession(page);
    const rate=Number(process.argv.find(arg=>arg.startsWith('--rate='))?.split('=')[1] || 4);
    await cdp.send('Emulation.setCPUThrottlingRate',{rate});
    if (process.argv.includes('--locales')) {
      await page.goto('http://127.0.0.1:1437/target/settings-sidebar/index.html', {waitUntil:'networkidle', timeout:180000});
      await page.locator('[data-toggle]').click();
      for (const language of require('./test-i18n.cjs').browserLanguages) {
        const labels = require(`../src/locales/${language}.json`).settings;
        await page.evaluate(async lng => {
          const { default: i18n } = await import('/src/i18n.ts');
          await i18n.changeLanguage(lng);
        }, language);
        await page.locator('main').getByText(labels.usage.title, {exact:true}).waitFor();
        for (const id of ['usage','models','resources','system','mcp']) {
          assert.equal(await page.locator(`[data-cat="${id}"]`).innerText(), labels.tabs[id], language + ' ' + id);
        }
        await page.locator('[data-cat="general"]').click();
        for (const group of ['permissionRules','execution','outputStyle']) {
          await page.locator('main').getByText(labels.general[group].title, {exact:true}).first().waitFor();
        }
        await page.locator('[data-cat="usage"]').click();
      }
      assert.deepEqual(errors, []);
      console.log('Translated navigation, usage and general settings passed for every language.');
      return;
    }
    const results=[];
    for(const mode of (process.argv.includes('--profile')?['light']:['light','dark'])) for(const wallpaper of (process.argv.includes('--profile')?['on']:['on','off'])) {
      await page.goto('http://127.0.0.1:1437/target/settings-sidebar/index.html?'+new URLSearchParams({mode,wallpaper}),{waitUntil:'networkidle',timeout:180000});
      await page.locator('.usage-trend-chart svg').waitFor();await page.waitForTimeout(1200);
      const retainedAnimations=await page.locator('.activity-heatmap-cell').evaluateAll(cells=>cells.reduce((sum,cell)=>sum+cell.getAnimations().length,0));
      if(!baseline) assert.equal(retainedAnimations,0,'finished calendar entries must release their filled animations');
      const measure=()=>page.evaluate(async()=>{
        window.__audit={sidebarRenders:0,chartResizes:0,chartMs:0};
        const frames=[],start=performance.now();let last=start;
        const sidebar = document.querySelector('#fixture-sidebar');
        let width = sidebar.getBoundingClientRect().width, settledAt = start, duringMotion = 0;
        document.querySelector('[data-toggle]').click();
        while(performance.now()-start<1100){
          await new Promise(requestAnimationFrame);
          const now=performance.now();frames.push(now-last);last=now;
          const next=sidebar.getBoundingClientRect().width;
          if(next!==width){width=next;settledAt=now;duringMotion=window.__audit.chartResizes;}
        }
        return {...window.__audit,settledMs:last-settledAt,afterSettle:window.__audit.chartResizes-duringMotion,
          frames:frames.length,slowFrames:frames.filter(ms=>ms>50).length,maxFrame:Math.max(...frames),sidebarWidth:width};
      });
      if(process.argv.includes('--profile')) await cdp.send('Tracing.start',{categories:'devtools.timeline,blink.user_timing',transferMode:'ReturnAsStream'});
      const opening=await measure();
      if(process.argv.includes('--profile')) {
        const complete=new Promise(resolve=>cdp.once('Tracing.tracingComplete',resolve));await cdp.send('Tracing.end');const {stream}=await complete;
        let data='';while(true){const chunk=await cdp.send('IO.read',{handle:stream});data+=chunk.data;if(chunk.eof)break;}await cdp.send('IO.close',{handle:stream});
        const trace=JSON.parse(data);fs.writeFileSync(path.join(output,'trace.json'),data);
        const summary={};for(const event of trace.traceEvents){if(event.ph==='X'&&event.dur){const row=summary[event.name]??={count:0,ms:0,max:0};row.count++;row.ms+=event.dur/1000;row.max=Math.max(row.max,event.dur/1000);}}
        console.log(Object.entries(summary).sort((a,b)=>b[1].ms-a[1].ms).slice(0,15));
      }
      await page.screenshot({path:path.join(output,`${baseline?'before':'after'}-${mode}-${wallpaper}.png`)});
      const closing=await measure();const repeated=await measure();
      results.push({mode,wallpaper,rate,retainedAnimations,opening,closing,repeated});
      console.log(JSON.stringify(results.at(-1)));
      assert.ok(opening.sidebarWidth>=200&&opening.sidebarWidth<=360.5);
      assert.ok(closing.sidebarWidth<1);
      if(!baseline) {
        assert.ok(opening.sidebarRenders<=2,'unchanged indicator coordinates must not rerender settings navigation');
        for (const sample of [opening, closing, repeated]) {
          assert.ok(sample.chartResizes > 0, 'the chart must observe changes to the plot');
          assert.ok(sample.settledMs >= 200, 'sidebar must settle within the measurement interval');
          assert.ok(sample.afterSettle <= 2, 'resize bursts must coalesce after layout settles');
        }
        // Arc reserves a separate grid column for tick labels outside the plot.
        const widths = await page.locator('.usage-trend-chart [role="slider"] > svg').evaluate(svg => ({
          svg: svg.getBoundingClientRect().width, plot: svg.parentElement.getBoundingClientRect().width,
          figure: svg.closest('.usage-trend-chart').getBoundingClientRect().width,
        }));
        console.log({widths});
        assert.ok(widths.plot > 0 && widths.plot < widths.figure && Math.abs(widths.svg - widths.plot) < 0.5,
          'chart must fill its final plot without covering the value axis');
        const handle=page.getByRole('separator');const box=await handle.boundingBox();
        await page.mouse.move(box.x,box.y+100);await page.mouse.down();await page.mouse.move(box.x-400,box.y+100,{steps:12});await page.mouse.up();
        await page.waitForTimeout(650);
        assert.ok(await page.locator('#fixture-sidebar').evaluate(node=>node.clientWidth)<1,'left drag must still collapse sidebar');
        await page.locator('[data-toggle]').click();await page.waitForTimeout(650);
        assert.ok(await page.locator('#fixture-sidebar').evaluate(node=>node.clientWidth)>=200,'toolbar must restore a dragged sidebar');
      }
    }
    assert.deepEqual(errors,[]);
    fs.writeFileSync(path.join(output,baseline?'before.json':'after.json'),JSON.stringify(results,null,2));
  } finally {await browser?.close();await server.close();}
}
run().catch(error=>{console.error(error);process.exitCode=1;});
