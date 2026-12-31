// Exercise the production Sidebar without native calls or changes to user data.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/sidebar-project-chats');
  const largeCount = 200;
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, 'index.html'), '<!doctype html><html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body><div id="root"></div><script type="module" src="./fixture.jsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.jsx'), `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n.ts'; import '/src/icons.ts';
    import { ThemeProvider } from '/src/theme/ThemeProvider.tsx';
    import { Sidebar } from '/src/components/Sidebar.tsx';
    const counts = { Alpha: 8, Beta: 6, Five: 5, Empty: 0, Large: ${largeCount} };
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
    await page.goto('http://127.0.0.1:16528/target/sidebar-project-chats/index.html', {timeout:40000, waitUntil:'domcontentloaded'});
    const group=name=>page.locator('.sidebar-project-row').filter({has:page.locator('.sidebar-project-title',{hasText:new RegExp('^'+name+'$')})}).locator('..');
    const rows=name=>group(name).locator('[data-session-id]');
    for (const [id, pinned] of [['Beta-0', true], ['recent', false]]) {
      const row = page.locator(`[data-session-id="${id}"]`).first();
      await row.hover();
      const icons = await row.locator('.sidebar-action-button > svg').evaluateAll(nodes => nodes.map(svg => {
        const box = svg.getBoundingClientRect();
        const button = svg.parentElement;
        const plate = getComputedStyle(button, '::before');
        return {
          name: svg.classList.contains('lucide-pin') ? 'pin' : svg.classList.contains('lucide-archive') ? 'archive' : 'other',
          size: [box.width, box.height], stroke: getComputedStyle(svg.querySelector('path')).strokeWidth,
          hit: [button.offsetWidth, button.offsetHeight], plate: [plate.width, plate.height, plate.borderRadius],
          filled: getComputedStyle(svg).fill !== 'none',
        };
      }));
      const style = {size:[16,16], stroke:'1.2px', hit:[28,28], plate:['28px','28px','6px']};
      assert.deepEqual(icons, [{...style, name:'pin', filled:pinned}, {...style, name:'archive', filled:false}], id);
    }
    await rows('Alpha').first().waitFor({timeout:30000});
    const { browserLanguages, testI18n } = require('./test-i18n.cjs');
    for (const language of browserLanguages) {
      const { t } = testI18n(language);
      await page.evaluate(async lng => {
        const { default: i18n } = await import('/src/i18n.ts');
        await i18n.changeLanguage(lng);
      }, language);
      await page.getByRole('button', { name: t('sidebar.collapseSidebar'), exact: true }).waitFor();
      await group('Alpha').getByRole('button', { name: t('sidebar.showAllChats'), exact: true }).waitFor();
    }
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
    const rowStyle = async locator => {
      await locator.hover();
      return locator.evaluate(async el => {
        await Promise.all(el.getAnimations().map(animation => animation.finished));
        const { x, width, height } = el.getBoundingClientRect();
        const { borderRadius, backgroundColor } = getComputedStyle(el);
        return { x, width, height, borderRadius, backgroundColor };
      });
    };
    const recent = await rowStyle(page.locator('[data-session-id="recent"]'));
    assert.equal(recent.width, 320 - 2 * 12, 'the scrollbar stays inside the right inset');
    assert.deepEqual(await rowStyle(page.locator('.sidebar-create-button')), recent, 'match the recent chat hover in a scrolling list');
    await group('Large').getByRole('button',{name:'展开显示',exact:true}).click();
    assert.ok(await rows('Large').count()<largeCount,'large expanded lists keep virtualization');
    await group('Large').getByRole('button',{name:'收起',exact:true}).scrollIntoViewIfNeeded();
    await group('Large').locator('[data-session-id="Large-1"]').waitFor();
    await group('Large').getByRole('button',{name:'收起',exact:true}).click();
    assert.equal(await rows('Large').count(),5);
    await page.locator('.stable-scrollbar-gutter').evaluate(el=>{el.scrollTop=0;});
    await page.screenshot({path:path.join(out,'collapsed.png')});
    await page.reload();
    await rows('Alpha').first().waitFor();
    assert.equal(await rows('Alpha').count(),5,'fresh mounts default to five');
    const menu = page.getByRole('menu');
    const more = page.locator('.sidebar-section-heading button[aria-haspopup="menu"]');
    async function openMore(index, side) {
      const trigger = more.nth(index);
      await trigger.hover();
      const anchor = await trigger.boundingBox();
      await trigger.click();
      await menu.waitFor();
      await page.waitForTimeout(450);
      const box = await menu.boundingBox();
      const gap = side === 'bottom' ? box.y - (anchor.y + anchor.height) : anchor.y - (box.y + box.height);
      assert.ok(gap >= 4 && gap <= 14, `menu should clear its button, gap=${gap}`);
      assert.ok(Math.abs(box.x + box.width - anchor.x - anchor.width) <= 8, 'right edge follows button');
      assert.ok(box.x >= 0 && box.y >= 0 && box.y + box.height <= page.viewportSize().height);
      assert.equal(await trigger.evaluate(el => getComputedStyle(el).opacity), '1');
      assert.equal(await page.locator('[data-slot="hover-card-content"]:visible').count(), 0);
    }
    await page.evaluate(() => {
      localStorage.setItem('deepagent:sidebar-projects-collapsed', '1');
      localStorage.setItem('deepagent:sidebar-recent-collapsed', '1');
    });
    await page.reload();
    await openMore(0, 'bottom');
    assert.equal(await menu.getByRole('menuitemradio').count(), 3);
    assert.equal(await menu.getByText('排序条件').count(), 0, 'time criteria belong to the time submenu');
    await menu.getByRole('menuitemradio', {name:'近期项目'}).click();
    assert.equal(await page.evaluate(() => localStorage.getItem('deepagent:sidebar-organize-mode')), 'recent');
    await openMore(1, 'bottom');
    assert.equal(await menu.getByRole('menuitemradio').count(), 2);
    await menu.getByRole('menuitemradio', {name:'创建时间'}).click();
    await page.setViewportSize({width:520, height:410});
    await openMore(0, 'top');
    const time = page.getByRole('menuitem', {name:'按时间排序', exact:true});
    await time.focus();
    await page.keyboard.press('ArrowRight');
    const criteria = page.getByRole('menu', {name:'按时间排序', exact:true});
    await criteria.waitFor();
    assert.equal(await criteria.getByText('排序条件', {exact:true}).count(), 0);
    assert.equal(await criteria.getByRole('menuitemradio').count(), 2);
    assert.equal(await criteria.getByRole('menuitemradio', {checked:true, name:'创建时间'}).count(), 1);
    await criteria.getByRole('menuitemradio', {name:'更新时间'}).click();
    await menu.waitFor({state:'hidden'});
    assert.deepEqual(await page.evaluate(() => ['organize-mode','sort-criterion'].map(key=>localStorage.getItem('deepagent:sidebar-'+key))), ['time','updated']);
    // Time mode folds pinned projects into the timeline, leaving room below the trigger.
    await openMore(0, 'bottom');
    await time.hover();
    await criteria.getByRole('menuitemradio', {checked:true, name:'更新时间'}).focus();
    await page.keyboard.press('ArrowLeft');
    await criteria.waitFor({state:'hidden'});
    assert.ok(await time.evaluate(el => el === document.activeElement));
    await page.keyboard.press('Escape');
    await menu.waitFor({state:'hidden'});
    assert.ok(await more.first().evaluate(el => document.activeElement === el));
    assert.deepEqual(errors,[]);
    console.log('PASS: project chats, virtualization, menu placement and flip, shared sorting, keyboard and focus return');
  } finally {await browser?.close();await server.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
