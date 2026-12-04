// Exercise the production Sidebar without native calls or changes to user data.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/sidebar-project-chats');
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, 'index.html'), '<!doctype html><html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body><div id="root"></div><script type="module" src="./fixture.jsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.jsx'), `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n.ts'; import '/src/icons.ts';
    import { ThemeProvider } from '/src/theme/ThemeProvider.tsx';
    import { Sidebar } from '/src/components/Sidebar.tsx';
    const counts = { Alpha: 8, Beta: 6, Five: 5, Empty: 0, Large: 80 };
    const projects = Object.entries(counts).map(([name, session_count]) => ({name, path:'/fixture/'+name, session_count, pinned:name==='Beta', updated_at:1}));
    const sessions = Object.entries(counts).flatMap(([project, count]) => Array.from({length:count}, (_,i) => ({id:project+'-'+i, project, title:project+' chat '+i, mode:'agent', created_at:i+1, updated_at:i+1, ended:true, pinned:i===0})));
    sessions.push({id:'recent',title:'Recent chat',created_at:1,updated_at:1,ended:true,pinned:false,mode:'agent'});
    window.selected=[];
    const noop=()=>{};
    const props={sessions,projects,activeProjectPath:null,activeId:null,onSelect:id=>window.selected.push(id)};
    for(const name of ['onSelectProject','onNewChat','onAddProject','onPinSession','onArchiveSession','onArchiveAllSessions','onRemoveProject','onPinProject','onOpenProject','onOpenProjectMap','onEditProject','onAddProjectSection','onArchiveProject','onCollapse']) props[name]=noop;
    createRoot(document.getElementById('root')).render(<ThemeProvider><div style={{height:700,width:320,display:'flex'}}><Sidebar {...props}/></div></ThemeProvider>);
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile:false, logLevel:'error',
    cacheDir:path.join(root,'node_modules/.vite-sidebar-project-chats'), css:{postcss:root},
    optimizeDeps:{entries:[path.join(out,'index.html')]},
    server:{host:'127.0.0.1',port:16528,strictPort:true,watch:null}, plugins:[react()] });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({headless:true,...(process.env.UI_AUDIT_BROWSER
      ? {executablePath:process.env.UI_AUDIT_BROWSER} : {channel:process.platform==='win32'?'msedge':undefined})});
    const page=await browser.newPage({viewport:{width:800,height:800},reducedMotion:'reduce'});
    page.setDefaultTimeout(10000);
    const errors=[]; page.on('pageerror',e=>errors.push(e.message));
    await page.goto('http://127.0.0.1:16528/target/sidebar-project-chats/index.html');
    const group=name=>page.locator('.sidebar-project-row').filter({has:page.locator('.sidebar-project-title',{hasText:new RegExp('^'+name+'$')})}).locator('..');
    const rows=name=>group(name).locator('[data-session-id]');
    await rows('Alpha').first().waitFor({timeout:30000});
    assert.equal(await rows('Alpha').count(),5,'project must initially show only five chats');
    assert.equal(await rows('Beta').count(),5,'pinned projects also start collapsed to five chats');
    assert.equal(await rows('Five').count(),5);
    assert.equal(await group('Five').getByRole('button',{name:'展开显示',exact:true}).count(),0);
    assert.equal(await rows('Empty').count(),0);
    const expected=['Alpha-0','Alpha-7','Alpha-6','Alpha-5','Alpha-4'];
    assert.deepEqual(await rows('Alpha').evaluateAll(nodes=>nodes.map(n=>n.dataset.sessionId)),expected,'keep pin/time ordering');
    await group('Alpha').getByRole('button',{name:'展开显示',exact:true}).click();
    assert.equal(await rows('Alpha').count(),8);
    assert.equal(await rows('Beta').count(),5,'expansion is isolated by project');
    await group('Alpha').locator('[data-session-id="Alpha-1"] .sidebar-session-trigger').click();
    assert.deepEqual(await page.evaluate(()=>window.selected),['Alpha-1']);
    await group('Alpha').getByRole('button',{name:'收起',exact:true}).click();
    assert.equal(await rows('Alpha').count(),5);
    await group('Beta').getByRole('button',{name:'展开显示',exact:true}).focus();
    await page.keyboard.press('Enter');
    assert.equal(await rows('Beta').count(),6,'keyboard can expand pinned projects');
    await group('Alpha').locator('.sidebar-project-title').click();
    assert.equal(await rows('Alpha').count(),0,'folder collapse still works');
    await group('Alpha').locator('.sidebar-project-title').click();
    assert.equal(await rows('Alpha').count(),5);
    assert.equal(await page.locator('[data-session-id="recent"]').count(),1);
    await group('Large').getByRole('button',{name:'展开显示',exact:true}).click();
    assert.ok(await rows('Large').count()<80,'large expanded lists keep virtualization');
    await group('Large').getByRole('button',{name:'收起',exact:true}).scrollIntoViewIfNeeded();
    await group('Large').locator('[data-session-id="Large-1"]').waitFor();
    await group('Large').getByRole('button',{name:'收起',exact:true}).click();
    assert.equal(await rows('Large').count(),5);
    await page.locator('.stable-scrollbar-gutter').evaluate(el=>{el.scrollTop=0;});
    await page.screenshot({path:path.join(out,'collapsed.png')});
    await page.reload();
    await rows('Alpha').first().waitFor();
    assert.equal(await rows('Alpha').count(),5,'fresh mounts default to five');
    assert.deepEqual(errors,[]);
    console.log('PASS: five-chat limit, boundaries, ordering, independent expansion, selection, keyboard, folder collapse, virtualization and remount');
  } finally {await browser?.close();await server.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
