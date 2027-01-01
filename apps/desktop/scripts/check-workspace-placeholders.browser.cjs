// Production navigation, workspace and recording components; IPC and microphone are fixtures.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = path.resolve(__dirname, '../target/workspace-placeholders-ui');
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, 'fixture.html'), `<!doctype html><html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./entry.tsx?run=${Date.now()}"></script></body></html>`);
fs.writeFileSync(path.join(output, 'entry.tsx'), `
import React,{useState} from 'react';
import {createRoot} from 'react-dom/client';
import {mockIPC,mockWindows} from '@tauri-apps/api/mocks';
import i18n from '/src/i18n';
window.setLanguage = lang => i18n.changeLanguage(lang).then(() => {});
import '/src/styles.css';
import {bootstrapTheme} from '/src/theme/themeBootstrap';
window.applyTheme=bootstrapTheme;
bootstrapTheme();
import {AppNavigationRail} from '/src/components/AppNavigationRail';
import DatabaseView from '/src/components/database/DatabaseView';
import {WorkspaceSidebar} from '/src/components/WorkspaceSidebar';
import {RemoteSidebar} from '/src/components/remote/RemoteSidebarShell';
import {PluginsView} from '/src/components/PluginsView';
import {RecordingPlugin} from '/src/components/plugins/RecordingPlugin';
import {RightSidebarWorkbench} from '/src/components/RightSidebarWorkbench';
import {createPluginTab} from '/src/components/plugins/pluginRegistry';
import {PLUGINS_CHANGED_EVENT} from '/src/api';
mockWindows('main');
const fixture=window.fixture={enabled:false,startCalls:0,settingsCalls:0,denied:true,skydiveCalls:0,canvasCalls:0};
mockIPC(async(command,args)=>{
  if(command==='plugin:window|get_all_windows') return ['main','studio-canvas'];
  if(command==='plugin:window|set_focus' && args.label==='studio-canvas') fixture.canvasCalls++;
  if(command==='list_plugins') return [['files','Files'],['meeting-recorder','会议记录'],['utilities','小工具'],['subagent-manager','子代理管理']].map(([name,display_name])=>({
    id:name+'@builtin',name,display_name,description:name,origin:'builtin',enabled:true,installed:true,available:true,keywords:[],capabilities:[],required_by:[]
  }));
  if(command==='list_plugin_apps') return [
    {id:'files',plugin_id:'files@builtin',component:'builtin:files'},
    {id:'recording',plugin_id:'meeting-recorder@builtin',component:'builtin:recording'},
    ...(fixture.enabled ? [{id:'utilities',plugin_id:'utilities@builtin',component:'builtin:utilities'}] : []),
  ];
  if(command==='speech_engine_installed'||command==='speech_model_installed') return true;
  if(command==='audio_start_recording') {
    fixture.startCalls++;
    if(fixture.denied) throw 'build input stream: A backend-specific error has occurred: 拒绝访问。(0x80070005)';
    return {id:'fixture-recording',status:'recording',duration_ms:0,started_at:Date.now(),audio_path:'D:/fixture.wav'};
  }
  if(command==='audio_stop_recording') return {id:'fixture-recording',status:'done',duration_ms:1000,audio_path:'D:/fixture.wav'};
  if(command==='plugin:opener|open_url'){fixture.settingsCalls++;fixture.settingsUrl=args.url;return;}
  if(command==='pet_preferences') return {enabled:false};
  return null;
});
function Fixture(){
  const [view,setView]=useState('start'),[tabs,setTabs]=useState([]),[active,setActive]=useState('new');
  const [databaseSlot,setDatabaseSlot]=useState(null);
  const noop=()=>{};
  return <div className="flex h-screen bg-bg-base text-text-base">
    <AppNavigationRail activeSurface={view} onHome={()=>setView('start')} onNewChat={noop} onOpenSearch={noop} onOpenCustomize={()=>setView('plugins')} onOpenKnowledge={noop} onOpenAutomation={noop} onOpenRemote={()=>setView('remote')} onOpenSkydive={()=>fixture.skydiveCalls++} onOpenSettings={noop} onLogout={noop} onOpenDatabase={()=>setView('database')}/>
    {view==='database'&&<div className="w-60 shrink-0"><WorkspaceSidebar title="数据库管理" onCollapse={()=>{fixture.collapsed=true}}><div className="flex min-h-0 flex-1 flex-col" ref={setDatabaseSlot}/></WorkspaceSidebar></div>}
    {view==='remote'&&<div className="w-60 shrink-0"><RemoteSidebar selected={null} connectRequestId={null} onSelect={noop} onConnectRequestHandled={noop}/></div>}
    <main className="min-w-0 flex-1">{view==='plugins'?<PluginsView/>:view==='database'?<DatabaseView sidebar={databaseSlot} onSelect={noop}/>:view==='remote'?null:view==='recording'?<RecordingPlugin/>:<RightSidebarWorkbench open onOpenChange={noop} tabs={tabs} activeTabId={active} onSelectTab={setActive} onCloseTab={()=>{setTabs([]);setActive('new')}} onShowLauncher={()=>setActive('new')} onSelectPlugin={card=>{const tab=createPluginTab(card.type, {}, {title:card.title});setTabs([tab]);setActive(tab.id)}}><div className="p-8"><button onClick={()=>{fixture.enabled=!fixture.enabled;window.dispatchEvent(new Event(PLUGINS_CHANGED_EVENT))}}>切换测试插件</button><button onClick={()=>setView('recording')}>录音测试</button></div></RightSidebarWorkbench>}</main>
  </div>;
}
createRoot(document.getElementById('root')).render(<Fixture/>);
`);

async function checkDatabase(page) {
  const button = name => page.getByRole('button', { name, exact: true });
  const menu = name => page.getByRole('menuitem', { name, exact: true });
  const dialog = page.getByRole('dialog');
  const field = name => dialog.getByLabel(name, { exact: true });
  const kind = id => dialog.locator('[data-db-option="' + id + '"]');
  const sidebar = page.getByRole('complementary', { name: '数据库管理侧边栏' });
  const info = page.getByRole('complementary', { name: '信息侧栏' });
  const tree = sidebar.getByRole('region', { name: '所有连接' });
  const node = name => tree.getByText(name, { exact: true });
  const toolbar = page.locator('#database-data-pane .database-toolbar');
  const data = page.locator('.database-table-panel');
  const rows = data.locator('tbody tr');
  const tag = name => data.getByRole('button', { name, exact: true });
  await page.locator('[data-nav="other"]').click();
  await page.locator('[data-nav-surface="database"]').click();
  await button('新建连接').click();
  assert.equal(await tree.locator('[data-connection]').count(), 0);
  await kind('mysql').waitFor();
  assert.equal(await dialog.locator('[data-db-option]').count(), 16);
  assert.equal(await dialog.getByRole('navigation').getByRole('button').count(), 11);
  await page.screenshot({ path: path.join(output, 'database-wizard.png') });
  for (const category of ['关系型数据库', '数仓分析', '国产数据库', '轻量数据库', '文档/缓存/检索', '图谱/向量', '时序数据库', '消息队列', '注册与配置']) {
    await button(category).click();
    assert.ok(await dialog.locator('[data-db-option]').count());
    await dialog.locator('[data-db-option] img').last().scrollIntoViewIfNeeded();
    await page.waitForFunction(() => Array.from(document.querySelectorAll('[data-db-option] img')).every(img => img.complete && img.naturalWidth > 0));
  }
  await button('关系型数据库').click();
  await button('将 MySQL 加入常用').click();
  await button('常用').click();
  assert.equal(await dialog.locator('[data-db-option]').count(), 1);
  await button('列表视图').click();
  await dialog.locator('.db-kind-list').waitFor();
  await button('网格视图').click();
  const search = dialog.getByRole('searchbox');
  await search.fill('none!');
  assert.ok(await button('下一步').isDisabled());
  await search.fill('sqlite');
  await kind('sqlite').dblclick();
  await field('数据库文件').fill('fixture.db');
  await button('上一步').click();
  await button('JDBC 连接').click();
  await field('JDBC URL').fill('jdbc:mysql://localhost:3306/test');
  await button('上一步').click();
  await search.fill('mysql');
  await kind('mysql').dblclick();
  assert.equal(await field('端口').inputValue(), '3306');
  await field('连接 URL（可选）').fill('mysql://preview@localhost:3307/preview_db');
  await button('解析').click();
  assert.equal(await field('端口').inputValue(), '3307');
  assert.equal(await field('默认数据库').inputValue(), 'preview_db');
  await field('连接名称').fill('Local MySQL');
  await dialog.getByRole('tab', { name: '隧道/代理' }).click();
  await dialog.getByRole('combobox').click();
  await page.getByRole('option', { name: 'SSH 隧道' }).click();
  await button('测试连接').click();
  await dialog.getByRole('alert').waitFor();
  await field('主机').fill('example.test');
  await button('测试连接').click();
  await dialog.getByText(/配置校验通过/).waitFor();
  await button('保存').click();
  const mysql = node('Local MySQL');
  await mysql.click();
  assert.equal(await node('preview_db').count(), 0);
  await mysql.dblclick();
  await node('preview_db').click();
  for (const name of ['表', '视图', '存储过程', '函数', '触发器', '事件', '查询']) await node(name).waitFor();
  await node('表').click();
  await node('users').click();
  await node('projects').click();
  await node('activity_logs').click();
  await tag('users').click();
  await data.getByRole('table', { name: 'users' }).waitFor();
  assert.equal(await data.getByRole('searchbox').count(), 0);
  assert.equal(await tree.getByText('所有连接').count(), 0);
  assert.equal(await data.evaluate(el => getComputedStyle(el).borderRadius), '0px');
  const checkRegions = async () => {
    const [create, list, tools, grid, details] = await Promise.all(
      [button('新建连接'), tree, toolbar, data, info].map(item => item.boundingBox()));
    assert.ok(create.y + create.height < list.y && create.width > list.width * 0.8);
    assert.ok(Math.abs(tools.y + tools.height - grid.y) < 1 && tools.x === grid.x);
    assert.ok(tools.width === grid.width);
    assert.ok(grid.x + grid.width < details.x && Math.abs(grid.y - details.y) < 1);
    assert.ok(Math.abs(grid.height - details.height) < 1 && details.width < grid.width);
    assert.ok(details.y + details.height <= page.viewportSize().height);
  };
  await checkRegions();
  await page.screenshot({ path: path.join(output, 'database.png') });
  await button('下一页').click();
  assert.equal(await rows.count(), 4);
  await button('上一页').click();
  await button('id').click();
  await button('id').click();
  assert.match(await rows.first().innerText(), /1024/);
  await button('重置视图').click();
  await rows.first().press('Enter');
  await info.getByText('lin.chen@example.com').waitFor();
  await tag('projects').click();
  await button('结构').click();
  assert.equal(await rows.count(), 4);
  await button('数据').click();
  await button('关闭 users').click();
  await tag('projects').press('Delete');
  await data.getByRole('table', { name: 'activity_logs' }).waitFor();
  await button('关闭 activity_logs').click();
  await button('打开数据表').click();
  await menu('users').click();
  await node('app_dev').click();
  await node('表').last().click();
  await node('users').last().click();
  await tag('app_dev.users').waitFor();
  await tag('preview_db.users').click();
  await button('全部折叠').click();
  await button('定位当前对象').click();
  await node('users').waitFor();
  const divider = page.locator('[aria-controls="database-data-pane database-info-pane"]');
  const handle = await divider.boundingBox();
  const before = await info.boundingBox();
  await page.mouse.move(handle.x + .5, handle.y + 100);
  await page.mouse.down();
  await page.mouse.move(handle.x - 64, handle.y + 100, { steps: 6 });
  await page.mouse.up();
  assert.ok((await info.boundingBox()).width > before.width + 40);
  await button('收起信息栏').click();
  await page.locator('#database-info-pane[data-collapsed]').waitFor({ state: 'attached' });
  await button('展开信息栏').click();
  await mysql.dblclick();
  assert.equal(await node('preview_db').count(), 0);
  assert.equal(await data.getByRole('table').count(), 0);
  await mysql.click({ button: 'right' });
  await menu('查看').waitFor();
  assert.equal(await page.getByRole('menuitem').count(), 10);
  assert.ok(await menu('关闭连接').isDisabled());
  assert.ok(await menu('新建查询').isDisabled());
  await menu('打开连接').click();
  await node('preview_db').waitFor();
  await mysql.click({ button: 'right' });
  await menu('新建数据库').click();
  await field('数据库').fill('local_copy');
  await button('保存').click();
  await node('local_copy').waitFor();
  await mysql.click({ button: 'right' });
  await menu('新建查询').click();
  await field('SQL').fill('SELECT 1');
  await button('保存').click();
  await data.getByText('SELECT 1').waitFor();
  await button('全部折叠').click();
  for (const [engine, name, root, group] of [
    ['postgres', 'PostgreSQL', 'postgres', 'public'], ['redis', 'Redis', 'db0', '键'],
    ['mongodb', 'MongoDB', 'default', '集合'], ['kafka', 'Apache Kafka', 'default', '主题'],
  ]) {
    await button('新建连接').click();
    await search.fill(engine);
    await kind(engine).dblclick();
    await field('连接名称').fill(name);
    await button('保存并连接').click();
    await node(root).click();
    await node(group).waitFor();
    assert.equal(await node('事件').count(), 0);
    await node(name).dblclick();
  }
  await mysql.click({ button: 'right' });
  await menu('查看').click();
  await dialog.getByText('localhost:3307').waitFor();
  await dialog.getByRole('button', { name: '关闭' }).last().click();
  await tree.locator('[data-connection]').first().press('Shift+F10');
  await menu('编辑').click();
  await field('连接名称').fill('Renamed');
  await button('保存').click();
  await node('Renamed').waitFor();
  await button('仅显示已打开的连接').click();
  assert.equal(await tree.locator('[data-connection]').count(), 1);
  await button('仅显示已打开的连接').click();
  await node('Redis').click({ button: 'right' });
  await menu('删除连接').click();
  await button('删除连接').click();
  await node('Redis').waitFor({ state: 'detached' });
  await button('展开 Renamed').click();
  await node('preview_db').click();
  await node('表').click();
  await node('users').click();
  await page.setViewportSize({ width: 890, height: 660 });
  await checkRegions();
  const fixed = await Promise.all([toolbar, tree, info].map(item => item.boundingBox()));
  const scrolled = await page.locator('.database-grid').evaluate(grid => {
    grid.scrollTo(120, 100);
    return grid.scrollLeft > 0 && grid.scrollTop > 0;
  });
  assert.ok(scrolled);
  assert.deepEqual(await Promise.all([toolbar, tree, info].map(item => item.boundingBox())), fixed);
  await page.setViewportSize({ width: 1280, height: 850 });
  await sidebar.getByRole('button', { name: '收起侧边栏', exact: true }).click();
  assert.equal(await page.evaluate(() => window.fixture.collapsed), true);
}

async function main() {
  const browser = await chromium.launch({ headless: true, channel: 'msedge' });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 850 } });
    const errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await page.goto((process.env.DESKTOP_UI_URL || 'http://127.0.0.1:1420') + '/target/workspace-placeholders-ui/fixture.html');
    await page.getByRole('button', { name: '切换测试插件' }).waitFor();
    if (process.argv.includes('--database-only')) {
      await checkDatabase(page);
      assert.deepEqual(errors, []);
      console.log('Database browsing, connection preview and compact layout passed');
      return;
    }
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.evaluate(() => window.applyTheme());
      assert.equal(await page.locator('html').evaluate(el => el.classList.contains('dark')), theme === 'dark');
      await page.locator('[data-tool="files"]').waitFor();
      await page.locator('[data-skydive-open]').click();
      assert.equal(await page.evaluate(() => window.fixture.skydiveCalls), 1);
      await page.getByRole('button', { name: '切换测试插件' }).click();
      for (const tool of ['recording', 'mobile_preview', 'canvas', 'utilities']) {
        await page.locator('[data-tool="' + tool + '"]').waitFor();
      }
      await page.screenshot({ path: path.join(output, 'launcher-' + theme + '.png') });
      await page.locator('[data-tool="canvas"]').click();
      await page.keyboard.press('Control+Alt+w');
      await page.waitForFunction(() => window.fixture.canvasCalls === 2, null, { timeout: 5000 });
      await page.locator('[data-tool="mobile_preview"]').click();
      await page.locator('[data-workbench-tab="mobile_preview"]').waitFor();
      for (const [key, tool] of [['m', 'recording'], ['u', 'utilities']]) {
        await page.keyboard.press('Control+Alt+' + key);
        await page.locator('[data-workbench-tab="' + tool + '"]').waitFor();
      }
      await page.locator('[data-nav="customize"]').click();
      const catalog = page.locator('.plugins-view');
      await catalog.getByText('Files', { exact: true }).first().waitFor();
      for (const name of ['会议记录', '子代理管理', '小工具']) {
        await catalog.getByText(name, { exact: true }).first().waitFor();
      }
      await page.screenshot({ path: path.join(output, 'plugins-' + theme + '.png') });
      await page.reload();
      await page.getByRole('button', { name: '切换测试插件' }).waitFor();
    }
    if (process.argv.includes('--routes-only')) {
      assert.deepEqual(errors, []);
      console.log('Restored routes and shortcuts passed in both themes');
      return;
    }
    await page.locator('[data-tool="files"]').waitFor();
    const utilities = page.getByRole('button', { name: /^小工具/ });
    assert.equal(await utilities.count(), 0);
    await page.getByRole('button', { name: '切换测试插件' }).click();
    await utilities.click();
    await page.getByRole('region', { name: '小工具', exact: true }).waitFor();
    assert.equal(await page.getByRole('heading', { name: '小工具', exact: true }).count(), 0);
    for (const lang of require('./test-i18n.cjs').browserLanguages) {
      const labels = require(`../src/locales/${lang}.json`);
      await page.evaluate(lang => window.setLanguage(lang), lang);
      await page.locator('[data-workbench-tab="utilities"]').getByText(labels.chatView.tools.utilities, { exact: true }).waitFor({ timeout: 3000 });
      await page.getByRole('region', { name: labels.chatView.tools.utilities, exact: true }).getByText(labels.common.underConstruction).waitFor({ timeout: 3000 });
    }
    if (process.argv.includes('--locales')) {
      assert.deepEqual(errors, []);
      console.log('Utilities tab and content switched languages in place');
      return;
    }
    await page.screenshot({ path: path.join(output, 'utilities.png') });
    await page.getByRole('button', { name: '切换测试插件' }).click();
    await page.getByRole('region', { name: '小工具', exact: true }).waitFor({ state: 'hidden' });
    assert.equal(await utilities.count(), 0);
    const more = page.getByRole('button', { name: '其他', exact: true });
    await more.click();
    assert.equal(await page.locator('[data-nav-surface="canvas"]').count(), 0);
    const panel = page.getByRole('menuitem', { name: '运维面板', exact: true });
    await panel.waitFor();
    assert.equal(await panel.getAttribute('data-nav-surface'), 'remote');
    assert.equal(await page.locator('[data-nav-surface="operations"]').count(), 0);
    await panel.click();
    await page.getByRole('heading', { name: '运维面板' }).waitFor();
    await page.getByRole('button', { name: '选择连接' }).waitFor();
    await checkDatabase(page);
    await page.getByRole('button', { name: '首页', exact: true }).click();
    await page.getByRole('button', { name: '录音测试', exact: true }).click();
    const start = page.getByRole('button', { name: '开始', exact: true });
    await start.click();
    await page.getByRole('alert').filter({ hasText: '麦克风访问被拒绝' }).waitFor();
    assert.equal(await start.isEnabled(), true);
    await start.click();
    await page.waitForFunction(() => window.fixture.startCalls === 2);
    await page.getByRole('button', { name: '打开麦克风设置' }).click();
    await page.waitForFunction(() => window.fixture.settingsCalls === 1);
    assert.equal(await page.evaluate(() => window.fixture.settingsUrl), 'ms-settings:privacy-microphone');
    await page.screenshot({ path: path.join(output, 'microphone-denied.png') });
    await page.evaluate(() => { window.fixture.denied = false; });
    await start.click();
    await page.getByRole('button', { name: '停止', exact: true }).waitFor();
    assert.equal(await page.getByRole('alert').count(), 0);
    await page.getByRole('button', { name: '停止', exact: true }).click();
    await start.waitFor();
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(output, 'result.json'), JSON.stringify({ routes: 2, utilitiesEnableDisable: true, deniedAttempts: 2, recoveredRecording: true, realMicrophoneUsed: false, pageErrors: errors }, null, 2));
    console.log('Workspace routes, plugin gating and microphone recovery UI passed');
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
