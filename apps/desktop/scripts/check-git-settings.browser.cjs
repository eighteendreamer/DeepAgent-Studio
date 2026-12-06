// Real React/shadcn UI with synthetic bridge data. Never touches user secrets/repos.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');
(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/git-settings'); fs.mkdirSync(out, { recursive: true });
  const mock = path.join(out, 'api.js');
  fs.writeFileSync(mock, `
    const path='D:/fixture/repo';
    const initial={path,name:'Fixture',email:'fixture@example.invalid',remotes:[{name:'origin',endpoints:[{direction:'fetch',endpoint:'https://example.invalid/repo',configured:true,kind:'https',username:'fixture',private_key:null,fingerprint:null},{direction:'push',endpoint:'ssh://git@example.invalid/repo',configured:false,kind:'ssh_key',username:'git',private_key:null,fingerprint:null}]}]};
    let settings=JSON.parse(localStorage.getItem('fixture-git')||JSON.stringify(initial));
    let rows=[{id:'delivery-a',origin_run:'fixture-run',inputs:['a'.repeat(40)],state:'queued',candidate:null,error:null,attempts:[],verification_required:new URLSearchParams(location.search).has('verification-required'),verification:null,history_sequence:1,history:[{sequence:1,at:1,phase:'queued',revision:null}],frozen:{id:'d'.repeat(64),branch:'refs/heads/main',baseline:'b'.repeat(40),inputs:['a'.repeat(40)]}}];
    export async function getActiveProject(){return path;}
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
    import {WorktreeSettings} from '/src/components/settings/WorktreeSettings.tsx';
    window.fixtureCalls=[];
    const root=createRoot(document.getElementById('root'));window.fixtureUnmount=()=>root.unmount();root.render(<ThemeProvider><main style={{padding:24,maxWidth:820,margin:'auto'}}>{new URLSearchParams(location.search).has('worktrees')?<WorktreeSettings/>:<GitSettings/>}</main></ThemeProvider>);
  `);
  const { createServer } = await import('vite'); const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, logLevel: 'error', cacheDir: path.join(out, 'vite-cache'), css: { postcss: root }, optimizeDeps: { entries: [path.join(out, 'index.html')] },
    server: { host: '127.0.0.1', port: 16529, strictPort: true, watch: null },
    plugins: [{ name: 'git-test-bridge', enforce: 'pre', resolveId(id, importer) { if (id === '../../api' && /(Git.*|Worktree)Settings\.tsx$/.test(importer || '')) return mock; } }, react()] });
  let browser;
  try {
    await server.listen(); browser = await chromium.launch({ headless: true, ...(process.env.UI_AUDIT_BROWSER ? { executablePath: process.env.UI_AUDIT_BROWSER } : { channel: process.platform === 'win32' ? 'msedge' : undefined }) });
    const page = await browser.newPage({ viewport: { width: 1100, height: 1000 }, reducedMotion: 'reduce' }); page.setDefaultTimeout(15000);
    const errors = []; page.on('pageerror', e => errors.push(e.message));
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html');
    await page.getByRole('button',{name:'保存偏好',exact:true}).waitFor();
    assert.equal(await page.getByLabel('Git 用户名称', {exact:true}).count(),0);
    await page.screenshot({path:path.join(out,'general.png')});
    await page.getByRole('tab', {name:'身份与凭据',exact:true}).click();
    await page.getByLabel('Git 用户名称', { exact: true }).fill('Updated Fixture');
    await page.getByRole('button', { name: '保存身份', exact: true }).click();
    await page.reload(); await page.getByRole('tab', {name:'身份与凭据',exact:true}).click(); assert.equal(await page.getByLabel('Git 用户名称', { exact: true }).inputValue(), 'Updated Fixture');
    await page.getByRole('button', { name: '配置', exact: true }).first().click();
    assert.equal(await page.getByLabel('Git Token 或密码', { exact: true }).inputValue(), '');
    await page.getByRole('button', { name: '保存凭据', exact: true }).click();
    assert.equal(await page.evaluate(() => window.fixtureCalls.find(c => c.action === 'credential').request.secret), null);
    await page.screenshot({path:path.join(out,'credentials.png')});
    await page.getByRole('button', { name: '配置', exact: true }).nth(1).click();
    await page.getByRole('button', { name: '检查主机', exact: true }).click();
    await page.getByRole('dialog').waitFor();
    assert.ok((await page.getByRole('dialog').innerText()).includes('SHA256:'));
    await page.getByRole('button', { name: '确认指纹', exact: true }).click();
    assert.ok((await page.getByLabel('SSH 主机指纹', { exact: true }).inputValue()).startsWith('SHA256:'));
    await page.getByRole('button', { name: '配置', exact: true }).nth(1).click();
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1');
    assert.ok((await page.getByRole('button', {name:'Git 项目',exact:true}).innerText()).includes('示例项目'), 'selected project name is visible before opening its menu');
    await page.getByRole('tab', {name:'隔离目录',exact:true}).click();
    await page.getByText('D:/fixture/worktrees/agent-a',{exact:true}).waitFor();
    await page.getByRole('tab', {name:'合并队列',exact:true}).click();
    await page.getByText('目标：main', {exact:true}).waitFor();
    await page.getByText('1 项成果', {exact:true}).waitFor();
    await page.getByRole('button',{name:'阶段记录',exact:true}).click();
    await page.getByRole('dialog').getByRole('heading',{name:'交付阶段',exact:true}).waitFor();
    await page.getByRole('dialog').getByText('待处理',{exact:true}).waitFor();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: '生成候选', exact: true }).click();
    await page.getByRole('button', { name: '审阅', exact: true }).click();
    await page.getByRole('dialog').waitFor();
    assert.ok((await page.getByRole('dialog').innerText()).includes('+new'));
    await page.getByRole('button', { name: '取消', exact: true }).click();
    assert.equal(await page.evaluate(() => window.fixtureCalls.filter(c => c.action === 'accept').length), 0);
    await page.getByRole('button', { name: '审阅', exact: true }).click();
    await page.getByRole('button', { name: '确认合并此版本', exact: true }).click();
    await page.getByText('已合并', { exact: true }).first().waitFor();
    assert.equal(await page.evaluate(() => window.fixtureCalls.find(c => c.action === 'accept').revision), 'c'.repeat(40));
    await page.screenshot({ path: path.join(out, 'wide.png') });
    await page.setViewportSize({ width: 720, height: 900 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'no page-wide horizontal overflow');
    await page.screenshot({ path: path.join(out, 'narrow.png') });
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?no-repository=1');
    await page.getByRole('tab', {name:'身份与凭据',exact:true}).click();
    await page.getByRole('button', {name:'初始化仓库',exact:true}).waitFor();
    assert.equal(await page.getByLabel('Git 用户名称', { exact: true }).count(), 0);
    assert.equal(await page.getByText('not a Git repository', { exact: false }).count(), 0);
    await page.getByRole('button', {name:'初始化仓库',exact:true}).click();
    await page.getByRole('dialog').waitFor();
    assert.equal(await page.evaluate(()=>window.fixtureCalls.filter(c=>c.action==='initialize').length),0);
    await page.getByRole('button', {name:'确认初始化',exact:true}).click();
    await page.getByLabel('Git 用户名称', {exact:true}).waitFor();
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1&truncated=1');
    await page.getByRole('button', { name: '生成候选', exact: true }).click();
    await page.getByRole('button', { name: '审阅', exact: true }).click();
    await page.getByText('差异预览已截断，请在候选目录中检查完整内容。', { exact: true }).waitFor();
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1&verification-required=1');
    await page.getByRole('button',{name:'生成候选',exact:true}).click();
    await page.getByRole('button',{name:'审阅',exact:true}).click();
    assert.equal(await page.getByRole('button',{name:'确认合并此版本',exact:true}).isEnabled(),false,'a new candidate cannot bypass its required verification');
    await page.getByRole('button',{name:'取消',exact:true}).click();
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.getByRole('region',{name:'Git 合并与恢复',exact:true}).getByText('组合检查通过',{exact:true}).waitFor();
    await page.getByRole('button',{name:'审阅',exact:true}).click();
    assert.equal(await page.getByRole('button',{name:'确认合并此版本',exact:true}).isEnabled(),true);
    assert.equal(await page.evaluate(()=>window.fixtureCalls.find(c=>c.action==='validate').revision),'c'.repeat(40));
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1&approval=1');
    await page.getByRole('button',{name:'生成候选',exact:true}).click();
    await page.getByRole('button',{name:'验证候选',exact:true}).click();
    await page.locator('.approval-card').getByRole('button',{name:'拒绝',exact:true}).click();
    await page.getByRole('button',{name:'重新验证',exact:true}).waitFor();
    await page.getByRole('button',{name:'重新验证',exact:true}).click();
    await page.locator('.approval-card').getByRole('button',{name:'允许一次',exact:true}).click();
    await page.getByRole('region',{name:'Git 合并与恢复',exact:true}).getByText('组合检查通过',{exact:true}).waitFor();
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1&slow=1');
    await page.getByRole('button',{name:'生成候选',exact:true}).click();
    await page.getByRole('button',{name:'验证候选',exact:true}).click();
    await page.getByRole('button',{name:'取消验证',exact:true}).click();
    await page.getByText('组合检查已取消',{exact:true}).waitFor();
    await page.goto('http://127.0.0.1:16529/target/git-settings/index.html?worktrees=1&approval=1');
    await page.getByRole('button',{name:'生成候选',exact:true}).click();
    await page.getByRole('button',{name:'验证候选',exact:true}).click();
    await page.locator('.approval-card').waitFor();
    await page.evaluate(()=>window.fixtureUnmount());
    await page.waitForFunction(()=>window.fixtureCalls.some(c=>c.action==='cancelValidation'),null,{timeout:3000});
    assert.deepEqual(errors, []); console.log('Git settings UI passed: identity reload, blank-secret preservation, host confirmation, exact-revision merge, required verification, reject/retry approval, cancellation and narrow layout.');
  } finally { if (browser) await browser.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
