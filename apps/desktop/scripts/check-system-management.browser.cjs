const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');
const root = path.resolve(__dirname, '..');
const output = path.join(root, 'target/system-management');
fs.mkdirSync(output, { recursive: true });
const index = path.join(output, 'index.html');
fs.writeFileSync(index, '<!doctype html><html lang="zh"><meta charset="utf-8"><div id="root"></div><script type="module" src="./main.tsx"></script></html>');
fs.writeFileSync(path.join(output, 'main.tsx'), `
import React from 'react';
import { createRoot } from 'react-dom/client';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import '/src/i18n';
import '/src/icons';
import '/src/styles.css';
import { ThemeProvider } from '/src/theme/ThemeProvider';
import { bootstrapTheme } from '/src/theme/themeBootstrap';
import { App } from '/src/App';
localStorage.setItem('onboarding_complete','true');
localStorage.setItem('i18nextLng','zh');
localStorage.setItem('deepagent:left-sidebar-open','true');
bootstrapTheme();
mockWindows('main');
const tools = [{id:'node-24', name:'Node.js', capability:'node', target:'24', requirement:'>=20', size_bytes:1048576,
  version:'24.0.0', source:'system', managed:'damaged', path_conflict:false, available:true, busy:false}];
const resources = tools.map(tool => ({...tool, installed:false, available_for_platform:true}));
const report = { enabled:true, writable:true, free_bytes:1073741824, companions:{pip:'24.0'}, dependents:{}, tools };
window.calls = [];
const integration = { startup_enabled:false, path_enabled:false, path_entry:'C:/fixture/bin', supported:true };
mockIPC((command,args) => {
  if (/^(workspace_tools_|runtime_|system_integration_)/.test(command)) window.calls.push(command);
  switch(command) {
    case 'get_settings': return {configured:true, sandbox_mode:'none'};
    case 'harness_providers_list': return [{id:'test',channel:'Test',enabled:true,hasApiKey:true}];
    case 'get_sidebar_preferences': return {version:1,revision:0,sections:[],unread:{},session_sections:{},default_open_target:'start'};
    case 'composer_initialize': return {protocol_version:1,preferences:{revision:1,follow_up_behavior:'queue',long_text_protection:false}};
    case 'workspace_tools_set_enabled': report.enabled=args.enabled; return null;
    case 'system_management_backup_list': return { backups: [] };
    case 'workspace_tools_repair':
      tools.find(tool => tool.id === args.id).managed = 'installed';
      return;
    case 'workspace_tools_status': return structuredClone(report);
    case 'workspace_tools_diagnose':
      if(window.failNext){window.failNext=false;throw Error('fixture failure');}
      return structuredClone(report);
    case 'run_doctor': return [{name:'数据库',status:'ok',detail:'可用',fix_hint:null}];
    case 'system_integration_status': return structuredClone(integration);
    case 'system_integration_set_startup': integration.startup_enabled=args.enabled; return structuredClone(integration);
    case 'system_integration_set_path': integration.path_enabled=args.enabled; return structuredClone(integration);
    case 'runtime_roots': return {active_root:'C:/fixture',fallback_roots:['C:/fixture-old']};
    case 'runtime_catalog': case 'runtime_list': return resources;
    case 'get_usage_statistics': case 'harness_active_models': case 'harness_models_list': return [];
    default: return /^(list_|kb_|ssh_list_)/.test(command) ? [] : null;
  }
}, {shouldMockEvents:true});
createRoot(document.getElementById('root')).render(<ThemeProvider><App /></ThemeProvider>);
`);

async function run() {
  const { createServer } = await import('vite');
  const server = await createServer({root, configFile:path.join(root,'vite.config.ts'),logLevel:'error',
    cacheDir:path.join(output,'vite-cache'),
    // Prebundle lazy settings dependencies before interacting with the app.
    optimizeDeps:{entries:[index,'src/components/settings/{GeneralSettings,RuntimeResourceSettings,SystemManagementSettings}.tsx'],
      include:['@base-ui/react/menu','@base-ui/react/tooltip','@radix-ui/react-slider','strip-ansi']},
    server:{host:'127.0.0.1',port:Number(process.env.SYSTEM_MANAGEMENT_TEST_PORT || 1438),strictPort:true,watch:null,hmr:false}});
  let browser, page;
  const results=[];
  try {
    await server.listen();
    browser=await chromium.launch(process.env.UI_AUDIT_BROWSER ? {executablePath:process.env.UI_AUDIT_BROWSER} : {channel: process.platform==='win32'?'msedge':undefined});
    const origin=server.resolvedUrls.local[0];
    for (const [mode,width,height] of [['light',1280,900],['dark',900,600]]) {
      page=await browser.newPage({viewport:{width,height},colorScheme:mode,reducedMotion:'reduce'});
      const errors=[];
      const blockedOrigins=new Set();
      page.on('pageerror',err=>{errors.push(err.message);console.log(err.message)});
      await page.route('**/*',route=>{
        const url=route.request().url();
        if(url.startsWith(origin)) return route.continue();
        blockedOrigins.add(new URL(url).origin);
        return route.abort();
      });
      await page.goto(origin+'target/system-management/index.html',{timeout:180000});
      const button=(name,parent=page)=>parent.getByRole('button',{name,exact:true});
      const select=id=>page.locator('[data-cat="'+id+'"]').click();
      const area=page.locator('[data-settings-category="system"]');
      const dialog=page.getByRole('dialog');
      const shot=name=>page.screenshot({path:path.join(output,mode+'-'+name+'.png'),animations:'disabled'});
      const fits=async locator=>assert.ok(await locator.evaluate(n=>n.clientWidth>0&&n.scrollWidth<=n.clientWidth+1),'horizontal overflow');
      await page.locator('.app-navigation-bottom button[aria-label="设置"]').click({timeout:120000});
      await page.locator('[data-menu-item="settings"]').click();
      await select('system');
      for(const name of ['系统管理','系统集成','环境诊断','资源维护','软件更新','备份与迁移']) await area.getByRole('heading',{name,exact:true}).waitFor();
      const checkLanguages=async check=>{
        for(const language of require('./test-i18n.cjs').browserLanguages) {
          await page.evaluate(async lng=>(await import('/src/i18n.ts')).default.changeLanguage(lng).then(()=>null),language);
          await check(require(`../src/locales/${language}.json`).settings);
        }
      };
      await checkLanguages(async settings=>{
        await area.getByRole('heading',{name:settings.systemManagement.integration,exact:true}).waitFor();
        await button(settings.systemManagement.selectBackup,area).waitFor();
        await button(settings.config.workspaceTools.reinstall,area).waitFor();
      });
      for(const name of ['登录后启动','命令行工具 PATH']) {
        const switchControl = area.getByRole('switch',{name});
        assert.ok(await switchControl.isEnabled());
        await switchControl.click();
        await page.waitForFunction((node) => node?.getAttribute('aria-checked') === 'true', await switchControl.elementHandle());
      }
      assert.ok(await button('选择备份',area).isEnabled());
      assert.ok(await button('检查更新',area).isEnabled());
      const toggle=area.getByRole('switch',{name:'使用托管工具'});
      const ready=enabled=>area.locator('[data-workspace-tools] [role="switch"][aria-checked="'+enabled+'"]:enabled').waitFor();
      await ready(true);
      // Background status convergence must not put either action button into a
      // visible loading state. This catches the old 2s polling flicker.
      await page.waitForTimeout(2200);
      assert.ok(await button('运行诊断',area).isEnabled());
      assert.ok(await button('重新安装',area).isEnabled());
      await button('运行诊断',area).click();
      await dialog.getByText('数据库',{exact:true}).waitFor();
      await button('关闭',dialog).click();
      await dialog.waitFor({state:'hidden'});
      assert.deepEqual(await page.evaluate(()=>[innerWidth,innerHeight,matchMedia('(prefers-color-scheme: dark)').matches]),[width,height,mode==='dark']);
      await fits(area);await shot('system');
      await toggle.click();await ready(false);
      assert.ok(await button('重新安装',area).isEnabled());
      await button('重新安装',area).click();
      await dialog.getByText('已关闭托管工具。',{exact:false}).waitFor();
      await button('关闭',dialog).click();
      await dialog.waitFor({state:'hidden'});
      await select('general');await page.locator('[data-settings-category="general"] h2').first().waitFor();await select('system');await ready(false);
      await toggle.click();await ready(true);
      await button('诊断',area).click();await dialog.getByText('托管包异常',{exact:false}).waitFor();
      await fits(dialog);await shot('diagnosis');
      await button('修复工具',dialog).click();await dialog.getByText(/预计下载/).waitFor();
      await button('取消',dialog).click();await dialog.waitFor({state:'hidden'});
      await button('重新安装',area).click();await dialog.getByText(/预计下载/).waitFor();
      await page.keyboard.press('Escape');await dialog.waitFor({state:'hidden'});
      await page.evaluate(()=>{window.failNext=true});await button('诊断',area).click();
      await dialog.getByRole('alert').waitFor();await shot('failure');await button('重新检查',dialog).click();
      await dialog.getByText('Node.js >=20',{exact:true}).waitFor();
      await button('管理更多运行环境',dialog).click();await dialog.waitFor({state:'hidden'});
      const resources=page.locator('[data-settings-category="resources"]');
      await resources.getByText('Node.js',{exact:true}).waitFor();
      await checkLanguages(async settings=>{
        await resources.getByRole('searchbox',{name:settings.resources.search,exact:true}).waitFor();
        await button(settings.resources.actions.migrate,resources).waitFor();
      });
      await select('system');
      await button('打开资源',area).click();await resources.waitFor();
      await resources.getByRole('searchbox').fill('absent');await resources.getByText('未找到匹配的资源').waitFor();
      await resources.getByRole('searchbox').fill('node');await resources.getByText('Node.js',{exact:true}).waitFor();await shot('resources');
      await select('system');await ready(true);
      await button('诊断',area).click();
      await button('修复工具',dialog).click();
      await dialog.getByText(/预计下载/).waitFor();
      await button('修复工具',dialog).click();
      await dialog.getByText('托管包可用',{exact:true}).waitFor();
      assert.equal(await button('取消下载',dialog).count(),0);
      assert.ok(await button('复制报告',dialog).isEnabled());
      await shot('repair-complete');
      await button('关闭',dialog).click();await dialog.waitFor({state:'hidden'});
      assert.ok(await button('重新安装',area).isEnabled());
      const calls=await page.evaluate(()=>window.calls);
      assert.equal(calls.filter(c=>c==='workspace_tools_set_enabled').length,2);
      assert.equal(calls.filter(c=>c==='workspace_tools_diagnose').length,5);
      assert.ok(calls.includes('runtime_list'));
      assert.ok(calls.includes('system_integration_status'));
      assert.equal(calls.filter(c=>c==='system_integration_set_startup').length,1);
      assert.equal(calls.filter(c=>c==='system_integration_set_path').length,1);
      assert.equal(calls.filter(c=>c==='workspace_tools_repair').length,1);
      assert.ok(!calls.some(c=>/reinstall|runtime_install|uninstall/.test(c)));
      assert.deepEqual(errors,[]);
      results.push({mode,width,height,ipc:'mock',calls,blockedOrigins:[...blockedOrigins],errors});console.log(JSON.stringify(results.at(-1)));
      await page.close();
    }
    fs.writeFileSync(path.join(output,'browser.json'),JSON.stringify(results,null,2));
  } catch(e) {
    console.log(await page?.evaluate(()=>window.calls).catch(()=>[]));
    await page?.screenshot({path:path.join(output,'failed.png')}).catch(()=>{});throw e;
  } finally { await browser?.close();await server.close(); }
}
run().catch(e=>{console.error(e);process.exitCode=1;});
