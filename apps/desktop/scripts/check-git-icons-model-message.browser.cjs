// Production React components; synthetic provider failures, no native mutations.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/git-icons-model-message');
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, 'index.html'), '<html><body><div id="root"></div><script type="module" src="./fixture.jsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.jsx'), `
    import React from 'react'; import {createRoot} from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n.ts'; import '/src/icons.ts';
    import {ThemeProvider} from '/src/theme/ThemeProvider';
    import {ModelsSettings} from '/src/components/settings/ModelsSettings';
    import {GitWorkbench} from '/src/components/git/GitWorkbench';
    const changes={project_path:'D:/fixture',repo_root:'D:/fixture',is_repo:true,additions:0,deletions:0,files:[]};
    createRoot(document.getElementById('root')).render(<ThemeProvider><main style={{padding:24,height:'100vh'}}>
      {location.search.includes('git')?<GitWorkbench projectPath='D:/fixture' status={{is_repo:true,current_branch:'main'}} changes={changes} onClose={()=>window.closedGit=true}/>:<ModelsSettings/>}
    </main></ThemeProvider>);
  `);
  const modelBridge = `
    export const HARNESS_PROTOCOLS=['responses'],HARNESS_THINKING_LEVELS=[],HARNESS_BALANCE_KINDS=['none'];
    export async function listHarnessProviders(){return [{id:'fixture',channel:'测试供应商',logo:'',websiteUrl:'',modelUrl:'https://example.invalid/v1',protocol:'responses',enabled:true,hasApiKey:true}]}
    export async function listHarnessModels(){return [{providerId:'fixture',modelName:'saved-model',displayName:'已保存模型',contextWindow:128000,outputLimit:8192,active:true}]}
    export async function fetchHarnessModels(){window.fetchAttempts=(window.fetchAttempts||0)+1;throw Error('合成网络失败');}
    export async function removeHarnessProvider(){} export async function saveHarnessProvider(){}
    export async function saveHarnessModel(){} export async function setHarnessModelActive(){}
    export async function getHarnessModelSelection(){return null}
    export async function listActiveHarnessModels(){return []}
    export async function searchHarnessModelCatalog(){return []}
    export async function selectHarnessModel(){}
    export async function fetchSelectedHarnessBalance(){return null}
  `;
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, logLevel: 'error',
    cacheDir: path.join(out, '.vite'), css: { postcss: root },
    optimizeDeps: { entries: [path.join(out, 'index.html')] },
    server: { host: '127.0.0.1', port: 0, watch: null },
    plugins: [{ name: 'synthetic-provider', enforce: 'pre', load(id) {
      if (id.replaceAll('\\', '/').endsWith('/src/harnessModelsApi.ts')) return modelBridge;
    } }, react()],
  });
  let browser, page;
  const errors = [];
  try {
    await server.listen();
    browser = await chromium.launch({ headless: true, channel: process.platform === 'win32' ? 'msedge' : undefined });
    page = await browser.newPage({ viewport: { width: 1280, height: 860 }, reducedMotion: 'reduce' });
    page.on('pageerror', error => errors.push(error.message));
    const url = server.resolvedUrls.local[0] + 'target/git-icons-model-message/index.html';
    await page.goto(url);
    await page.getByText('已保存模型', { exact: true }).waitFor();
    await page.getByRole('button', { name: '拉取模型', exact: true }).click();
    const alert = page.locator('#message-root [role="alert"]');
    await alert.getByText(/拉取模型失败.*合成网络失败/).waitFor();
    assert.equal(await alert.locator('svg.lucide-circle-alert').count(), 1);
    assert.equal(await page.locator('main [role="alert"]').count(), 0);
    assert.equal(await page.getByText('已保存模型', { exact: true }).count(), 1);
    await page.screenshot({ path: path.join(out, 'model-fetch-message.png') });
    await page.getByRole('button', { name: '拉取模型', exact: true }).click();
    await page.waitForFunction(() => window.fetchAttempts === 2);
    await page.goto(url + '?git');
    await page.getByText('Git 变更', { exact: true }).waitFor();
    assert.equal(await page.locator('main svg[data-prefix]').count(), 0);
    assert.ok(await page.locator('main svg.lucide').count() >= 9);
    for (const label of ['变更', '分支', '上传', '修改记录', '任务成果', '仓库配置']) {
      assert.equal(await page.getByRole('button', { name: label, exact: true }).locator('svg.lucide').count(), 1);
    }
    await page.screenshot({ path: path.join(out, 'git-component-icons.png') });
    await page.getByRole('button', { name: '关闭 Git', exact: true }).click();
    assert.equal(await page.evaluate(() => window.closedGit), true);
    assert.deepEqual(errors, []);
    console.log('Passed: model failure message, retained rows and retry; Git component icons; no page errors.');
  } catch (error) {
    await page?.screenshot({ path: path.join(out, 'failure.png') });
    console.error('Page errors:', errors);
    throw error;
  } finally { await browser?.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
