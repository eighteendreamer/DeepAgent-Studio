// Render the production Composer with a held run; never invoke a model or user DB.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || "playwright");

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
        const model={id:'fixture',label,modelName:'raw-alpha',providerId:'one',providerLabel:'Alpha',contextWindow:128000,thinkingLevels:['off','high']};
        const options=[model,{...model,id:'second',providerId:'two',providerLabel:'Beta',modelName:'raw-beta',contextWindow:1000000},
          ...Array.from({length:8},(_,index)=>({...model,id:'model-'+index,label:'Vision '+index,modelName:'vision-'+index,providerId:'two',providerLabel:'Beta'}))];
        return {modelOptions:options,activeModelOptions:options,selectedModel:'fixture',selectedThinking:'high',switching:false,chooseModel(id){window.check.chosen=id},chooseThinking(){}};
      }
    ` }));
    await page.route("**/src/components/composerPreferences.ts*", route => route.fulfill({ contentType: "text/javascript", body: `
      export const loadComposerPreferences=async()=>{};
      export const useComposerPreferences=()=>({ready:true,preferences:{long_text_protection:false,follow_up_behavior:'queue'}});
    ` }));
    await page.route("**/__composer-primary", route => route.fulfill({ contentType: "text/html", body: `
      <html><body><div id="root" style="padding:300px 50px 50px"></div><script type="module">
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
      window.check={queued:[],stopped:0};
      function Harness(){const [value,setValue]=React.useState('');const [busy,setBusy]=React.useState(true);
        const [controls,setControls]=React.useState('model-only');window.check.setControls=setControls;
        return React.createElement(Composer,{value,onChange:setValue,busy,onStop(){window.check.stopped++;setBusy(false)},
          onFollowUp:async(behavior,attachments,skills,mentions,text)=>{window.check.queued.push({behavior,text});return true},
          onSubmit(){},controls});}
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
      const ready = new Promise(resolve => { window.check.resolvePreset = resolve; });
      window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
        if (command === 'get_active_permission_preset') {
          window.check.readStarted = true;
          await ready;
          return window.check.preset;
        }
        if (command === 'set_active_permission_preset') {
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
    const fullColor = await full.evaluate(button => getComputedStyle(button).color);
    assert.equal(fullColor, 'rgb(226, 85, 7)');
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
        assert.deepEqual(await page.evaluate(() => window.check.firstFrame), [fullColor, fullColor, fullBackground]);
      }
      await trigger.click();
      for (const [, option] of choices) await page.getByText(option, { exact:true }).last().waitFor();
      assert.equal(await page.getByText('自定义权限', { exact:true }).count(), 0);
      await page.keyboard.press('Escape');
      await trigger.waitFor();
    }
    await page.locator('[data-morph-panel]').waitFor({state:'detached'});
    await page.mouse.move(0, 0);
    await full.evaluate(button => Promise.all(button.getAnimations().map(animation => animation.finished)));
    await page.screenshot({ path:path.join(output,'three-permission-modes.png') });
    await full.hover();
    const waitForBackground = bg => page.waitForFunction(expected => {
      const button = document.querySelector('.morph-menu-compact button:hover');
      return button && getComputedStyle(button).backgroundColor === expected;
    }, bg, {timeout:3000});
    await waitForBackground('rgba(226, 85, 7, 0.18)');
    await page.mouse.down();
    await waitForBackground('rgba(226, 85, 7, 0.22)');
    await page.mouse.move(0, 0);
    await page.mouse.up();
    await full.focus();
    await page.keyboard.press('Enter');
    await page.locator('[data-morph-panel]:focus').waitFor({timeout:3000});
    await page.keyboard.press('Escape');
    await page.locator('.morph-menu-compact button:focus').waitFor({timeout:3000});
    await page.evaluate(() => { window.check.failSave = true; });
    await full.click();
    await page.getByText('请求批准', { exact:true }).click();
    const ask = page.getByRole('button', { name:'请求批准', exact:true });
    await ask.waitFor();
    await page.evaluate(() => window.check.rejectSave());
    await full.waitFor();
    assert.equal(await page.evaluate(() => window.check.preset), 'full_access');
    await page.evaluate(() => { window.check.failSave = false; });
    await full.click();
    await page.getByText('请求批准', { exact:true }).click();
    await ask.waitFor();
    assert.equal(await page.evaluate(() => window.check.preset), 'default');
    await ask.click();
    await page.getByText('完全访问权限', { exact:true }).click();
    await full.waitFor();
    await page.locator('[data-morph-panel]').waitFor({state:'detached'});
    assert.equal(await page.evaluate(() => window.check.preset), 'full_access');
    const results = [];
    for (const [controls, size] of [['full', 1100], ['remote', 540], ['remote', 280]]) {
      await page.evaluate(([mode, size]) => {
        document.getElementById('root').style.width = (size + 100) + 'px';
        window.check.setControls(mode);
      }, [controls, size]);
      const shell = page.locator('.composer-model-tools .morph-menu-shell').last();
      const button = shell.locator('.morph-menu-compact button');
      await button.waitFor();
      for (const name of ['claude-haiku-4-5-20251001', 'provider/' + 'very-long-model-'.repeat(5), 'gpt-6.2-astra']) {
        await page.evaluate(label => window.check.setModelLabel(label), name);
        await button.locator('span[title]').filter({hasText:name}).waitFor();
        const spacing = await button.evaluate(pill => {
          const tools = pill.closest('.composer-model-tools');
          const send = tools.querySelector('.composer-send-btn').getBoundingClientRect();
          const rect = pill.getBoundingClientRect();
          return {gap:send.left-rect.right, expected:parseFloat(getComputedStyle(tools).columnGap),
            pill:rect.width, shell:pill.closest('.morph-menu-shell').getBoundingClientRect().width};
        });
        console.log(controls, size, name.length, spacing);
        if (name.startsWith('claude')) await page.locator('.composer-toolbar').screenshot({path:path.join(output,controls+'-'+size+'-long-model.png')});
        assert.ok(Math.abs(spacing.gap-spacing.expected)<0.5 && spacing.pill>0 && spacing.pill<=210,JSON.stringify(spacing));
      }
      const width = await button.evaluate(b => b.querySelector('span[title]').clientWidth);
      await button.click();
      await shell.locator('[data-morph-panel]').waitFor();
      await page.waitForTimeout(950);
      if (controls === 'full') {
        await shell.locator('[data-morph-panel] button[aria-label="选择模型"]').click();
        const picker=shell.locator('[data-model-picker]');
        const search=picker.getByRole('textbox',{name:'搜索模型或供应商'});
        await search.waitFor();
        await page.waitForTimeout(700);
        await shell.locator('[data-morph-panel]').screenshot({path:path.join(output,'model-picker.png')});
        const filters=picker.getByRole('group',{name:'模型供应商'});
        const beta=picker.locator('button[aria-expanded]').filter({hasText:'Beta'});
        assert.equal(await picker.locator('[data-menu-item]').count(),10);
        await beta.click();
        assert.equal(await picker.locator('[data-menu-item]').count(),1);
        await search.fill('RAW-BETA');
        assert.equal(await picker.locator('[data-menu-item="second"]').count(),1);
        await search.fill('');
        assert.equal(await picker.locator('[data-menu-item]').count(),1);
        await filters.getByRole('button',{name:/Beta/}).click();
        assert.equal(await picker.locator('[data-menu-item]').count(),9);
        await search.fill('raw-alpha');
        await picker.getByRole('status').waitFor();
        assert.equal(await filters.getByRole('button',{name:/Beta/}).getAttribute('aria-pressed'),'true');
        await search.fill('Beta');
        await search.press('ArrowDown');
        await search.press('Enter');
        assert.equal(await page.evaluate(()=>window.check.chosen),'second');
        await shell.locator('[data-morph-panel]').waitFor({state:'detached'});
        await button.click();
        await shell.locator('[data-morph-panel] button[aria-label="选择模型"]').click();
        await search.waitFor();
        await page.waitForTimeout(750);
      }
      await shell.evaluate(el => {
        const face = el.querySelector('.morph-menu-compact');
        const label = face.querySelector('span[title]');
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
    console.log("PASS single button and exactly three permission modes with backend refresh");
  } catch (error) {
    console.error(errors);
    await page.screenshot({ path: path.join(output, "failure.png") });
    throw error;
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
