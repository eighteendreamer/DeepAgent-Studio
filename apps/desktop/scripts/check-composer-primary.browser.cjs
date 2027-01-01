// Render the production Composer with a held run; never invoke a model or user DB.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || "playwright");

async function checkVoice(page, input, output) {
  const mic = page.getByRole("button", { name: "语音输入", exact: true });
  await mic.waitFor();
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__, invoke = host.invoke;
    const check = window.check;
    check.voiceStops = [];
    host.transformCallback = () => 1;
    host.invoke = async (command, args) => {
      if (command === "composer_voice_start") {
        if (check.missing) throw "resources";
        check.voiceId = args.id;
        args.updates.onmessage({ kind: "listening" });
        for (let i = 0; i < 55; i++)
          args.updates.onmessage({ kind: "level", peak: (i * 5111) % 20000, seconds: 4 });
        args.updates.onmessage({ kind: "preview", text: "临时预览" });
        return new Promise(resolve => { check.finishVoice = resolve; });
      }
      if (command === "composer_voice_stop") {
        check.voiceStops.push([args.id === check.voiceId, args.discard]);
        return;
      }
      return invoke(command, args);
    };
    window.addEventListener("deepagent:open-resources", () => { check.resources = true; });
  });
  await input.fill("前后");
  assert.equal(await page.locator(".composer-send-btn").count(), 1);
  await page.locator(".composer-frame").screenshot({ path: path.join(output, "voice-idle.png") });
  await input.evaluate(el => el.setSelectionRange(1, 1));
  await mic.click();
  const listening = page.locator('[data-voice-phase="listening"]');
  await listening.getByText("临时预览").waitFor();
  assert.equal(await input.inputValue(), "前后");
  assert.ok(await input.evaluate(el => el.readOnly));
  assert.ok(await listening.locator('[aria-hidden="true"] span').evaluateAll(bars => bars.some(bar => bar.clientHeight > 4)));
  await page.locator(".composer-frame").screenshot({ path: path.join(output, "voice-recording.png") });
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
  await page.evaluate(async () => (await import("/src/theme/themeBootstrap.ts")).bootstrapTheme());
  assert.ok(await page.evaluate(() => document.documentElement.classList.contains("dark")));
  await page.setViewportSize({ width: 430, height: 700 });
  assert.ok(await listening.evaluate(el => el.scrollWidth <= el.clientWidth));
  await page.locator(".composer-frame").screenshot({ path: path.join(output, "voice-dark-narrow.png") });
  await page.setViewportSize({ width: 1200, height: 700 });
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "no-preference" });
  await page.evaluate(async () => (await import("/src/theme/themeBootstrap.ts")).bootstrapTheme());
  await page.keyboard.press("Enter");
  await page.locator('[data-voice-phase="transcribing"]').waitFor();
  await page.keyboard.press("Enter");
  await page.evaluate(() => window.check.finishVoice("  你好  "));
  await mic.waitFor();
  assert.equal(await input.inputValue(), "前你好后");
  await page.waitForFunction(() => document.activeElement.selectionStart === 3);
  assert.deepEqual(await page.evaluate(() => window.check.sent), []);
  await mic.click();
  await listening.waitFor();
  await page.getByRole("button", { name: "取消语音输入" }).click();
  await mic.waitFor();
  await page.evaluate(() => window.check.finishVoice("丢弃"));
  await mic.click();
  await listening.waitFor();
  await page.keyboard.press("Escape");
  await mic.waitFor();
  await page.evaluate(() => window.check.finishVoice("丢弃"));
  await mic.click();
  await listening.waitFor();
  await page.getByRole("button", { name: "结束录音并转写" }).click();
  await page.locator('[data-voice-phase="transcribing"]').waitFor();
  await page.evaluate(() => window.check.setScope("b"));
  await mic.waitFor();
  await page.evaluate(() => window.check.finishVoice("旧会话"));
  assert.deepEqual(await page.evaluate(() => window.check.voiceStops), [[true,false],[true,true],[true,true],[true,false],[true,true]]);
  assert.equal(await input.inputValue(), "前你好后");
  await page.evaluate(() => Object.defineProperty(crypto, "randomUUID", { configurable: true, value: undefined }));
  await input.evaluate(el => el.setSelectionRange(1, 3));
  await mic.click();
  await listening.waitFor();
  assert.match(await page.evaluate(() => window.check.voiceId), /^[a-f0-9]{32}$/);
  await page.keyboard.press("Escape");
  await mic.waitFor();
  await page.evaluate(() => window.check.finishVoice("丢弃"));
  assert.deepEqual(await input.evaluate(el => [el.selectionStart, el.selectionEnd]), [1, 3]);
  await mic.click();
  await listening.waitFor();
  await page.keyboard.press("Enter");
  await page.evaluate(() => window.check.finishVoice("替换"));
  await mic.waitFor();
  assert.equal(await input.inputValue(), "前替换后");
  assert.deepEqual(await page.evaluate(() => window.check.sent), []);
  await page.evaluate(() => { delete crypto.randomUUID; });
  await input.fill("前你好后");
  await page.evaluate(() => { window.check.missing = true; });
  await mic.click();
  await page.waitForFunction(() => window.check.resources);
  assert.equal(await input.inputValue(), "前你好后");
  await input.press("End");
  await input.press("Shift+Enter");
  assert.equal(await input.inputValue(), "前你好后\n");
  await input.press("Enter");
  await page.waitForFunction(() => window.check.sent.length === 1);
  assert.deepEqual(await page.evaluate(() => window.check.sent), ["前你好后\n"]);
  console.log("PASS draft-only voice preview, caret, stop, cancel, stale transcript, missing resources and Enter");
}

async function checkChoiceHover(page, selected, other) {
  const background = row => row.evaluate(async button => {
    await Promise.all(button.getAnimations().map(animation => animation.finished));
    return getComputedStyle(button).backgroundColor;
  });
  await page.mouse.move(0, 0);
  const idle = await background(selected);
  await selected.hover();
  const hovered = await background(selected);
  assert.notEqual(hovered, idle, 'the saved choice still responds to hover');
  await other.hover();
  assert.equal(await background(other), hovered, 'all choices share the same hover feedback');
  assert.equal(await background(selected), idle);
  assert.equal(await selected.getAttribute('aria-pressed'), 'true');
  assert.equal(await other.getAttribute('aria-pressed'), 'false');
  assert.ok(await selected.locator('.lucide-check').isVisible(), 'hover never moves the checkmark');
  assert.ok(!await other.locator('.lucide-check').isVisible());
  await page.mouse.move(0, 0);
  assert.equal(await background(other), idle, 'the hover tint clears on leave');
}

(async () => {
  const base = process.env.COMPOSER_UI_TEST_URL || "http://localhost:1420";
  const output = path.resolve(process.env.DEEPAGENT_TEST_OUTPUT || "../../target/composer-primary");
  fs.mkdirSync(output, { recursive: true });
  const main = await (await fetch(`${base}/src/main.tsx`)).text();
  const react = /from "([^"]+\/react\.js[^\"]*)"/.exec(main)?.[1];
  const reactDom = /from "([^"]+\/react-dom_client\.js[^\"]*)"/.exec(main)?.[1];
  assert.ok(react && reactDom, "use the running Vite server's own React modules");
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  const page = await browser.newPage({ viewport: { width: 1200, height: 700 } });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  try {
    await page.route("**/src/hooks/useComposerModelSettings.ts*", route => route.fulfill({ contentType: "text/javascript", body: `
      import React from ${JSON.stringify(react)};
      export function useComposerModelSettings(){
        const [label,setLabel]=React.useState('gpt-6.2-astra');
        window.check.setModelLabel=setLabel;
        const model={id:'fixture',label,modelName:'raw-alpha',providerId:'one',providerLabel:'Alpha',contextWindow:128000,thinkingLevels:['off','high'],thinkingDisable:true};
        const options=[model,{...model,id:'second',providerId:'two',providerLabel:'Beta',modelName:'raw-beta',contextWindow:1000000},
          ...Array.from({length:8},(_,index)=>({...model,id:'model-'+index,label:'Vision '+index,modelName:'vision-'+index,providerId:'two',providerLabel:'Beta'}))];
        return {modelOptions:options,activeModelOptions:options,selectedModel:'fixture',selectedThinking:'high',switching:false,
          chooseModel(id){window.check.chosen=id},chooseThinking(level){window.check.effort=level}};
      }
    ` }));
    await page.route("**/src/components/composerPreferences.ts*", route => route.fulfill({ contentType: "text/javascript", body: `
      export const loadComposerPreferences=async()=>{};
      export const useComposerPreferences=()=>({ready:true,preferences:{long_text_protection:false,follow_up_behavior:'queue'}});
    ` }));
    await page.route("**/__composer-primary", route => route.fulfill({ contentType: "text/html", body: `
      <html><meta charset="utf-8"><body><div id="root" style="padding:300px 50px 50px"></div><script type="module">
      import RefreshRuntime from '/@react-refresh';
      RefreshRuntime.injectIntoGlobalHook(window);
      window.$RefreshReg$=()=>{}; window.$RefreshSig$=()=>type=>type;
      window.__vite_plugin_react_preamble_installed__=true;
      </script><script type="module">
      import React from ${JSON.stringify(react)};
      import ReactDOM from ${JSON.stringify(reactDom)};
      import { Composer } from '/src/components/Composer.tsx';
      import '/src/i18n.ts'; import '/src/icons.ts'; import '/src/styles.css';
      import { bootstrapTheme } from '/src/theme/themeBootstrap.ts';
      bootstrapTheme();
      window.check={queued:[],stopped:0,sent:[]};
      function Harness(){const [value,setValue]=React.useState('');const [busy,setBusy]=React.useState(true);
        const [controls,setControls]=React.useState('model-only');window.check.setControls=setControls;
        const [scope,setScope]=React.useState('a');window.check.setScope=setScope;
        return React.createElement(Composer,{value,onChange:setValue,busy,submissionScope:scope,onStop(){window.check.stopped++;setBusy(false)},
          onFollowUp:async(behavior,attachments,skills,mentions,text)=>{window.check.queued.push({behavior,text});return true},
          onSubmit(a,s,m,text){window.check.sent.push(text);setValue('')},controls});}
      ReactDOM.createRoot(document.getElementById('root')).render(React.createElement(Harness));
      </script></body></html>
    ` }));
    await page.addInitScript(() => localStorage.setItem("i18nextLng", "zh"));
    await page.goto(`${base}/__composer-primary`);
    const input = page.locator(".composer-textarea");
    const action = page.locator(".composer-send-btn");
    await input.waitFor();
    assert.equal(await action.count(), 1);
    await page.getByRole("button", { name: "停止", exact: true }).waitFor();
    await input.fill("补充下一条任务");
    await page.getByRole("button", { name: "发送", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "停止", exact: true }).count(), 0);
    await page.screenshot({ path: path.join(output, "running-with-draft.png") });
    await action.click();
    await page.waitForFunction(() => window.check.queued.length === 1);
    assert.deepEqual(await page.evaluate(() => window.check.queued), [{ behavior: "queue", text: "补充下一条任务" }]);
    assert.equal(await input.inputValue(), "");
    await page.getByRole("button", { name: "停止", exact: true }).waitFor();
    await action.click();
    await page.getByRole("button", { name: "发送", exact: true, disabled: true }).waitFor();
    assert.equal(await page.evaluate(() => window.check.stopped), 1);
    // Exercise the real permission selector with synthetic IPC only. No user
    // database, model, sandbox setting or production privilege is changed.
    await page.evaluate(() => {
      window.check.preset = 'full_access';
      window.check.presetWrites = [];
      const ready = new Promise(resolve => { window.check.resolvePreset = resolve; });
      window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
        if (command === 'get_active_permission_preset') {
          window.check.readStarted = true;
          await ready;
          return window.check.preset;
        }
        if (command === 'set_active_permission_preset') {
          window.check.presetWrites.push(args.preset);
          if (window.check.failSave) {
            return new Promise((_, reject) => {
              window.check.rejectSave = () => reject(new Error('fixture: save failed'));
            });
          }
          window.check.preset = args.preset;
          return;
        }
        if (command === 'get_permission_preset_visibility') return { default_enabled:true, auto_review_enabled:true, full_access_enabled:true };
        return [];
      }};
      window.check.setControls('full');
    });
    const choices = [['default','请求批准'], ['auto_review','替我审批'], ['full_access','完全访问权限']];
    await page.waitForFunction(() => window.check.readStarted);
    for (const [, label] of choices) assert.equal(await page.getByRole('button', { name:label, exact:true }).count(), 0);
    const full = page.getByRole('button', { name:'完全访问权限', exact:true });
    await page.evaluate(() => window.check.resolvePreset());
    await full.waitFor();
    await checkVoice(page, input, output);
    const fullColor = await full.evaluate(button => getComputedStyle(button).color);
    const warningColor = await full.locator('svg').first().evaluate(el => getComputedStyle(el).color);
    assert.notEqual(fullColor, warningColor, 'only the warning glyph should use an accent');
    const fullBackground = await full.evaluate(button => getComputedStyle(button).backgroundColor);
    for (const [preset, label] of choices) {
      await page.mouse.move(0, 0);
      await page.evaluate(preset => {
        window.check.preset = preset;
        window.dispatchEvent(new CustomEvent('deepagent:settings-changed', { detail:{reason:'sandbox'} }));
        if (preset === 'full_access') {
          requestAnimationFrame(function sample() {
            const button = [...document.querySelectorAll('.morph-menu-compact button')]
              .find(el => el.textContent === '完全访问权限');
            if (!button) return requestAnimationFrame(sample);
            const css = getComputedStyle(button);
            window.check.firstFrame = [css.color, getComputedStyle(button.querySelector('svg')).color, css.backgroundColor];
          });
        }
      }, preset);
      const trigger = page.getByRole('button', { name:label, exact:true });
      await trigger.waitFor();
      if (preset === 'full_access') {
        await page.waitForFunction(() => window.check.firstFrame);
        assert.deepEqual(await page.evaluate(() => window.check.firstFrame), [fullColor, warningColor, fullBackground]);
      }
      await trigger.click();
      for (const [, option] of choices) await page.getByText(option, { exact:true }).last().waitFor();
      const rows = page.locator('[data-approval-options] > button');
      await page.waitForFunction(() => document.querySelector('[data-approval-options]')
        ?.closest('[data-morph-panel]')?.matches('[data-state="open"]:not([data-liquid-motion])'));
      const rects = await rows.evaluateAll(elements => elements.map(node => {
        const rect = node.getBoundingClientRect(), icon = node.querySelector('svg').getBoundingClientRect();
        return { top: rect.top, bottom: rect.bottom, height: rect.height, width: icon.width };
      }));
      assert.equal(rects.length, 3);
      assert.ok(rects.every((r, i) => Math.abs(r.height - rects[0].height) < 1 && Math.abs(r.width - 16) < 1 &&
        (i === 0 || Math.abs(r.top - rects[i-1].bottom - 4) < 1)), 'same height with a gap, even when a description wraps');
      const active = rows.filter({ has:page.getByText(label, { exact:true }) });
      const other = page.locator('[data-approval-options] button[aria-pressed=false]').first();
      await checkChoiceHover(page, active, other);
      assert.equal(await page.getByText('自定义权限', { exact:true }).count(), 0);
      await page.keyboard.press('Escape');
      await page.locator('[data-approval-options]').waitFor({state:'detached'});
      await trigger.waitFor();
    }
    await page.locator('[data-morph-panel]').waitFor({state:'detached'});
    await page.mouse.move(0, 0);
    await full.evaluate(button => Promise.all(button.getAnimations().map(animation => animation.finished)));
    await page.screenshot({ path:path.join(output,'three-permission-modes.png') });
    await full.hover();
    await full.evaluate(button => Promise.all(button.getAnimations().map(animation => animation.finished)));
    assert.notEqual(await full.evaluate(button => getComputedStyle(button).backgroundColor), fullBackground);
    assert.equal(await full.evaluate(button => getComputedStyle(button).color), fullColor);
    await page.mouse.move(0, 0);
    await full.focus();
    await page.keyboard.press('Enter');
    await page.locator('[data-morph-panel]:focus').waitFor({timeout:3000});
    await page.keyboard.press('Escape');
    await page.locator('.morph-menu-compact button:focus').waitFor({timeout:3000});
    await page.evaluate(() => { window.check.failSave = true; });
    await full.click();
    await page.getByText('请求批准', { exact:true }).click();
    const ask = page.getByRole('button', { name:'请求批准', exact:true });
    await page.waitForFunction(() => !!window.check.rejectSave);
    assert.equal(await full.getAttribute('aria-disabled'), 'true', 'the prior preset remains displayed while saving');
    await page.evaluate(() => window.check.rejectSave());
    await page.waitForFunction(() => !document.querySelector('[data-approval-trigger][aria-disabled=true]'));
    assert.equal(await page.evaluate(() => window.check.preset), 'full_access');
    await page.evaluate(() => { window.check.failSave = false; });
    await full.click();
    await page.getByText('请求批准', { exact:true }).click();
    await ask.waitFor();
    assert.equal(await page.evaluate(() => window.check.preset), 'default');
    await ask.press('Enter');
    const permissionPanel = page.locator('[data-morph-panel][data-state=open]');
    await permissionPanel.waitFor();
    for (const [key, item] of [['ArrowDown','default'], ['ArrowUp','full'], ['Home','default'], ['End','full']]) {
      await page.keyboard.press(key);
      assert.equal(await permissionPanel.locator(':focus').getAttribute('data-menu-item', {timeout:1000}), item);
    }
    await page.keyboard.press('Tab');
    await permissionPanel.waitFor({state:'hidden', timeout:1500});
    assert.equal(await page.evaluate(() => window.check.preset), 'default');
    assert.ok(await page.locator('[data-context-trigger]:focus').count(), 'Tab leaves focus on the next control');
    const permissionDialog = page.getByRole('alertdialog', {name: '开启完全访问权限？'});
    const confirmFull = permissionDialog.locator('[data-confirm-full-access]');
    const cancelFull = permissionDialog.getByRole('button', {name:'取消'});
    const openConfirm = async () => {
      await ask.click();
      await page.locator('[data-approval-options] [data-menu-item=full]').click();
      await confirmFull.waitFor();
      await page.locator('[data-morph-panel]').waitFor({state:'detached'});
      assert.equal(await permissionDialog.getAttribute('aria-modal'), 'true');
      assert.ok(await permissionDialog.evaluate(el => {
        const rect = el.getBoundingClientRect();
        const [cancel, confirm] = el.querySelectorAll('button');
        return Math.abs(rect.x + rect.width / 2 - innerWidth / 2) < 1 &&
          Math.abs(rect.y + rect.height / 2 - innerHeight / 2) < 1 && cancel.offsetHeight === confirm.offsetHeight;
      }));
      assert.ok(await cancelFull.evaluate(el => el === document.activeElement));
      assert.equal(await page.evaluate(() => window.check.preset), 'default', 'no access before confirmation');
    };
    await openConfirm();
    await page.keyboard.press('Shift+Tab');
    assert.ok(await confirmFull.evaluate(el => el === document.activeElement));
    await page.keyboard.press('Escape');
    await page.locator('[data-approval-trigger]:focus').waitFor();
    await openConfirm();
    await cancelFull.click();
    assert.equal(await page.evaluate(() => window.check.presetWrites.includes('full_access')), false);
    await openConfirm();
    await page.evaluate(() => { window.check.failSave = true; });
    await confirmFull.click();
    assert.ok(await confirmFull.isDisabled());
    assert.ok(await permissionDialog.evaluate(el => el.contains(document.activeElement)));
    await page.evaluate(() => window.check.rejectSave());
    await permissionDialog.getByRole('alert').waitFor();
    assert.ok(await cancelFull.evaluate(el => el === document.activeElement));
    assert.equal(await page.evaluate(() => window.check.preset), 'default');
    await page.evaluate(() => { window.check.failSave = false; });
    await confirmFull.click();
    await full.waitFor();
    await permissionDialog.waitFor({state:'detached'});
    await page.locator('[data-morph-panel]').waitFor({state:'detached'});
    assert.equal(await page.evaluate(() => window.check.preset), 'full_access');
    assert.deepEqual(await page.evaluate(() => window.check.presetWrites),
      ['default', 'default', 'full_access', 'full_access'], 'one IPC call per deliberate confirmation, including retries');
    const results = [];
    for (const [controls, size] of [['full', 1100], ['remote', 540], ['remote', 280]]) {
      await page.evaluate(([mode, size]) => {
        document.getElementById('root').style.width = (size + 100) + 'px';
        window.check.setControls(mode);
      }, [controls, size]);
      const shell = page.locator('.morph-menu-shell').filter({ has:page.locator('[data-model-label]') });
      const button = shell.locator('.morph-menu-compact button');
      await button.waitFor();
      if (controls === 'full') {
        const toolbar = await button.evaluate(model => {
          const row = model.closest('.composer-toolbar');
          return ['[data-composer-tools-trigger]', '[data-approval-trigger]', '[data-context-trigger]',
            'button:has(> [data-model-label])', '.composer-send-btn'].map(selector => {
            const control = row.querySelector(selector);
            const {top, height} = control.getBoundingClientRect();
            const icon = control.querySelector('svg,img').getBoundingClientRect();
            return {top, height, width:icon.width, iconHeight:icon.height, offset:icon.top - top};
          });
        });
        for (const item of toolbar) {
          assert.equal(item.height, 32);
          assert.ok(Math.abs(item.top - toolbar[0].top) < 0.1);
          assert.deepEqual([item.width,item.iconHeight], [16,16]);
          assert.ok(Math.abs(item.offset - 8) < 0.1);
        }
      }
      for (const name of ['claude-haiku-4-5-20251001', 'provider/' + 'very-long-model-'.repeat(5), 'gpt-6.2-astra']) {
        await page.evaluate(label => window.check.setModelLabel(label), name);
        await button.locator('[data-model-label]').filter({hasText:name}).waitFor();
        const spacing = await button.evaluate(pill => {
          const tools = pill.closest('.composer-model-tools');
          const send = tools.querySelector('.composer-send-btn').getBoundingClientRect();
          const rect = pill.getBoundingClientRect();
          return {gap:send.left-rect.right, expected:parseFloat(getComputedStyle(tools).columnGap),
            pill:rect.width, shell:pill.closest('.morph-menu-shell').getBoundingClientRect().width};
        });
        console.log(controls, size, name.length, spacing);
        if (name.startsWith('claude')) await page.locator('.composer-toolbar').screenshot({path:path.join(output,controls+'-'+size+'-long-model.png')});
        assert.ok(Math.abs(spacing.gap-spacing.expected)<0.5 && spacing.pill>0 && spacing.pill<=(controls === "full" ? 218 : 210),JSON.stringify(spacing));
      }
      const width = await button.evaluate(b => b.querySelector('[data-model-label]').clientWidth);
      await button.click();
      const panel = shell.locator('[data-morph-panel]');
      await panel.waitFor();
      if (controls === 'full') {
        const picker = panel.locator('[data-model-picker]');
        const search = picker.getByRole('textbox', {name:'搜索模型或供应商'});
        const effort = panel.locator('[data-model-effort]');
        await search.waitFor();
        await effort.getByRole('slider').waitFor();
        await search.fill('no-match');
        // Reopen before the fading panel unmounts, with the same state as a fresh open.
        await page.keyboard.press('Escape');
        await page.keyboard.press('Enter');
        await picker.locator('input:focus').waitFor({timeout:1500});
        assert.equal(await search.inputValue(), '');
        assert.equal(await page.locator('[data-model-more], [data-model-submenu]').count(), 0);
        const selected = picker.locator('[data-menu-item="fixture"]');
        const other = picker.locator('[data-menu-item="second"]');
        await checkChoiceHover(page, selected, other);
        await other.hover();
        await search.press('ArrowDown');
        await picker.locator('[data-cursor="true"][aria-pressed="true"]').waitFor();
        const colors = await picker.locator('[data-menu-item]').evaluateAll(async rows => {
          await Promise.all(rows.flatMap(row => row.getAnimations().map(a => a.finished)));
          return rows.map(row => getComputedStyle(row).backgroundColor);
        });
        assert.notEqual(colors[0], colors[1], 'keyboard navigation takes over the hover tint');
        assert.equal(colors[1], colors[2], 'the stationary pointer does not light a second row');
        await other.hover({ position: { x: 15, y: 15 } });
        await picker.locator('[data-cursor="false"][aria-pressed="true"]').waitFor();
        assert.equal(await page.evaluate(()=>window.check.chosen), undefined);
        await page.screenshot({path:path.join(output,'model-picker.png')});
        const headers=picker.locator('[data-model-provider]');
        assert.deepEqual(await headers.allTextContents(), ['Alpha','Beta']);
        assert.equal(await picker.getByRole('group',{name:'Beta'}).locator('[data-menu-item]').count(),9);
        assert.equal(await selected.locator('svg.lucide-brain').count(),0);
        assert.equal((await selected.innerText()).trim(),await other.innerText(),'same model names use separate provider headers');
        assert.equal((await selected.boundingBox()).height,36);
        assert.equal(await picker.locator('[data-menu-item]').count(),10);
        await search.fill('RAW-BETA');
        assert.equal(await picker.locator('[data-menu-item="second"]').count(),1);
        await search.fill('');
        assert.equal(await picker.locator('[data-menu-item]').count(),10);
        await search.fill('no-match');
        await picker.getByRole('status').waitFor();
        assert.equal(await headers.count(),0);
        await search.fill('Beta');
        assert.deepEqual(await headers.allTextContents(),['Beta']);
        assert.equal(await picker.locator('[data-menu-item]').count(),9);
        await search.press('ArrowDown');
        await search.press('Enter');
        assert.equal(await page.evaluate(()=>window.check.chosen),'second');
        assert.ok(await panel.isVisible(), 'changing model leaves effort within reach');
        const slider=effort.getByRole('slider');
        await slider.waitFor();
        const rail=await effort.locator('.reasoning-effort-input').boundingBox();
        const track=await effort.locator('.reasoning-effort-track').boundingBox();
        const knob=await effort.locator('.reasoning-effort-thumb').boundingBox();
        assert.equal(track.height,24);
        assert.equal(knob.width,20);
        assert.equal(knob.height,20);
        assert.ok(Math.abs(knob.y-track.y-2)<0.1);
        assert.ok(Math.abs(track.x+track.width-knob.x-knob.width-2)<0.1,'highest stop has the same inset as the top edge');
        assert.ok(Math.abs(rail.width+track.height-track.width)<0.1,'slider travel ends at the centre of each cap');
        await page.evaluate(()=>{window.check.effort=null;});
        await page.mouse.move(rail.x+rail.width-15,rail.y+rail.height/2);
        await page.mouse.down();
        await page.mouse.move(rail.x+rail.width*.62,rail.y+rail.height/2,{steps:8});
        assert.equal(await page.evaluate(()=>window.check.effort),null,'drag only previews the level');
        await page.mouse.up();
        assert.equal(await page.evaluate(()=>window.check.effort),'off');
        await page.waitForFunction(()=>document.querySelector('.reasoning-effort')?.style.getPropertyValue('--effort-ratio')==='0.5');
        await effort.locator('button[aria-pressed]').first().click();
        assert.equal(await page.evaluate(()=>window.check.effort),'auto');
        assert.ok(await slider.isVisible(),'leave the slider open for further adjustments');
        await page.keyboard.press('Escape');
        await panel.waitFor({state:'detached'});
        assert.equal(await button.evaluate(b => b === document.activeElement), true);
        await button.click();
        await search.waitFor();
      } else {
        await panel.locator('[data-model-picker]').waitFor();
        assert.equal(await page.locator('[data-composer-tools-trigger], [data-model-more], [data-model-effort]').count(), 0,
          'remote controls keep the direct model list');
      }
      await shell.evaluate(el => {
        const face = el.querySelector('.morph-menu-compact');
        const label = face.querySelector('[data-model-label]');
        window.check.frames = [];
        document.addEventListener('mousedown', () => {
          requestAnimationFrame(function sample() {
            if (Number(getComputedStyle(face).opacity) > 0) window.check.frames.push(label.clientWidth);
            if (el.querySelector('[data-morph-panel]')) requestAnimationFrame(sample);
          });
        }, {once:true});
      });
      await page.mouse.click(10, 10);
      await shell.locator('[data-morph-panel]').waitFor({state:'detached'});
      await page.locator('.composer-toolbar').screenshot({path:path.join(output,controls+'-'+size+'-model-closed.png')});
      const frames = await page.evaluate(() => window.check.frames);
      results.push({controls, size, width, min:Math.min(...frames), frames:frames.length});
    }
    console.log(results);
    for (const row of results) assert(row.frames > 1 && row.width > 0 && row.min >= row.width, JSON.stringify(row));
    assert.deepEqual(errors, []);
    console.log("PASS primary action, permission confirmation, model and reasoning submenus, remote model list");
  } catch (error) {
    console.error(errors);
    await page.screenshot({ path: path.join(output, "failure.png") });
    throw error;
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
