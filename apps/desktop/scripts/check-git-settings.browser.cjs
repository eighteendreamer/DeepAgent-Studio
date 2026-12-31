// Real React/shadcn UI with synthetic bridge data. Never touches user secrets/repos.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { browserLanguages, testI18n } = require('./test-i18n.cjs');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');
(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/git-settings'); fs.mkdirSync(out, { recursive: true });
  const mock = path.join(out, 'api.js');
  fs.writeFileSync(mock, `
    const path='D:/fixture/repo';
    const initial={path,name:'Fixture',email:'fixture@example.invalid',remotes:[{name:'origin',endpoints:[{direction:'fetch',endpoint:'https://example.invalid/repo',configured:true,kind:'https',username:'fixture',private_key:null,fingerprint:null},{direction:'push',endpoint:'ssh://git@example.invalid/repo',configured:false,kind:'ssh_key',username:'git',private_key:null,fingerprint:null}]}]};
    let settings=JSON.parse(localStorage.getItem('fixture-git')||JSON.stringify(initial));
    let rows=[{id:'delivery-a',origin_run:'fixture-run',inputs:['a'.repeat(40)],state:'queued',candidate:null,error:null,attempts:[],verification_required:new URLSearchParams(location.search).has('verification-required'),verification:null,history_sequence:2,history:[{sequence:2,at:1,phase:'queued',revision:null}],frozen:{id:'d'.repeat(64),branch:'refs/heads/main',baseline:'b'.repeat(40),inputs:['a'.repeat(40)]}}];
    export async function getActiveProject(){return path;}
    export async function gitPreferences(){return JSON.parse(localStorage.getItem('git-preferences')||'null');}
    export async function gitPreferencesSave(value){localStorage.setItem('git-preferences',JSON.stringify(value));return value;}
    export async function gitLocalIdentity(){return {identity:{name:'Local User',email:'local@example.invalid'},global:{name:'Old User',email:'old@example.invalid'},target:'D:/fixture/gitconfig'};}
    export async function gitIdentitySync(expected,desired){window.fixtureCalls.push({action:'syncIdentity',expected,desired});}
    export async function defaultProjectParent(){return 'D:/fixture/projects';}
    export async function sshListConnections(){return [];}
    export async function pickProjectFolder(){return 'D:/fixture/projects';}

    export async function listProjects(){return [{path,name:'示例项目',pinned:false,session_count:0,updated_at:0}];}
    export async function gitInitializeRepository(){window.fixtureCalls.push({action:'initialize'});window.fixtureInitialized=true;}
    export async function gitProjectStatus(){window.fixtureStatusReads=(window.fixtureStatusReads||0)+1;return {is_repo:window.fixtureInitialized||!new URLSearchParams(location.search).has('no-repository')};}
    export async function gitConnectionSettings(){return structuredClone(settings);}
    export async function gitIdentitySave(path,name,email){settings.name=name;settings.email=email;localStorage.setItem('fixture-git',JSON.stringify(settings));}
    export async function gitCredentialSave(path,request){window.fixtureCalls.push({action:'credential',request});const endpoint=settings.remotes[0].endpoints.find(e=>e.direction===request.direction);Object.assign(endpoint,{configured:true,username:request.username,kind:request.kind,private_key:request.private_key,fingerprint:request.fingerprint});}
    export async function gitCredentialRemove(path,remote,direction){settings.remotes[0].endpoints.find(e=>e.direction===direction).configured=false;}
    export async function gitSshHostInspect(){return {fingerprint:'SHA256:'+'A'.repeat(43)};}
    export async function gitIntegrationList(){return structuredClone(rows);}
    let finishValidation;
    export async function gitIntegrationValidate(path,id,revision,runId,onApproval){
      window.fixtureCalls.push({action:'validate',id,revision,runId});const row=rows.find(r=>r.id===id);row.verification_required=true;
      const mode=new URLSearchParams(location.search);let status='passed';row.state='validating';
      if(mode.has('approval')||mode.has('slow'))status=await new Promise(resolve=>{finishValidation=resolve;if(mode.has('approval'))onApproval({call_id:'fixture-approval',tool:'bash',risk:'high',arguments:'{"command":"cargo check --offline"}',reason:'fixture approval',scopes:['single_call'],run_id:runId});});
      row.state=status==='passed'?'prepared':'validation_failed';row.verification={run_id:runId,revision,baseline:row.candidate.baseline,status,checks:[{name:'fixture build',passed:status==='passed'}]};return structuredClone(row);
    }
    export async function cancelRun(){window.fixtureCalls.push({action:'cancelValidation'});finishValidation?.('cancelled');return {accepted:true,state:'cancelling'};}
    export async function resolveApproval(id,approved){finishValidation?.(approved?'passed':'failed');return true;}
    export async function gitIntegrationAction(path,id,action,revision){
      window.fixtureCalls.push({action,id,revision});const row=rows.find(r=>r.id===id);
      if(action==='prepare'){row.state='prepared';row.candidate={name:'candidate-a',path:'D:/fixture/worktrees/candidate-a',branch:'refs/heads/main',baseline:'b'.repeat(40),revision:'c'.repeat(40),inputs:row.inputs};row.attempts=['candidate-a'];}
      if(action==='accept'){if(revision!==row.candidate.revision)throw Error('wrong revision');row.state='merged';}
      if(action==='archive')rows=rows.filter(r=>r.id!==id);
    }
    export async function gitRefDiff(){return {text:'diff --git a/file.txt b/file.txt\\n-old\\n+new',truncated:new URLSearchParams(location.search).has('truncated')};}
    export async function gitRecoveryStatus(){return {checkout:null,worktrees:[],outputs:[],truncated:false};}
    export async function gitRecoveryApply(){throw Error('not expected');}
    export async function gitWorktrees(){return [{path:'D:/fixture/worktrees/agent-a',head:'a'.repeat(40),branch:null,detached:true,bare:false}];}
  `);
  fs.writeFileSync(path.join(out, 'index.html'), '<!doctype html><html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body><div id="root"></div><script type="module" src="./fixture.jsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.jsx'), `
    import React from 'react';import {createRoot} from 'react-dom/client';
    import '/src/styles.css';import '/src/i18n.ts';import '/src/icons.ts';
    import {ThemeProvider} from '/src/theme/ThemeProvider.tsx';
    import {GitSettings} from '/src/components/settings/GitSettings.tsx';
    import {GitIntegrationPanel} from '/src/components/git/GitIntegrationPanel.tsx';
    import {CreateProjectDialog} from '/src/components/CreateProjectDialog.tsx';
    window.fixtureCalls=[];
    const root=createRoot(document.getElementById('root'));window.fixtureUnmount=()=>root.unmount();root.render(<ThemeProvider><main style={{padding:24,maxWidth:820,margin:'auto'}}>{new URLSearchParams(location.search).has('new-project')?<CreateProjectDialog open={true} onClose={()=>window.fixtureClosed=true} onCreate={async(parent,name)=>window.fixtureCalls.push({action:'createProject',parent,name})}/>:new URLSearchParams(location.search).has('worktrees')?<GitIntegrationPanel path='D:/fixture/repo'/>:<GitSettings/>}</main></ThemeProvider>);
  `);
  const { createServer } = await import('vite'); const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, logLevel: 'error', cacheDir: path.join(out, 'vite-cache'), css: { postcss: root }, optimizeDeps: { entries: [path.join(out, 'index.html')] },
    server: { host: '127.0.0.1', port: 16529, strictPort: true, watch: null },
    plugins: [{ name: 'git-test-bridge', enforce: 'pre', resolveId(id, importer) { if ((id === '../../api' || id === '../api') && /(Git.*\.tsx|gitSettings\.ts|CreateProjectDialog\.tsx)$/.test(importer || '')) return mock; } }, react()] });
  let browser;
  try {
    await server.listen(); browser = await chromium.launch({ headless: true, ...(process.env.UI_AUDIT_BROWSER ? { executablePath: process.env.UI_AUDIT_BROWSER } : { channel: process.platform === 'win32' ? 'msedge' : undefined }) });
    const page = await browser.newPage({ viewport: { width: 1100, height: 1000 }, reducedMotion: 'reduce' }); page.setDefaultTimeout(15000);
    const errors = []; page.on('pageerror', e => { errors.push(e.message); console.error(e.message); });
    const goto = query => page.goto('http://127.0.0.1:16529/target/git-settings/index.html'+query);
    const changeLanguage = language => page.evaluate(async lng => {
      const {default:i18n} = await import('/src/i18n.ts');
      await i18n.changeLanguage(lng);
    }, language);
    const {gitConnection,gitIdentity,gitSettings,gitIntegration}=require('../src/locales/zh.json');
    await goto('');
    await page.getByLabel(gitConnection.userName,{exact:true}).fill('App Author');
    await page.getByLabel(gitConnection.email,{exact:true}).fill('author@example.invalid');
    await page.getByLabel('分支前缀',{exact:true}).fill('team');
    await page.getByRole('button',{name:gitSettings.save,exact:true}).click();
    await page.reload();
    await page.getByLabel(gitConnection.userName,{exact:true}).waitFor();
    await page.waitForFunction(name=>[...document.querySelectorAll('input')].some(el=>el.getAttribute('aria-label')===name&&el.value==='App Author'),gitConnection.userName);
    assert.equal(await page.getByLabel('分支前缀',{exact:true}).inputValue(),'team/');
    assert.equal(await page.getByRole('button',{name:'Git 项目',exact:true}).count(),0);
    await page.getByRole('button',{name:gitIdentity.syncLocal,exact:true}).click();
    for (const language of browserLanguages) {
      await changeLanguage(language);
      const copy = require(`../src/locales/${language}.json`).gitIdentity;
      const dialog = page.getByRole('dialog',{name:copy.syncTitle,exact:true});
      await dialog.getByRole('button',{name:copy.confirmSync,exact:true}).waitFor();
      assert.ok((await dialog.innerText()).includes('App Author'),language);
    }
    assert.equal(await page.evaluate(()=>window.fixtureCalls.length),0);
    await page.getByRole('button',{name:'取消',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.fixtureCalls.length),0);
    await page.getByRole('button',{name:gitIdentity.syncLocal,exact:true}).click();
    await page.getByRole('button',{name:'确认同步',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.fixtureCalls.at(-1).desired.name),'App Author');
    await page.screenshot({path:path.join(out,'preferences.png')});
    await goto('?new-project=1');
    await page.getByLabel('项目名称',{exact:true}).fill('new project');
    for (const language of browserLanguages) {
      await changeLanguage(language);
      const copy = require(`../src/locales/${language}.json`).createProject;
      await page.getByRole('dialog',{name:copy.title,exact:true}).waitFor();
      assert.equal(await page.getByLabel(copy.name,{exact:true}).inputValue(),'new project');
      await page.getByRole('button',{name:copy.changeLocation,exact:true}).waitFor();
    }
    await page.getByRole('button',{name:'更改位置',exact:true}).click();
    await page.getByRole('button',{name:'添加文件夹',exact:true}).waitFor();
    await page.getByRole('button',{name:'移除文件夹',exact:true}).click();
    await page.getByRole('button',{name:'创建项目',exact:true}).click();
    await page.waitForFunction(()=>window.fixtureClosed);
    assert.deepEqual(await page.evaluate(()=>window.fixtureCalls),[{action:'createProject',parent:'D:/fixture/projects',name:'new project'}]);
    await goto('?worktrees=1&verification-required=1');
    await page.getByRole('button',{name:gitIntegration.stageHistory,exact:true}).click();
    for (const language of browserLanguages) {
      await changeLanguage(language);
      const expected = await page.evaluate(lng => new Date(1).toLocaleString(lng), language);
      const copy = require(`../src/locales/${language}.json`).gitIntegration;
      const history = page.getByRole('dialog',{name:copy.deliveryStage,exact:true});
      await history.getByText(copy.states.queued,{exact:true}).waitFor();
      await history.getByText(testI18n(language).t('gitIntegration.historyLimit',{count:1}),{exact:true}).waitFor();
      assert.equal(await history.locator('time').textContent(),expected,language);
    }
    await page.keyboard.press('Escape');
    await page.getByRole('dialog').waitFor({state:'hidden'});
    assert.equal(await page.getByRole('button',{name:'生成候选',exact:true}).count(),0);
    await page.getByRole('button',{name:'查看成果',exact:true}).click();
    await page.getByRole('dialog',{name:'审阅合并候选',exact:true}).waitFor();
    assert.equal(await page.getByRole('button',{name:gitIntegration.confirmMerge,exact:true}).isEnabled(),false);
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.waitForFunction(()=>document.querySelector('[role="dialog"]')?.textContent.includes('已通过 1 项组合检查'));
    assert.equal(await page.getByRole('button',{name:gitIntegration.confirmMerge,exact:true}).isEnabled(),true);
    await page.screenshot({path:path.join(out,'task-result.png')});
    await page.getByRole('button',{name:gitIntegration.confirmMerge,exact:true}).click();
    assert.equal(await page.evaluate(()=>window.fixtureCalls.find(c=>c.action==='accept').revision),'c'.repeat(40));
    await goto('?worktrees=1&approval=1');
    await page.getByRole('button',{name:'查看成果',exact:true}).click();
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.locator('.approval-card').getByRole('button',{name:'拒绝',exact:true}).click();
    await page.waitForFunction(()=>document.querySelector('[role="dialog"]')?.textContent.includes('当前候选尚未通过组合验证'));
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.locator('.approval-card').getByRole('button',{name:'允许一次',exact:true}).click();
    await page.waitForFunction(()=>document.querySelector('[role="dialog"]')?.textContent.includes('已通过 1 项组合检查'));
    await page.getByRole('button',{name:'取消',exact:true}).click();
    await page.setViewportSize({width:460,height:900});
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    await page.screenshot({path:path.join(out,'task-narrow.png')});
    await goto('?worktrees=1&slow=1');
    await page.getByRole('button',{name:'查看成果',exact:true}).click();
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.evaluate(()=>window.fixtureUnmount());
    await page.waitForFunction(()=>window.fixtureCalls.some(c=>c.action==='cancelValidation'),null,{timeout:3000});
    assert.deepEqual(errors, []);
    console.log('Git product UI passed: global preferences reload, explicit sync/cancel, actual create-project form, compact task results, verification/approval retry and view-close cancellation.');
  } finally { if (browser) await browser.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
