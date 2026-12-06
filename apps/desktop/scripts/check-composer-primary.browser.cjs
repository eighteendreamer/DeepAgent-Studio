// Render the production Composer with a held run; never invoke a model or user DB.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright");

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
      const model = {id:'fixture',label:'Fixture',thinkingLevels:['off','high']};
      export function useComposerModelSettings(){return {modelOptions:[model],activeModelOptions:[model],selectedModel:'fixture',selectedThinking:'high',switching:false,chooseModel(){},chooseThinking(){}};}
    ` }));
    await page.route("**/src/components/composerPreferences.ts*", route => route.fulfill({ contentType: "text/javascript", body: `
      export const loadComposerPreferences=async()=>{};
      export const useComposerPreferences=()=>({ready:true,preferences:{long_text_protection:false,follow_up_behavior:'queue'}});
    ` }));
    await page.route("**/__composer-primary", route => route.fulfill({ contentType: "text/html", body: `
      <html><body style="padding:300px 50px 50px"><div id="root"></div><script type="module">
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
      window.check.preset = 'default';
      window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
        if (command === 'get_active_permission_preset') return window.check.preset;
        if (command === 'set_active_permission_preset') { window.check.preset = args.preset; return; }
        if (command === 'get_permission_preset_visibility') return { default_enabled:true, auto_review_enabled:true, full_access_enabled:true };
        return [];
      }};
      window.check.setControls('full');
    });
    const choices = [['default','请求批准'], ['auto_review','替我审批'], ['full_access','完全访问权限']];
    for (const [preset, label] of choices) {
      await page.evaluate(preset => {
        window.check.preset = preset;
        window.dispatchEvent(new CustomEvent('deepagent:settings-changed', { detail:{reason:'sandbox'} }));
      }, preset);
      const trigger = page.getByRole('button', { name:label, exact:true });
      await trigger.waitFor();
      await trigger.click();
      for (const [, option] of choices) await page.getByText(option, { exact:true }).last().waitFor();
      assert.equal(await page.getByText('自定义权限', { exact:true }).count(), 0);
      await page.keyboard.press('Escape');
      await trigger.waitFor();
    }
    await page.screenshot({ path:path.join(output,'three-permission-modes.png') });
    assert.deepEqual(errors, []);
    console.log("PASS single button and exactly three permission modes with backend refresh");
  } catch (error) {
    console.error(errors);
    await page.screenshot({ path: path.join(output, "failure.png") });
    throw error;
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
