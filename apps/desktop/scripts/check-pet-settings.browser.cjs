// Exercise the real pet settings/player with an isolated native bridge and the
// real bundled media. No user settings, host credentials or model calls are used.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/pet-audit');
  const media = path.join(root, 'src-tauri/resources/pets/dsh-pet');
  fs.mkdirSync(out, { recursive: true });
  const catalog = JSON.parse(fs.readFileSync(path.join(media, 'catalog.json'), 'utf8'));
  const core = path.join(out, 'native-core.js');
  const windowApi = path.join(out, 'native-window.js');
  fs.writeFileSync(core, `
    const catalog = ${JSON.stringify(catalog)};
    const host = window.parent !== window ? window.parent : window;
    export const harness = host.__petHarness ||= {
      catalog, listeners: new Map(), calls: [], created: 0, model: 'DeepSeek', pendingPreferences: [], deferPreferences: false,
      missingPacks: catalog.characters.map(c=>c.id), downloads: [],
      work: {activeRuns:0, pendingApprovals:0, runningActions:0},
      preferences: {enabled:true,sleeping:false,characterId:'blue-maid',size:462,alwaysOnTop:true,followWork:true,bubbles:true},
      emit(name,payload) {for(const listener of this.listeners.get('pet://'+name)||[]) listener({payload});}
    };
    export const isTauri = () => true;
    export const convertFileSrc = value => '/pet-media/' + value.substring('AUDIT_ROOT/'.length);
    export async function invoke(command, args) {
      harness.calls.push({command,args});
      if(command==='pet_get_state') return {catalog,missingPacks:[...harness.missingPacks],preferences:{...harness.preferences},resourceRoot:'AUDIT_ROOT',stageTop:88,stageLeft:208,sizeMin:280,sizeMax:800,visible:true};
      if(command==='pet_download_character') {
        harness.downloads.push(args.id);
        harness.emit('download',[args.id,37]);
        await new Promise((resolve,reject)=>harness.transfer={resolve,reject});
        harness.missingPacks=harness.missingPacks.filter(id=>id!==args.id);
        harness.emit('catalog');
        return;
      }
      if(command==='pet_get_preferences') return {...harness.preferences};
      if(command==='pet_update_preferences') {
        if(harness.deferPreferences) await new Promise((resolve,reject)=>harness.pendingPreferences.push({resolve,reject}));
        Object.assign(harness.preferences,args.patch);
        if(args.patch.enabled) harness.preferences.sleeping=false;
        harness.emit('preferences',{...harness.preferences});
        return {...harness.preferences};
      }
      if(command==='pet_work_snapshot') return {...harness.work};
      if(command==='pet_roam') return args.request ? true : null;
      if(command==='pet_render_failed') throw new Error(args.error);
      return null;
    }
  `);
  fs.writeFileSync(windowApi, `
    import {harness} from './native-core.js';
    export function getCurrentWebviewWindow() {return {async listen(name, fn) {
      if(!harness.listeners.has(name)) harness.listeners.set(name,new Set());
      harness.listeners.get(name).add(fn); return ()=>harness.listeners.get(name).delete(fn);
    }}};
  `);
  fs.writeFileSync(path.join(out, 'index.html'), '<html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.tsx'), `
    import React,{useState} from 'react';
    import {createRoot} from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n.ts'; import '/src/icons.ts';
    import {PetSettings} from '/src/components/settings/PetSettings.tsx';
    import {PetWindow} from '/src/pet/PetWindow.tsx';
    import {harness} from './native-core.js';
    import {Button} from '/src/components/shadcn/button.tsx';
    const pet=new URLSearchParams(location.search).has('pet');
    if(pet) await import('/src/pet/pet.css');
    function Controls(){const [n,setN]=useState(0);return <div className="flex flex-wrap gap-2">{[
      ['模拟工作',()=>harness.work={activeRuns:1,pendingApprovals:0,runningActions:1}],
      ['模拟审批',()=>harness.work={activeRuns:1,pendingApprovals:1,runningActions:0}],
      ['完成任务',()=>{harness.work={activeRuns:0,pendingApprovals:0,runningActions:0};harness.emit('completed','completed')}],
      ['模拟模型切换',()=>harness.model='GPT'],
      ['恢复空闲',()=>harness.work={activeRuns:0,pendingApprovals:0,runningActions:0}],
    ].map(([label,action])=><Button key={label} variant="outline" onClick={()=>{action();setN(n+1)}}>{label}</Button>)}</div>}
    createRoot(document.getElementById('root')).render(pet?<PetWindow/>:<div className="flex items-start gap-4 p-6 text-text-base">
      <div className="settings-section shrink-0" style={{width:700}}><PetSettings onCreatePet={()=>{harness.created++}}/></div>
      <div><Controls/><iframe title="桌宠预览" id="pet-frame" src="./index.html?pet" style={{width:878,height:550,border:'1px solid #ddd'}}/></div>
    </div>);
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({ root, configFile: false, logLevel: 'error',
    cacheDir: path.join(root, 'node_modules/.vite-pet-audit'), css: { postcss: root },
    resolve: { alias: { '@tauri-apps/api/core': core, '@tauri-apps/api/webviewWindow': windowApi } },
    optimizeDeps: { entries: [path.join(out, 'index.html')] },
    server: {host:'127.0.0.1',port:16541,strictPort:true,watch:null}, plugins: [react(), {
      name:'pet-audit-media', configureServer(server) {
        server.middlewares.use('/pet-media', (req,res,next) => {
          const relative = decodeURIComponent(req.url.split('?')[0]).replace(/^\//,'');
          const file = path.resolve(media, relative);
          if(!file.startsWith(media+path.sep) || !fs.existsSync(file)) return next();
          res.setHeader('Content-Type',file.endsWith('.webm')?'video/webm':file.endsWith('.gif')?'image/gif':'image/png');
          res.setHeader('Content-Length',fs.statSync(file).size);
          fs.createReadStream(file).pipe(res);
        });
      }
    }] });
  let browser;
  try {
    await server.listen();
    if(process.env.PET_AUDIT_SERVE) {
      console.log('Pet audit fixture: http://127.0.0.1:16541/target/pet-audit/index.html');
      await new Promise(()=>{});
    }
    browser=await chromium.launch({headless:true, ...(process.env.UI_AUDIT_BROWSER?{executablePath:process.env.UI_AUDIT_BROWSER}:{channel:process.platform==='win32'?'msedge':undefined})});
    const page=await browser.newPage({viewport:{width:1660,height:1100}});
    const errors=[]; page.on('pageerror',error=>errors.push(error.message));
    await page.goto('http://127.0.0.1:16541/target/pet-audit/index.html');
    await page.getByRole('heading',{name:'我的宠物',exact:true}).waitFor().catch(async error=>{
      console.error('Pet fixture diagnostics:',errors,await page.locator('body').innerText());
      await page.screenshot({path:path.join(out,'failure.png'),fullPage:true});
      throw error;
    });
    const card = id => page.locator(`[data-pet-card="${id}"] button[aria-pressed]`);
    const cardMeta = id => page.locator(`[data-pet-card="${id}"] > div`);
    const preview = page.locator('[data-pet-preview]');
    const presented = id => page.waitForFunction(id=>document.querySelector('[data-pet-preview]')?.dataset.presentedPet===id,id);
    await presented('blue-maid');
    for (const language of require("./test-i18n.cjs").browserLanguages) {
      const messages = require(`../src/locales/${language}.json`).desktopPet;
      await page.evaluate(async lng => (await import('/src/i18n.ts')).default.changeLanguage(lng).then(() => null), language);
      await page.getByRole('heading', {name:messages.collection, exact:true}).waitFor();
      await preview.getByText(messages.names['blue-maid'], {exact:true}).waitFor();
      await page.getByRole('button', {name:messages.customize, exact:true}).waitFor();
    }
    await page.getByRole('button',{name:'自定义',exact:true}).click();
    const customize = page.locator('[data-slot="popover-content"]:visible');
    await customize.waitFor();
    assert.equal(await customize.evaluate(node => node.offsetWidth), 316);
    assert.deepEqual(await customize.getByRole('switch').evaluateAll(list => list.map(node =>
      [node.offsetWidth, node.offsetHeight, node.firstElementChild.offsetWidth, node.firstElementChild.offsetHeight])),
      [[40, 20, 22, 20], [40, 20, 22, 20], [40, 20, 22, 20]]);
    const size = customize.getByRole('textbox');
    const apply = customize.getByRole('button', {name:'应用', exact:true});
    await size.fill('100');
    assert.equal(await apply.isDisabled(), true);
    await customize.getByText('280–800 px', { exact: true }).waitFor();
    await size.fill('462');
    await customize.getByRole('switch', {name:'气泡提示'}).click();
    await page.waitForFunction(() => !window.__petHarness.preferences.bubbles);
    await customize.getByRole('switch', {name:'气泡提示'}).click();
    await page.waitForFunction(() => window.__petHarness.preferences.bubbles);
    await apply.click();
    await customize.waitFor({state:'hidden'});
    const pendingCard = card('gpt');
    const downloads = () => page.evaluate(()=>window.__petHarness.downloads);
    assert.deepEqual(await downloads(),[]);
    // Every collection card has a bundled cover, including packs that are not
    // downloaded yet. The full animation remains lazy.
    assert.equal(await page.locator('button[aria-pressed] img').count(),catalog.characters.length);
    assert.equal(await page.locator('[data-pet-card]').count(),catalog.characters.length);
    for (const character of catalog.characters) {
      const item = page.locator(`[data-pet-card="${character.id}"]`);
      assert.equal(await item.locator(':scope > button img').count(),1,character.id);
      assert.equal(await item.locator(':scope > div').count(),1,character.id);
      assert.equal(await item.locator(':scope > div').getByText(character.name,{exact:true}).count(),1,character.id);
    }
    await pendingCard.click();
    await cardMeta('gpt').getByText('37%',{exact:true}).waitFor();
    await page.evaluate(()=>window.__petHarness.transfer.reject(new Error('test download failed')));
    await page.locator('#message-root').getByRole('alert').filter({hasText:'test download failed'}).waitFor();
    assert.equal(await page.locator('.pet-preferences > [role="alert"]').count(), 0);
    await presented('blue-maid');
    assert.deepEqual(await downloads(),['gpt']);
    await card('blue-maid').click();
    await cardMeta('blue-maid').getByText('37%',{exact:true}).waitFor();
    await page.evaluate(()=>window.__petHarness.transfer.resolve());
    await card('gpt').waitFor();
    assert.deepEqual(await downloads(),['gpt','blue-maid']);
    await pendingCard.click();
    await cardMeta('gpt').getByText('37%',{exact:true}).waitFor();
    await page.evaluate(()=>window.__petHarness.transfer.resolve());
    await presented('gpt');
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.characterId),'gpt');
    assert.equal(await page.locator('button[aria-pressed] img').count(),catalog.characters.length);
    await card('blue-maid').click();
    await presented('blue-maid');
    assert.deepEqual(await downloads(),['gpt','blue-maid','gpt']);
    // The rest of the playback suite exercises a fully populated cache.
    await page.evaluate(()=>{const h=window.__petHarness;h.missingPacks=[];h.emit('catalog')});
    await card('claude').waitFor();
    await page.evaluate(()=>{
      const h=window.__petHarness;h.deferPreferences=true;
      h.beforeSwitchImages=[...document.querySelectorAll('button[aria-pressed] img')];
      h.beforeVideos=[...document.querySelectorAll('[data-pet-preview] video')];
    });
    await card('gpt').click();
    await page.waitForFunction(()=>window.__petHarness.pendingPreferences.length===1);
    await card('claude').click();
    await card('grok').click();
    await presented('grok');
    const pending=await page.evaluate(()=>{
      const cards=[...document.querySelectorAll('button[aria-pressed]')];
      return {opacity:cards.map(card=>getComputedStyle(card).opacity),enabled:cards.every(card=>!card.disabled),
        selected:cards.find(c=>c.getAttribute('aria-pressed')==='true')?.getAttribute('aria-label'),
        sameImages:cards.every((card,i)=>card.querySelector('img')===window.__petHarness.beforeSwitchImages[i]),
        sameVideos:[...document.querySelectorAll('[data-pet-preview] video')].every((v,i)=>v===window.__petHarness.beforeVideos[i])};
    });
    assert.equal(pending.enabled,true,'all cards remain interactive during a save');
    assert.equal(pending.sameImages,true);
    assert.equal(pending.sameVideos,true,'the shared player stays mounted across choices');
    assert.match(pending.selected,/Grok/);
    assert.deepEqual(pending.opacity,catalog.characters.map(()=> '1'));
    await page.getByRole('button',{name:'关闭桌宠',exact:true}).click();
    await page.getByRole('button',{name:'开启桌宠',exact:true}).waitFor();
    await page.evaluate(()=>window.__petHarness.pendingPreferences.shift().resolve());
    await page.waitForFunction(()=>window.__petHarness.pendingPreferences.length===1);
    assert.equal(await preview.getAttribute('data-requested-pet'),'grok');
    assert.equal(await page.getByRole('button',{name:'开启桌宠',exact:true}).isEnabled(),true);
    await page.screenshot({path:path.join(out,'switch-pending.png'),fullPage:true});
    await page.evaluate(()=>{const h=window.__petHarness;h.deferPreferences=false;h.pendingPreferences.shift().resolve();});
    await page.waitForFunction(()=>window.__petHarness.preferences.characterId==='grok'&&!window.__petHarness.preferences.enabled);
    await page.getByRole('button',{name:'开启桌宠',exact:true}).click();

    // A failed native save reconciles its receipt, then processes the latest intent.
    await page.evaluate(()=>window.__petHarness.deferPreferences=true);
    await card('gpt').click();
    await page.waitForFunction(()=>window.__petHarness.pendingPreferences.length===1);
    await card('kimi').click();
    await page.evaluate(()=>window.__petHarness.pendingPreferences.shift().reject(new Error('simulated save failure')));
    await page.waitForFunction(()=>window.__petHarness.pendingPreferences.length===1);
    assert.equal(await preview.getAttribute('data-requested-pet'),'kimi');
    await page.evaluate(()=>{const h=window.__petHarness;h.deferPreferences=false;h.pendingPreferences.shift().resolve();});
    await page.waitForFunction(()=>window.__petHarness.preferences.characterId==='kimi');
    await presented('kimi');

    // Hold back a new video's network response. The previous frame and caption
    // must stay visible; no three-view sheet or blank frame may be inserted.
    await page.evaluate(()=>{
      const p=document.querySelector('[data-pet-preview]');
      window.__petHarness.posterInsertions=0;
      window.__petHarness.previewObserver=new MutationObserver(records=>{
        for(const r of records) for(const node of r.addedNodes)
          if(node.nodeType===1&&(node.matches('.pet-poster')||node.querySelector('.pet-poster'))) window.__petHarness.posterInsertions++;
      });
      window.__petHarness.previewObserver.observe(p,{childList:true,subtree:true});
    });
    let releaseMedia;
    const mediaGate=new Promise(resolve=>releaseMedia=resolve);
    await page.route('**/pet-media/ai-pet-7in1/gemini/webm/**',async route=>{await mediaGate;await route.continue().catch(()=>{});});
    await card('gemini').click();
    await page.waitForFunction(()=>document.querySelector('[data-pet-preview]')?.dataset.requestedPet==='gemini');
    assert.equal(await preview.getAttribute('data-presented-pet'),'kimi');
    assert.equal(await preview.locator('.pet-poster').count(),0);
    assert.equal(await preview.locator('video').evaluateAll(videos=>videos.some(v=>v.style.opacity==='1'&&v.readyState>=2)),true);
    await card('glm').click();
    await presented('glm');
    releaseMedia();
    await page.unroute('**/pet-media/ai-pet-7in1/gemini/webm/**');
    assert.equal(await preview.getAttribute('data-presented-pet'),'glm','stale media cannot replace latest request');

    // Fail all clips for one requested pet; retain the old pet and allow retry.
    await page.route('**/pet-media/ai-pet-7in1/claude/webm/**',route=>route.fulfill({status:404,body:''}));
    await card('claude').click();
    await preview.getByRole('status').filter({hasText:'预览加载失败'}).waitFor();
    assert.equal(await preview.getAttribute('data-presented-pet'),'glm');
    assert.equal(await preview.locator('.pet-poster').count(),0);
    await page.unroute('**/pet-media/ai-pet-7in1/claude/webm/**');
    await preview.getByRole('button',{name:'重试',exact:true}).click();
    await presented('claude');
    assert.equal(await page.evaluate(()=>window.__petHarness.posterInsertions),0);
    await page.evaluate(()=>window.__petHarness.previewObserver.disconnect());
    // The floating window reports the deliberately failed clips above; reset
    // those expected diagnostics before checking normal runtime behavior.
    await page.evaluate(()=>window.__petHarness.calls=window.__petHarness.calls.filter(c=>c.command!=='pet_render_failed'));
    for(const character of catalog.characters) {
      await card(character.id).click();
      await page.waitForFunction(id=>window.__petHarness.preferences.characterId===id,character.id);
      await presented(character.id);
      const frame=page.frames().find(f=>f.url().includes('?pet'));
      await frame.waitForFunction(id=>[...document.querySelectorAll('.pet-video')].some(v=>v.style.opacity==='1' && v.videoWidth>0 && !v.paused && decodeURIComponent(v.src).includes(id==='blue-maid'?'/pet-media/webm/':`/${id}/webm/`)),character.id);
      const playing=await frame.evaluate(()=>[...document.querySelectorAll('.pet-video')].find(v=>v.style.opacity==='1')?.src);
      assert.ok(decodeURIComponent(playing).includes(character.id==='blue-maid'?'/webm/':`/${character.id}/webm/`),character.id);
    }
    await card('gpt').click();
    const pet=page.frameLocator('#pet-frame');
    await pet.getByRole('button',{name:'GPT 龙娘',exact:true}).click({button:'right'});
    await pet.getByRole('menuitem',{name:'互动动作',exact:true}).click();
    await pet.getByRole('menuitem',{name:'专属',exact:true}).click();
    const special=catalog.characters.find(c=>c.id==='gpt').groups.find(g=>g.id==='专属').actions[0];
    await pet.getByRole('menuitem',{name:special,exact:true}).click();
    const petFrame=page.frames().find(f=>f.url().includes('?pet'));
    await petFrame.waitForFunction(name=>[...document.querySelectorAll('.pet-video')].some(v=>v.style.opacity==='1' && decodeURIComponent(v.src).endsWith('/'+name+'.webm')),special);
    // A character change must dismiss this character's manual action as well.
    await card('claude').click();
    await card('gpt').click();
    await page.getByRole('button',{name:'模拟模型切换',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.characterId),'gpt');
    await page.getByRole('button',{name:'模拟审批',exact:true}).click();
    await pet.getByRole('status').filter({hasText:'等待确认'}).waitFor();
    await page.getByRole('button',{name:'完成任务',exact:true}).click();
    await pet.getByRole('status').filter({hasText:'任务已完成'}).waitFor();
    await page.getByRole('button',{name:'模拟工作',exact:true}).click();
    await page.getByRole('button',{name:'自定义',exact:true}).click();
    await page.getByRole('switch',{name:'跟随工作状态',exact:true}).click();
    await petFrame.waitForFunction(()=>[...document.querySelectorAll('.pet-video')].some(v=>v.style.opacity==='1' && decodeURIComponent(v.src).endsWith('/待机呼吸休闲.webm')));
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.followWork),false);
    await page.getByRole('switch',{name:'跟随工作状态',exact:true}).click();
    await petFrame.waitForFunction(()=>[...document.querySelectorAll('.pet-video')].some(v=>v.style.opacity==='1' && decodeURIComponent(v.src).endsWith('/工作状态-忙碌点按.webm')));
    await page.getByRole('textbox').fill('560');
    await page.getByRole('button',{name:'应用',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.size),560);
    await page.getByRole('button',{name:'添加小伙伴',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__petHarness.created),1);
    await page.getByRole('button',{name:'关闭桌宠',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.enabled),false);
    await page.getByRole('button',{name:'开启桌宠',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.__petHarness.preferences.enabled),true);
    await petFrame.waitForFunction(()=>[...document.querySelectorAll('.pet-video')].some(v=>v.style.opacity==='1' && !v.paused && v.currentTime>0.1));
    const rendered=await petFrame.evaluate(()=>{
      const video=[...document.querySelectorAll('.pet-video')].find(v=>v.style.opacity==='1');
      const css=getComputedStyle(video),rect=video.getBoundingClientRect();
      const canvas=document.createElement('canvas');canvas.width=160;canvas.height=90;
      const ctx=canvas.getContext('2d');ctx.drawImage(video,0,0,160,90);
      const pixels=ctx.getImageData(0,0,160,90).data;
      let transparent=0,visible=0;
      for(let i=3;i<pixels.length;i+=4){if(pixels[i]===0)transparent++;if(pixels[i]>0)visible++;}
      return {rect:rect.toJSON(),opacity:css.opacity,transparent,visible};
    });
    console.log('Rendered video:',JSON.stringify(rendered));
    assert.ok(rendered.rect.width>200 && rendered.rect.height>100);
    assert.ok(rendered.transparent>0 && rendered.visible>0,'a visible animated character on a transparent canvas');
    await page.screenshot({path:path.join(out,'settings-and-pet.png'),fullPage:true});
    assert.deepEqual(errors,[]);
    assert.equal(await page.evaluate(()=>window.__petHarness.calls.filter(c=>c.command==='pet_render_failed').length),0);
    fs.writeFileSync(path.join(out,'evidence.json'),JSON.stringify({characters:catalog.characters.map(c=>({id:c.id,animations:Object.keys(c.actions).length})),errors},null,2));
    console.log('Pet settings, all seven video players, explicit selection, task/approval cues, customization and creation entry passed.');
  } finally {await browser?.close();await server.close();}
})().catch(error=>{console.error(error);process.exitCode=1});
