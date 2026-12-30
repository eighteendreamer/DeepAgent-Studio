// Keep page imports pending to verify the workspace itself stays visible.
// Browser API fixtures only: never reads the user's database or theme settings.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const { chromium } = require(process.env.THEME_TEST_PLAYWRIGHT || 'playwright');
delete process.env.NODE_PATH;

const root = path.resolve(__dirname, '..');
const output = path.join(root, 'target/navigation-background');
const baseline = process.argv.includes('--baseline');
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./main.tsx"></script></body></html>');
fs.writeFileSync(path.join(output, 'main.tsx'), `
import React from 'react';
import {createRoot} from 'react-dom/client';
import '../../src/i18n'; import '../../src/icons'; import '../../src/styles.css';
import {App} from '../../src/App';
import {ThemeProvider} from '../../src/theme/ThemeProvider';
import {bootstrapTheme} from '../../src/theme/themeBootstrap';
import {defaultV2State} from '../../src/theme/themeStorage';
import {getPresetById} from '../../src/theme/themePresets';
const params = new URLSearchParams(location.search), mode = params.get('mode');
const state = defaultV2State(); state.mode = mode;
state.selectedPresetIds[mode] = params.get('preset');
state.workingPalettes[mode] = getPresetById(params.get('preset')).variants[mode];
const canvas = document.createElement('canvas'); canvas.width=64; canvas.height=64;
const ctx = canvas.getContext('2d');
ctx.fillStyle='#3b779e'; ctx.fillRect(0,0,64,64);
ctx.fillStyle='#9d7047'; ctx.fillRect(32,0,32,64);
state.preferences.backgroundImage = params.get('wallpaper') === 'on'
  ? {name:'fixture.png',dataUrl:canvas.toDataURL()} : null;
state.preferences.backgroundStrength=70;
localStorage.setItem('deepagent:theme:v2', JSON.stringify(state));
localStorage.setItem('i18nextLng','zh');
localStorage.setItem('onboarding_complete','true');
bootstrapTheme();
createRoot(document.getElementById('root')).render(<ThemeProvider><App/></ThemeProvider>);
`);

async function run() {
  const {createServer} = await import('vite');
  const server = await createServer({root, configFile:path.join(root,'vite.config.ts'), logLevel:'error',
    cacheDir:path.join(output,'vite-cache'),
    optimizeDeps:{entries:[path.join(output,'index.html')]},
    server:{host:'127.0.0.1',port:1434,strictPort:true,watch:null,hmr:false},
    plugins:[{name:'navigation-api-fixture',enforce:'pre',transform(source,id) {
      id=id.replace(/\\/g,'/');
      if(id.endsWith('/src/harnessModelsApi.ts')) return source.replace(
        /import\s*\{\s*invoke\s*\}\s*from\s*["'][^"']+["'];?/,
        'const invoke = async command => command === "harness_providers_list" ? [{id:"fixture",channel:"Fixture",enabled:true,hasApiKey:true}] : [];');
      if(!id.endsWith('/src/api.ts')) return null;
      const ast=ts.createSourceFile(id,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS),edits=[];
      const fixtures={getSettings:'{configured:true,available_models:[],model_capabilities:[]}',kbList:'[]'};
      for(const node of ast.statements) if(ts.isFunctionDeclaration(node)&&node.body&&Object.hasOwn(fixtures,node.name?.text)) {
        edits.push({start:node.body.getStart(ast),end:node.body.end,text:`{return ${fixtures[node.name.text]};}`});
      }
      for(const edit of edits.reverse()) source=source.slice(0,edit.start)+edit.text+source.slice(edit.end);
      return source;
    }}]});
  let browser;
  try {
    await server.listen();
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean)
      .map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(file=>fs.existsSync(file));
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});
    const results=[];
    for(const preset of ['codex','pine']) for(const mode of ['light','dark']) for(const wallpaper of ['on','off']) {
      const page=await browser.newPage({viewport:{width:1280,height:800}}),errors=[];
      page.on('pageerror',error=>{errors.push(error.message);console.error(error.message);});
      const gates=new Map();
      for(const name of ['SkillsView','KnowledgeView']) {
        let release;
        const pending=new Promise(resolve=>{release=resolve;});
        gates.set(name,release);
        await page.route(`**/src/components/${name}.tsx`,async route=>{await pending;await route.continue();});
      }
      await page.goto(`http://127.0.0.1:1434/target/navigation-background/index.html?${new URLSearchParams({preset,mode,wallpaper})}`,{waitUntil:'domcontentloaded',timeout:120000});
      await page.locator('[data-surface="start"] .composer-textarea').first().waitFor({timeout:120000});
      if (!results.length) for (const language of require('./test-i18n.cjs').browserLanguages) {
        await page.evaluate(async lng => (await import('/src/i18n.ts')).default.changeLanguage(lng), language);
        const label = require(`../src/locales/${language}.json`).appNotice.panels;
        await page.getByRole('group', { name: label, exact: true }).waitFor();
      }
      async function navigate(surface) {
        if (surface === 'skills') await page.locator('[data-nav="customize"]').evaluate(node=>node.click());
        await page.locator(`[data-nav="${surface}"]`).evaluate(node=>node.click());
      }
      await page.waitForTimeout(150);
      for(const [surface,name] of [['skills','SkillsView'],['knowledge','KnowledgeView']]) {
        // Click without hover/focus preloading, as on a cold keyboard navigation.
        await navigate(surface);
        const workspace=page.locator('.app-main-surface');
        const frames=await workspace.evaluate(async node=>{
          const frames=[];
          for(let frame=0;frame<12;frame++) {
            await new Promise(resolve=>requestAnimationFrame(resolve));
            const ctx=document.createElement('canvas').getContext('2d');
            const alpha=element=>{ctx.clearRect(0,0,1,1);ctx.fillStyle=getComputedStyle(element).backgroundColor;ctx.fillRect(0,0,1,1);return ctx.getImageData(0,0,1,1).data[3];};
            const ancestors=[];
            const bounds=node.getBoundingClientRect();
            const top=document.elementFromPoint(bounds.x+bounds.width/2,bounds.y+bounds.height/2);
            for(let element=top;element&&element!==document.body;element=element.parentElement) {
              const rect=element.getBoundingClientRect();
              if(rect.width<bounds.width*.9||rect.height<bounds.height*.9) continue;
              ancestors.push({tag:element.tagName,alpha:alpha(element),background:getComputedStyle(element).backgroundColor});
            }
            const probe=document.createElement('div');probe.style.backgroundColor='var(--theme-bg)';document.body.append(probe);
            frames.push({ancestors,theme:getComputedStyle(probe).backgroundColor,wallpaper:getComputedStyle(document.body,'::before').backgroundImage});
            probe.remove();
          }
          return frames;
        });
        const label=`${preset}-${mode}-${wallpaper}-${surface}`;
        await page.screenshot({path:path.join(output,`${baseline?'before':'after'}-${label}-loading.png`)});
        gates.get(name)();
        await page.locator(`[data-surface="${surface}"]:not([hidden]) [data-app-surface="workspace"]`).waitFor();
        await page.screenshot({path:path.join(output,`${baseline?'before':'after'}-${label}-ready.png`)});
        results.push({label,frames});
        console.log(`${label}: ${frames.length} pending import frames, alpha=${frames[0].ancestors[0].alpha}`);
        if(!baseline) for(const frame of frames) {
          if(wallpaper==='on') {
            assert.ok(frame.ancestors.every(element=>element.alpha===0),`${label}: loading layer obscures wallpaper: ${JSON.stringify(frame)}`);
            assert.notEqual(frame.wallpaper,'none');
          } else {
            // Transparent view wrappers let the enclosing workspace paint the background.
            const painted = frame.ancestors.find(element => element.alpha > 0);
            assert.equal(painted?.background,frame.theme,`${label}: loading background must match the active theme`);
          }
        }
      }
      // Warm page returns reuse their content and must not show a new fallback.
      for(const surface of ['skills','knowledge','skills','knowledge']) {
        await navigate(surface);
        await page.locator(`[data-surface="${surface}"]:not([hidden]) [data-app-surface="workspace"]`).waitFor();
        assert.equal(await page.locator('.app-main-surface [aria-busy="true"]:visible').count(),0);
      }
      assert.deepEqual(errors,[]);
      await page.close();
    }
    fs.writeFileSync(path.join(output,`${baseline?'before':'after'}-frames.json`),JSON.stringify(results,null,2));
    console.log(JSON.stringify({cases:results.length,frames:results.reduce((sum,row)=>sum+row.frames.length,0),output}));
  } finally {
    await browser?.close();
    await server.close();
  }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
