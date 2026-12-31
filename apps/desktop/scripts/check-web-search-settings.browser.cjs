// Scripted DOM/pointer acceptance with the production settings UI and API bridge.
// Only the native IPC transport is replaced; no user settings or credentials are read.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const ts = require("typescript");
const { chromium } = require(process.env.WEB_SEARCH_TEST_PLAYWRIGHT || "playwright");

const root = path.resolve(__dirname, "..");
const output = path.join(root, "target/web-search-settings");
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, "index.html"), '<!doctype html><html lang="zh"><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./main.tsx"></script></body></html>');
fs.writeFileSync(path.join(output, "main.tsx"), `
import React from 'react';
import {createRoot} from 'react-dom/client';
import '../../src/i18n'; import '../../src/icons'; import '../../src/styles.css';
import {ConfigSettings} from '../../src/components/settings/ConfigSettings';
import {SurfaceVisibility} from '../../src/components/ui/SurfaceVisibility';
import '../../src/components/settings/SettingsSurface.css';
import {bootstrapTheme} from '../../src/theme/themeBootstrap';
localStorage.setItem('i18nextLng', 'zh');
bootstrapTheme();
const initial = {
  schema_version:2, strategy:'fallback', ranking:{method:'system',profile:'balanced'},
  engines:[{id:'deepseek',enabled:true,base_url:null},{id:'anysearch',enabled:false,base_url:'https://api.anysearch.com'},
    {id:'searxng',enabled:true,base_url:null},{id:'duckduckgo',enabled:true,base_url:null}]
};
const fixture = window.__searchFixture = {
  settings:JSON.parse(localStorage.getItem('search-fixture') || 'null') || initial,
  writes:[], tests:[], keyWrites:0, hasKey:localStorage.getItem('search-fixture-key')==='true', failNextSave:false, failNextTest:false,
  lastTests:JSON.parse(localStorage.getItem('search-fixture-tests') || '{}'),
  async invoke(command,args) {
    if(command === 'get_web_search_settings') return this.view();
    if(command === 'get_anysearch_api_key') return {has_user_key:this.hasKey};
    if(command === 'set_anysearch_api_key') {this.keyWrites++; this.hasKey=true; localStorage.setItem('search-fixture-key','true'); delete this.lastTests.anysearch; this.saveTests(); return;}
    if(command === 'clear_anysearch_api_key') {this.hasKey=false; localStorage.removeItem('search-fixture-key'); delete this.lastTests.anysearch; this.saveTests(); return;}
    if(command === 'set_web_search_settings') {
      if(Object.keys(args.settings).sort().join(',') !== 'engines,ranking,schema_version,strategy')
        throw new Error('unknown field engine_statuses in SearchSettings');
      if(this.failNextSave) {this.failNextSave=false; throw new Error('synthetic database write rejected');}
      this.settings=structuredClone(args.settings);this.writes.push(this.settings);
      localStorage.setItem('search-fixture',JSON.stringify(this.settings)); return this.view();
    }
    if(command === 'test_web_search_engine') {
      this.tests.push(args.engine);
      this.lastTests[args.engine]={ok:!this.failNextTest,tested_at_ms:Date.now(),base_url:this.settings.engines.find(engine=>engine.id===args.engine).base_url};
      this.saveTests();
      return {engine:args.engine,run_id:'fixture-run',session_id:'fixture-session',
        ok:!this.failNextTest,error:this.failNextTest?'synthetic engine unavailable':null,count:this.failNextTest?null:2};
    }
    const reads = {
      workspace_tools_status:{enabled:true,tools:[],companions:{}},
      get_settings:{sandbox_mode:'workspace_write'}, harness_active_models:[],
      get_tool_search_mode:'disabled',get_tool_search_threshold:8000,
      get_skill_catalog_enabled:true,
      get_skill_catalog_char_budget:8000,get_skill_install_ai_review_enabled:false,get_skill_install_ai_review_model:null,
    };
    if(Object.hasOwn(reads,command)) return reads[command];
    throw new Error('unexpected fixture command: '+command);
  },
  saveTests() {localStorage.setItem('search-fixture-tests',JSON.stringify(this.lastTests));},
  view() {return {...structuredClone(this.settings),engine_statuses:this.settings.engines.map(engine=>({
    id:engine.id,state:!engine.enabled?'disabled':(engine.id==='searxng'&&!engine.base_url)||(engine.id==='anysearch'&&!this.hasKey)?'needs_configuration':'ready',
    last_test:this.lastTests[engine.id]?.base_url===engine.base_url?this.lastTests[engine.id]:null
  }))};}
};
const root = createRoot(document.getElementById('root'));
// SettingsView retains visited categories under hidden sections.
fixture.show = visible => root.render(
  <main className="h-screen overflow-y-auto bg-elevated-bg p-8">
    <section className="settings-section" hidden={!visible}>
      <SurfaceVisibility.Provider value={visible}><ConfigSettings/></SurfaceVisibility.Provider>
    </section>
  </main>
);
fixture.show(true);
`);

// The flash only lasts a few frames, so a screenshot after settling misses it.
async function checkSwitchBlur(first, second) {
  const restingOutline = await first.evaluate(el => getComputedStyle(el).outline);
  await first.click();
  await first.evaluate(el => Promise.all(el.getAnimations({ subtree: true }).map(animation => animation.finished)));
  const frames = await first.evaluateHandle(el => {
    const outlines = [];
    el.addEventListener("blur", () => {
      const sample = () => {
        outlines.push(getComputedStyle(el).outline);
        if (outlines.length < 8) requestAnimationFrame(sample);
      };
      requestAnimationFrame(sample);
    }, { once: true });
    return outlines;
  });
  await second.click();
  assert.ok(await second.evaluate(el => el === document.activeElement));
  await first.page().waitForFunction(samples => samples.length === 8, frames);
  assert.deepEqual(await frames.jsonValue(), Array(8).fill(restingOutline), "the previous switch must not flash an outline");
  await frames.dispose();
}

async function run() {
  const { createServer } = await import("vite");
  const server = await createServer({ root, configFile: path.join(root, "vite.config.ts"), logLevel: "error",
    cacheDir: path.join(root, "node_modules/.vite/web-search-settings"), optimizeDeps: { entries: [path.join(output, "index.html")] },
    server: { host: "127.0.0.1", port: 1435, strictPort: true, watch: null },
    plugins: [{ name: "search-ipc-fixture", enforce: "pre", transform(source, id) {
      id = id.replace(/\\/g, "/");
      if (id.endsWith("/src/harnessModelsApi.ts")) return source.replace(
        /import\s*\{\s*invoke\s*\}\s*from\s*["'][^"']+["'];?/,
        "const invoke = (...args) => window.__searchFixture.invoke(...args);");
      if (!id.endsWith("/src/api.ts")) return null;
      const ast = ts.createSourceFile(id, source, ts.ScriptTarget.Latest, true);
      const fn = ast.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === "getInvoke");
      return source.slice(0, fn.body.getStart(ast)) + "{return (...args) => window.__searchFixture.invoke(...args);}" + source.slice(fn.body.end);
    }}],
  });
  let browser;
  try {
    await server.listen();
    const executablePath = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].filter(Boolean)
      .map(directory => path.join(directory, "Microsoft/Edge/Application/msedge.exe")).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport: { width: 1280, height: 1000 }, colorScheme: "dark" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto("http://127.0.0.1:1435/target/web-search-settings/index.html", { waitUntil: "networkidle" });
    const row = id => page.locator('[data-search-engine="' + id + '"]');
    const light = (id, color) => row(id).locator('[data-search-status="' + id + '"].bg-' + color + '-500').waitFor();
    const order = () => page.locator("[data-search-engine]").evaluateAll(rows => rows.map(node => node.dataset.searchEngine));
    const equalRows = async () => {
      const heights = await page.locator("[data-search-engine]").evaluateAll(rows => rows.map(node => node.offsetHeight));
      assert.deepEqual(heights, [58,58,58,58], "all search engines stay at the same height");
    };
    const saved = expected => page.waitForFunction(expected => window.__searchFixture.writes.length === expected, expected);
    const toggle = row("deepseek").getByRole("switch");
    for (const language of require("./test-i18n.cjs").browserLanguages) {
      const messages = require(`../src/locales/${language}.json`).advancedConfig;
      await page.evaluate(async lng => (await import('/src/i18n.ts')).default.changeLanguage(lng).then(() => null), language);
      await row("deepseek").getByText(messages.test, { exact: true }).waitFor();
      await page.getByText(messages.catalog, { exact: true }).first().waitFor();
      await page.getByText(messages.catalogHint.replace("{{tag}}", "<available-skills>"), { exact: true }).first().waitFor();
    }
    assert.equal(await toggle.getAttribute("aria-checked"), "true");
    await equalRows();
    assert.equal(await toggle.innerText(), "", "switch must not display a misleading action label");
    const anySearch = row("anysearch").getByRole("switch");
    await checkSwitchBlur(anySearch, toggle); // A on, B off
    await checkSwitchBlur(anySearch, toggle); // Restore both and check A off, B on.
    await saved(4);
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    assert.ok(await toggle.evaluate(el => el.matches(":focus-visible") && parseFloat(getComputedStyle(el).opacity) < 1),
      "keyboard navigation still highlights the focused switch");
    await page.reload({ waitUntil: "networkidle" });
    await toggle.click(); await saved(1);
    assert.equal(await toggle.getAttribute("aria-checked"), "false");
    await page.evaluate(() => window.__searchFixture.show(false));
    await row("deepseek").waitFor({ state: "hidden" });
    await page.evaluate(() => window.__searchFixture.show(true));
    await row("deepseek").waitFor();
    await page.locator("[data-web-search-engines]").evaluate(async list => {
      for (let i = 0; i < 12; i++) {
        const bounds = list.getBoundingClientRect();
        for (const item of list.querySelectorAll("[data-search-engine]")) {
          const rect = item.getBoundingClientRect();
          if (rect.left < bounds.left || rect.right > bounds.right || rect.top < bounds.top ||
              rect.bottom > bounds.bottom || Math.abs(rect.width - item.offsetWidth) > 1) {
            throw new Error("Reopening settings must not animate rows from the hidden layout");
          }
        }
        await new Promise(requestAnimationFrame);
      }
    });
    assert.equal(await toggle.getAttribute("aria-checked"), "false");
    await toggle.click(); await saved(2);

    const handle = row("duckduckgo").getByRole("button", { name: "拖动调整DuckDuckGo优先级" });
    await handle.scrollIntoViewIfNeeded();
    const from = await handle.boundingBox(), to = await row("deepseek").boundingBox();
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x + 65, to.y + 30, { steps: 20 });
    assert.equal(await row("duckduckgo").getAttribute("data-lifted"), "true");
    assert.deepEqual(await order(), ["duckduckgo", "deepseek", "anysearch", "searxng"]);
    assert.equal(await page.evaluate(() => window.__searchFixture.writes.length), 2);
    await page.mouse.up(); await saved(3);
    assert.deepEqual(await order(), ["duckduckgo", "deepseek", "anysearch", "searxng"]);
    await page.reload({ waitUntil: "networkidle" });
    assert.deepEqual(await order(), ["duckduckgo", "deepseek", "anysearch", "searxng"]);
    await row("duckduckgo").getByRole("button", { name: "拖动调整DuckDuckGo优先级" }).focus();
    await page.keyboard.press("ArrowDown"); await saved(1);
    assert.deepEqual(await order(), ["deepseek", "duckduckgo", "anysearch", "searxng"]);
    assert.ok(await handle.evaluate(el => el === document.activeElement));
    await page.waitForTimeout(350);

    // Releasing outside the list cancels a drag without publishing a write.
    const cancelHandle = row("duckduckgo").getByRole("button", { name: "拖动调整DuckDuckGo优先级" });
    await cancelHandle.scrollIntoViewIfNeeded();
    const cancelFrom = await cancelHandle.boundingBox();
    await page.mouse.move(cancelFrom.x + 12, cancelFrom.y + 12); await page.mouse.down();
    await page.mouse.move(5, 5, { steps: 10 }); await page.mouse.up();
    assert.equal(await page.evaluate(() => window.__searchFixture.writes.length), 1);

    // Real Chromium touch input exercises pointer capture and pointercancel,
    // rather than dispatching a synthetic HTML drop event.
    const cdp = await page.context().newCDPSession(page);
    const touch = (type, point) => cdp.send("Input.dispatchTouchEvent", {
      type, touchPoints: point ? [{ x: point.x, y: point.y, id: 1 }] : [],
    });
    const touchHandle = row("deepseek").getByRole("button", { name: "拖动调整DeepSeek Search优先级" });
    await touchHandle.scrollIntoViewIfNeeded();
    const touchFrom = await touchHandle.boundingBox(), touchTo = await row("duckduckgo").boundingBox();
    await touch("touchStart", { x: touchFrom.x + 12, y: touchFrom.y + 12 });
    await touch("touchMove", { x: touchTo.x + 65, y: touchTo.y + 30 });
    await touch("touchEnd"); await saved(2);
    assert.deepEqual(await order(), ["duckduckgo", "deepseek", "anysearch", "searxng"]);
    await page.waitForTimeout(350);
    const cancelledFrom = await touchHandle.boundingBox(), cancelledTo = await row("duckduckgo").boundingBox();
    await touch("touchStart", { x: cancelledFrom.x + 12, y: cancelledFrom.y + 12 });
    await touch("touchMove", { x: cancelledTo.x + 65, y: cancelledTo.y + 30 });
    await touch("touchCancel");
    assert.equal(await page.evaluate(() => window.__searchFixture.writes.length), 2);
    assert.deepEqual(await order(), ["duckduckgo", "deepseek", "anysearch", "searxng"]);
    await cdp.detach();

    await page.evaluate(() => { window.__searchFixture.failNextSave = true; });
    await toggle.click();
    await page.getByText(/web_search 设置保存失败.*synthetic database write rejected/).waitFor();
    assert.equal(await toggle.getAttribute("aria-checked"), "true", "failed toggle must roll back");
    await row("duckduckgo").getByRole("button", { name: "测试", exact: true }).click();
    await light("duckduckgo", "green");
    await page.evaluate(() => { window.__searchFixture.failNextTest = true; });
    await row("duckduckgo").getByRole("button", { name: "测试", exact: true }).click();
    await light("duckduckgo", "red");
    const testCount = await page.evaluate(() => window.__searchFixture.tests.length);
    const searxngTest = row("searxng").getByRole("button", { name: "测试", exact: true });
    assert.equal(await searxngTest.isEnabled(), true);
    await searxngTest.click();
    await page.getByText("请输入支持 JSON 搜索的 SearXNG 实例地址。", {exact:true}).last().waitFor();
    await row("anysearch").getByRole("button", { name: "测试", exact: true }).click();
    await page.getByText("请先开启 AnySearch 搜索引擎。", {exact:true}).waitFor();
    assert.equal(await page.evaluate(() => window.__searchFixture.tests.length), testCount, "incomplete config must provide feedback without dispatching a search");
    assert.deepEqual(errors, []);
    await page.locator("[data-web-search-engines]").screenshot({ path: path.join(output, "error-states.png") });
    await page.evaluate(() => { window.__searchFixture.failNextTest = false; });
    await row("anysearch").getByRole("switch").click(); await saved(3);
    // Closing panels remain mounted during their exit animation.
    const popup = page.locator('[data-slot="popover-content"][data-open]:visible');
    const configure = async (id, name) => {
      const trigger = row(id).getByRole("button", {name:`配置 ${name}`,exact:true});
      await trigger.click();
      await popup.locator("input").waitFor();
      // The liquid reveal transforms the panel from the trigger until it settles.
      await page.locator('[data-slot="popover-content"][data-open]:not([data-liquid-motion])').waitFor();
      await equalRows();
      const anchor = await trigger.boundingBox();
      const box = await popup.boundingBox();
      const field = await popup.locator("input").boundingBox();
      const caption = await popup.locator("label").boundingBox();
      assert.ok(caption.x + caption.width <= field.x && Math.abs(caption.y + caption.height/2 - field.y - field.height/2) < 2,
        `${name} label and input should share one row`);
      assert.ok(box.height <= 64, `${name} should be a compact single-line editor`);
      assert.ok(Math.min(Math.abs(box.y - anchor.y - anchor.height), Math.abs(anchor.y - box.y - box.height)) <= 10,
        `${name} panel must open next to its trigger`);
      assert.ok(box.x <= anchor.x + anchor.width && box.x + box.width >= anchor.x);
      assert.ok(await popup.evaluate(el=> el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().left >= 0 && el.getBoundingClientRect().right <= innerWidth));
    };
    await equalRows();
    assert.equal(await page.locator("[data-web-search-engines] input").count(),0);
    assert.equal(await page.evaluate(() => window.__searchFixture.settings.engines.find(engine => engine.id === "anysearch").base_url), "https://api.anysearch.com", "hiding the endpoint must preserve the saved value");
    await row("anysearch").getByRole("button", {name:"测试", exact:true}).click();
    await page.getByText("请输入 AnySearch API Key，失焦后自动保存，也可直接点击测试。", {exact:true}).last().waitFor();
    await configure("anysearch","AnySearch");
    assert.equal(await popup.locator('input[type="url"]').count(), 0);
    const key = popup.getByLabel("AnySearch API Key", {exact:true});
    await key.fill("synthetic-browser-credential");
    await row("anysearch").getByRole("button", {name:"测试", exact:true}).click();
    await light("anysearch", "green");
    assert.equal(await page.evaluate(() => window.__searchFixture.hasKey), true);
    await page.evaluate(() => {window.__openedUrls=[]; window.open=(url)=>{window.__openedUrls.push(url); return null;};});
    await configure("anysearch","AnySearch");
    await popup.getByRole("button", {name:"访问 AnySearch 官网"}).click();
    await page.keyboard.press("Escape");
    await popup.waitFor({state:"hidden"});
    assert.deepEqual(await page.evaluate(() => window.__openedUrls), ["https://www.anysearch.com/"]);
    const dot = row("deepseek").locator('[data-search-status="deepseek"]');
    assert.equal(await dot.evaluate(node => node.closest("button")), null, "status light must be independent of the information trigger");
    await dot.hover();
    await page.waitForTimeout(450);
    assert.equal(await page.locator('[data-slot="hover-card-content"]').isVisible(), false, "hovering the light must not open configuration info");
    const info = row("deepseek").getByRole("button", {name:"DeepSeek Search配置信息"});
    await row("deepseek").getByRole("button", {name:"拖动调整DeepSeek Search优先级"}).focus();
    await page.keyboard.press("Tab");
    assert.equal(await info.evaluate(node => node === document.activeElement), true);
    await page.getByText("请在「模型」设置中启用 DeepSeek 官方供应商并配置 API Key。", {exact:true}).waitFor();
    await page.screenshot({path:path.join(output,"status-info.png")});
    await page.keyboard.press("Tab");
    await info.hover();
    await page.getByText("请在「模型」设置中启用 DeepSeek 官方供应商并配置 API Key。", {exact:true}).waitFor();
    await configure("anysearch","AnySearch");
    await popup.getByRole("button", {name:"清除", exact:true}).click();
    await key.fill("synthetic-browser-replacement"); await key.blur();
    await page.waitForFunction(() => window.__searchFixture.hasKey);
    await row("duckduckgo").getByRole("button", { name: "测试", exact: true }).click();
    await light("duckduckgo", "green");
    await configure("searxng","SearXNG");
    await popup.screenshot({path:path.join(output,"searxng-panel.png")});
    await popup.getByLabel("SearXNG实例地址").fill("https://search.fixture.example"); await saved(4);
    await row("searxng").getByRole("button", {name:"测试",exact:true}).click();
    await light("searxng", "green");
    await page.evaluate(() => { window.__searchFixture.failNextTest = true; });
    await row("duckduckgo").getByRole("button", { name: "测试", exact: true }).click();
    await light("duckduckgo", "red");
    await page.reload({ waitUntil: "networkidle" });
    await light("searxng", "green");
    await light("duckduckgo", "red");
    assert.equal(await page.evaluate(() => window.__searchFixture.tests.length), 0, "reload restores outcomes without dispatching tests");
    await row("searxng").getByRole("button", {name:"SearXNG配置信息"}).focus();
    await page.getByText("最近测试通过", {exact:true}).waitFor();
    await page.getByText(/^测试时间：/).waitFor();
    await row("searxng").getByRole("button", {name:"测试",exact:true}).focus();
    // The newly focused Test button can show its own hint.
    await page.getByText("最近测试通过", {exact:true}).waitFor({state:"hidden"});
    await equalRows();
    await page.locator("[data-web-search-engines]").screenshot({ path: path.join(output, "settings.png") });
    await page.emulateMedia({colorScheme:"light",reducedMotion:"reduce"});
    await page.setViewportSize({width:560,height:1000});
    await equalRows();
    await configure("anysearch","AnySearch");
    await popup.screenshot({path:path.join(output,"key-panel.png")});
    await page.keyboard.press("Escape");
    await configure("searxng","SearXNG");
    assert.equal(await popup.getByLabel("SearXNG实例地址").inputValue(),"https://search.fixture.example");
    await page.keyboard.press("Escape");
    await popup.waitFor({state:"hidden"});
    await page.locator("[data-web-search-engines]").screenshot({ path: path.join(output, "settings-narrow.png") });
    assert.equal(await page.locator('[data-web-search-engines]').evaluate(list => list.scrollWidth <= list.clientWidth), true, "settings must fit a narrow panel");
    fs.writeFileSync(path.join(output, "result.json"), JSON.stringify({
      ok: true, order: await order(), errors,
      checks: ["strict IPC save", "switch state", "no outline flash after switch blur", "keyboard switch focus", "mouse drag", "reload persistence", "keyboard sort", "outside-drop cancellation", "touch drag", "pointercancel", "save rollback and error", "engine test result", "persisted green/red lights after reload without new requests", "persisted test timestamp", "clickable disabled/incomplete engine feedback", "AnySearch key save/test/clear", "hidden AnySearch endpoint", "official site opener", "keyboard status info", "narrow layout"],
    }, null, 2));
    console.log("PASS: search settings IPC, switches, pointer sorting, reload, cancellation and error states. Evidence: " + output);
  } finally {
    if (browser) await browser.close();
    await server.close();
  }
}
run().catch(error => { console.error(error); process.exitCode = 1; });
