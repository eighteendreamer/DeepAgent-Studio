// Real production components with isolated synthetic data. No native database,
// credentials, remote hosts or model calls are used by this acceptance test.
const fs = require('node:fs'), path = require('node:path'), assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const {chromium} = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');
const baseline = process.argv.includes('--baseline');
async function main() {
  const root = path.resolve(__dirname, '..'), repo = path.resolve(root, '../..');
  // Tailwind/PostCSS resolves its content globs from cwd, just like pnpm build.
  process.chdir(root);
  const output = path.join(root, 'target/query-next', baseline ? 'before' : 'after');
  fs.mkdirSync(output, {recursive:true});
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React from 'react';import {createRoot} from 'react-dom/client';import '/src/styles.css';import i18n from '/src/i18n';import '/src/icons';
    window.__changeLanguage=async language=>{await i18n.changeLanguage(language)};
    import {ArchiveSettings} from '/src/components/settings/ArchiveSettings';import {UsageSettings} from '/src/components/settings/UsageSettings';
    import {SurfaceVisibility} from '/src/components/ui/SurfaceVisibility';
    import {paletteToTokens} from '/src/theme/themeTokens';import {getPresetById} from '/src/theme/themePresets';
    for(const [key,value] of Object.entries(paletteToTokens(getPresetById('codex')!.variants.light!))) document.documentElement.style.setProperty(key,value);
    window.__calls=0;window.__removed=new Set();window.__count=0;
    function App(){const [scenario,setScenario]=React.useState({mode:'empty',count:0,key:0});const [visible,setVisible]=React.useState(true);
      window.__show=(mode,count)=>{window.__count=count;window.__started=performance.now();window.__removed.clear();setScenario(s=>({mode,count,key:s.key+1}))};window.__visible=setVisible;
      return <div data-settings-viewport style={{height:'100vh',overflowY:'auto',padding:32}}><SurfaceVisibility.Provider value={visible}>
        <section key={scenario.key} hidden={!visible} data-mode={scenario.mode}>{scenario.mode==='archive'?<ArchiveSettings/>:scenario.mode==='usage'?<UsageSettings/>:null}</section>
      </SurfaceVisibility.Provider></div>}
    createRoot(document.getElementById('root')!).render(<App/>);
  `);
  const api = `
    export const ARCHIVE_CHANGED_EVENT='fixture-archive-changed';export function setWindowTranslucent(){}
    export async function listArchivedConversations(){window.__calls++;if(window.__archiveFail)throw Error('fixture read failed');
      return Array.from({length:window.__count},(_,i)=>({session_id:'a'+i,title:'合成归档 '+i,project:'合成项目',archived_at:1730000000000,deleted_at:null,updated_at:1})).filter(a=>!window.__removed.has(a.session_id))}
    export async function unarchiveConversation(id){window.__removed.add(id);window.dispatchEvent(new Event(ARCHIVE_CHANGED_EVENT));return true}
    export async function deleteArchivedConversation(){window.dispatchEvent(new Event(ARCHIVE_CHANGED_EVENT));return true}export async function deleteAllArchivedConversations(){return 0}
    export async function getUsageStatistics(){const now=new Date();const date=now.getFullYear()+'-'+String(now.getMonth()+1).padStart(2,'0')+'-'+String(now.getDate()).padStart(2,'0');
      return [{date,models:Object.fromEntries(Array.from({length:window.__count},(_,i)=>['model-'+String(i).padStart(5,'0'),{input:100,output:10,cacheRead:20,cacheMiss:80,cacheWrite:0,costUsd:null,unpricedRequests:1}]))}]}
  `;
  const frozen = new Map();
  if (baseline) for (const relative of ['components/settings/ArchiveSettings.tsx','components/settings/UsageSettings.tsx','components/settings/usageStatistics.ts']) {
    frozen.set(path.join(root,'src',relative).replaceAll('\\','/'), execFileSync('git',['show','b59cf842:apps/desktop/src/'+relative],{cwd:repo,encoding:'utf8'}));
  }
  const {build, preview} = await import('vite');
  if (!process.argv.includes('--reuse-build')) await build({root,configFile:false,base:'./',plugins:[{name:'isolated-query-fixture',enforce:'pre',load(id){
    const key=id.replaceAll('\\','/');if(frozen.has(key))return frozen.get(key);
    if(key===path.join(root,'src/api.ts').replaceAll('\\','/'))return api;
    if(key===path.join(root,'src/theme/ThemeProvider.tsx').replaceAll('\\','/'))return "export const useThemeContext=()=>({activePalette:{accent:'#111827'}})";
  }}],build:{outDir:path.join(output,'dist'),copyPublicDir:false,reportCompressedSize:false,rollupOptions:{input:path.join(output,'index.html')}}});
  const server=await preview({root,configFile:false,build:{outDir:path.join(output,'dist')},preview:{host:'127.0.0.1',port:0}});
  let browser;const results=[],errors=[];
  try {
    const executablePath=[process.env['ProgramFiles(x86)'],process.env.ProgramFiles].filter(Boolean).map(dir=>path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
    browser=await chromium.launch({headless:true,...(executablePath?{executablePath}:{})});
    const page=await browser.newPage({viewport:{width:1440,height:1000},reducedMotion:'reduce'});page.setDefaultTimeout(60000);page.on('pageerror',error=>errors.push(error.message));
    await page.goto(server.resolvedUrls.local[0]+path.relative(root,path.join(output,'index.html')).replaceAll('\\','/'));
    await page.locator('[data-settings-viewport]').waitFor();
    for(let sample=0;sample<3;sample++)for(const count of baseline?[1000]:[1000,10000])for(const mode of ['archive','usage']) {
      await page.evaluate(({mode,count})=>window.__show(mode,count),{mode,count});
      const selector=mode==='archive'?(baseline?'[data-mode="archive"] .border.rounded-xl':'[data-archive-id]'):'.usage-model-table tbody tr';
      await page.locator(selector).first().waitFor();await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const row={sample,mode,count,paintMs:await page.evaluate(()=>performance.now()-window.__started),mounted:await page.locator(selector).count(),dom:await page.locator('*').count()};
      await page.screenshot({path:path.join(output,mode+'-'+count+'.png'),fullPage:false});
      if(!baseline && mode==='archive') {
        if(sample===0 && count===1000) {
          const {browserLanguages,testI18n}=require('./test-i18n.cjs');
          const first=page.locator('[data-archive-id="a0"]');
          for(const language of browserLanguages) {
            const {t}=testI18n(language);
            await page.evaluate(lng=>window.__changeLanguage(lng),language);
            await first.getByRole('button',{name:t('settings.archive.unarchive'),exact:true}).waitFor();
            const date=await page.evaluate(lng=>new Intl.DateTimeFormat(lng,{
              year:'numeric',month:'long',day:'numeric',hour:'2-digit',minute:'2-digit',
            }).format(1730000000000),language);
            assert.ok((await first.textContent()).includes(date),language+' archive timestamp must follow the UI language');
            await first.getByRole('button',{name:t('settings.archive.delete'),exact:true}).waitFor();
          }
        }
        assert.ok(row.mounted<30);await page.locator('[data-settings-viewport]').evaluate(el=>{el.scrollTop=el.scrollHeight});await page.locator('[data-archive-id="a'+(count-1)+'"]').waitFor();
        await page.locator('[data-archive-id="a'+(count-1)+'"]').getByRole('button').last().click();await page.locator('[data-archive-id="a'+(count-1)+'"]').waitFor({state:'detached'});
        await page.evaluate(()=>{window.__archiveFail=true;window.dispatchEvent(new Event('focus'))});
        assert.ok(await page.locator('[data-archive-id]').count()>0,'a failed revalidation retains loaded archives');
        await page.evaluate(()=>{window.__archiveFail=false;window.__visible(false)});await page.locator('[data-mode="archive"]').waitFor({state:'hidden'});
        const calls=await page.evaluate(()=>window.__calls);await page.evaluate(()=>window.dispatchEvent(new Event('focus')));assert.equal(await page.evaluate(()=>window.__calls),calls);
        await page.evaluate(()=>window.__visible(true));
      }
      if(!baseline && mode==='usage') {
        if(sample===0 && count===1000) {
          const {browserLanguages,testI18n}=require('./test-i18n.cjs');
          for(const language of browserLanguages) {
            const {t}=testI18n(language);
            await page.evaluate(lng=>window.__changeLanguage(lng),language);
            await page.getByRole('heading',{name:t('settings.usage.title'),exact:true}).waitFor();
            await page.getByText(t('settings.usage.lastDays',{count:30}),{exact:true}).first().waitFor();
            await page.getByRole('button',{name:t('settings.usage.nextPage'),exact:true}).waitFor();
          }
        }
        assert.equal(row.mounted,100);await page.getByRole('button',{name:'下一页',exact:true}).click();await page.getByRole('rowheader',{name:'model-00100',exact:true}).waitFor();
        assert.equal(await page.locator(selector).count(),100);
      }
      results.push(row);console.log(JSON.stringify(row));
      await page.evaluate(()=>window.__show('empty',0));await page.locator('[data-mode="empty"]').waitFor({state:'attached'});await page.locator('[data-settings-viewport]').evaluate(el=>{el.scrollTop=0});
    }
    assert.deepEqual(errors,[]);
  } finally {fs.writeFileSync(path.join(output,'results.json'),JSON.stringify({baseline,results,errors},null,2));await browser?.close();await new Promise(resolve=>server.httpServer.close(resolve));}
}
main().catch(error=>{console.error(error);process.exitCode=1});
