// Only the model bridge and the context updates are fixtures. Use the actual picker, storage and composer.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

(async () => {
  const { createServer } = await import("vite");
  const { default: react } = await import("@vitejs/plugin-react");
  const root = path.resolve(__dirname, "..");
  const out = path.join(root, "target/composer-garden");
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(
    path.join(out, "index.html"),
    `<!doctype html><html lang="zh"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="icon" href="data:,"><body><div id="root"></div><script type="module" src="./garden.jsx"></script></body></html>`,
  );
  fs.writeFileSync(
    path.join(out, "garden.jsx"),
    `
    import React, {useState} from "react";
    import {createRoot} from "react-dom/client";
    import "/src/styles.css";
    import "/src/components/settings/SettingsSurface.css";
    import "/src/components/ConversationWorkspace.css";
    import "/src/i18n.ts";
    import "/src/icons.ts";
    import {ThemeProvider} from "/src/theme/ThemeProvider.tsx";
    import {Composer} from "/src/components/Composer.tsx";
    import {AppearanceSettings} from "/src/components/settings/AppearanceSettings.tsx";
    function Preview() {
      const [draft,setDraft] = useState("");
      const [tokens, setTokens] = useState(17400);
      const [inspect, setInspect] = useState(false);
      window.setTokens = setTokens;
      window.inspect = setInspect;
      const contextUsage = { projected_request_tokens:tokens,estimated_prompt_tokens:321,context_window:1000000,
        last_request_prompt_tokens:17400,compaction_threshold:589800,cache_hit_tokens:0,cache_miss_tokens:17400,
        projection_source:"provider_calibrated",
        blocks:tokens===17400 ? [
          {kind:"tool_schemas",tokens:10530},{kind:"stable_prefix",tokens:3320},
          {kind:"dynamic_runtime",tokens:3512},{kind:"recent_conversation",tokens:38}
        ] : [] };
      return <main style={{maxWidth:840,margin:'auto',padding:20}}>
        <section className="settings-section" data-settings-category="appearance"><AppearanceSettings contextUsage={inspect ? contextUsage : null} /></section>
        <div id="chat" style={{marginTop:420,padding:'32px 8px'}}>
          <Composer submissionScope="garden-test" onSubmit={()=>{}} controls="full"
            value={draft} onChange={setDraft} placeholder="要求后续变更"
            onCompact={()=>window.compacted=(window.compacted??0)+1} contextUsage={tokens==null ? null : contextUsage} />
        </div>
      </main>
    }
    createRoot(document.getElementById('root')).render(<ThemeProvider><Preview/></ThemeProvider>);
  `,
  );
  const server = await createServer({
    root,
    configFile: false,
    logLevel: "error",
    cacheDir: path.join(root, "node_modules/.vite-composer-garden"),
    css: { postcss: root },
    server: { host: "127.0.0.1", port: 16638, watch: null },
    optimizeDeps: { entries: [path.join(out, "index.html")] },
    plugins: [react()],
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({
      headless: true,
      ...(process.env.UI_AUDIT_BROWSER
        ? { executablePath: process.env.UI_AUDIT_BROWSER }
        : { channel: process.platform === "win32" ? "msedge" : undefined }),
    });
    const page = await browser.newPage({
      viewport: { width: 1440, height: 1000 },
      reducedMotion: "reduce",
      colorScheme: "light",
    });
    const errors = [];
    page.on("pageerror", (e) => {
      errors.push(e.message);
      console.error(e.message);
    });
    page.on("console", (e) => {
      if (e.type() === "error" && !errors.includes(e.text())) errors.push(e.text());
    });
    page.setDefaultTimeout(9500);
    await page.route("**/src/hooks/useComposerModelSettings.ts*", (route) =>
      route.fulfill({
        contentType: "text/javascript",
        body: `
      const models=[{id:'sample',modelName:'gpt-6.3-astra',providerId:'local',providerLabel:'Local',label:'gpt-6.3-astra',thinkingLevels:['low','medium','high'],contextWindow:100000}];
      models.push({...models[0],id:"second",modelName:"deepseek",label:"DeepSeek",defaultThinking:"low"});
      const settings={selectedModel:'sample',modelOptions:models,activeModelOptions:models,selectedThinking:'medium',
        chooseModel(){throw Error("Preview persisted model")},chooseThinking(){throw Error("Preview persisted effort")}};
      export const useComposerModelSettings=()=>settings;`,
      }),
    );
    await page.route("**/src/components/composerPreferences.ts*", (route) =>
      route.fulfill({
        contentType: "text/javascript",
        body: `
      export const loadComposerPreferences=async()=>{};
      const prefs={ready:true,preferences:{long_text_protection:false,follow_up_behavior:'queue'}};
      export const useComposerPreferences=()=>prefs;`,
      }),
    );
    const url = server.resolvedUrls.local[0] + "target/composer-garden/index.html";
    await page.goto(url);
    const trigger = page.locator(".garden-trigger"),
      menu = page.locator(".garden-options");
    const live = page.locator("#chat [data-garden]");
    const options = menu.locator(".garden-swatches button");
    const button = (name) => page.getByRole("button", { name, exact: true });
    const stored = () =>
      page.evaluate(() => JSON.parse(localStorage.getItem("deepagent:theme:v2"))?.preferences.composerGarden);
    const visibleArt = async (el) =>
      el.evaluate((c) =>
        c
          .getContext("2d")
          .getImageData(0, 0, c.width, c.height)
          .data.some((a, i) => i % 4 === 3 && a > 0),
      );
    await trigger.waitFor();
    assert.equal(await live.count(), 0);
    await button("上下文 2%").waitFor();
    const preview = page.locator(".garden-preview");
    const trial = preview.locator("[data-model-label]");
    assert.equal(await trial.innerText(), "gpt-6.3-astra");
    await preview.locator("textarea").fill("本地试写");
    assert.ok(await preview.locator(".composer-send-btn").isDisabled());
    assert.ok(await preview.locator("[data-composer-tools-trigger]").isDisabled());
    await trial.click();
    await page.locator('[data-menu-item="second"]').waitFor();
    await page.screenshot({path:path.join(out,"preview-model.png"),animations:"disabled"});
    await page.locator('[data-menu-item="second"]').click();
    await trial.filter({hasText:"DeepSeek"}).waitFor();
    assert.equal(await page.locator("#chat [data-model-label]").innerText(), "gpt-6.3-astra");
    await page.keyboard.press("Escape");
    await page.reload();
    await trigger.waitFor();
    const dimensions = await trigger.evaluate(el => [el.offsetHeight, getComputedStyle(el).borderRadius]);
    assert.deepEqual(dimensions, [40, "12px"]);
    await trigger.click();
    await options.nth(5).waitFor();
    assert.equal(await options.count(), 6);
    for (let i = 0; i < 6; i++) {
      if (i) await trigger.click();
      await options.nth(i).click();
      const theme = ["meadow", "sakura", "lotus", "wheat", "maple", "plum"][i];
      await page.locator('.garden-preview canvas[data-garden="' + theme + '"][data-phase=idle]').waitFor();
      assert.equal(await stored(), theme);
      assert.ok(await visibleArt(page.locator(".garden-preview canvas")), theme + " preview");
      await live.scrollIntoViewIfNeeded();
      await page.locator('#chat canvas[data-garden="' + theme + '"][data-phase=idle]').waitFor();
      assert.ok(await visibleArt(live), theme + " renders a plant at 2%");
    }
    await trigger.click();
    await options.nth(2).click();
    await page.reload();
    await page.locator(".garden-preview [data-garden=lotus][data-phase=idle]").waitFor();
    await trigger.click();
    await options.nth(2).waitFor();
    assert.equal(await options.nth(2).getAttribute("aria-pressed"), "true");
    await page.waitForFunction(() =>
      [...document.querySelectorAll(".garden-swatches canvas")].every((c) => c.width !== 300),
    );
    for (const el of await menu.locator("canvas").all()) assert.ok(await visibleArt(el));
    await page.screenshot({ path: path.join(out, "picker.png"), animations: "disabled" });
    const capturePanel = async name => {
      const popup = await menu.boundingBox();
      const card = await page.locator('[data-appearance-part="frame"]').boundingBox();
      await page.screenshot({path:path.join(out, name),animations:"disabled",clip:{
        x:card.x - 12, y:popup.y - 18, width:card.width + 24, height:card.y + card.height - popup.y + 30,
      }});
    };
    await capturePanel("garden-light.png");
    await page.keyboard.press("Escape");
    await menu.waitFor({ state: "hidden" });
    const panel = page.locator("[data-context-panel]");
    const captureUsage = async (name) => {
      const box = await panel.locator("..").boundingBox();
      await page.screenshot({path:path.join(out,name + ".png"),animations:"disabled",clip:{
        x:box.x-24, y:box.y-22, width:box.width+48, height:box.height+48,
      }});
    };
    await page.evaluate(() => window.inspect(true));
    await preview.getByRole("button",{name:"上下文 2%"}).press("Enter");
    await panel.waitFor();
    await page.waitForFunction(() => document.activeElement?.innerText === "明细");
    assert.ok(await button("压缩").isDisabled());
    assert.deepEqual(await panel.locator("li").count(), 4);
    assert.ok(await panel.locator("dl").isHidden());
    await page.mouse.move(5,5);
    await captureUsage("context-keyboard");
    await page.keyboard.press("Enter");
    await panel.getByText("589.8k").waitFor();
    assert.deepEqual(await panel.locator("dd").allTextContents(), ["17.4k", "589.8k", "0%", "按上次用量校准"]);
    assert.deepEqual(await panel.locator("li span:last-child").allTextContents(), ["10.5k","3.3k","3.5k","38"]);
    await page.mouse.move(5,5);
    await button("收起").click();
    await page.keyboard.press("Escape");
    await panel.waitFor({state:"hidden"});
    await page.evaluate(() => window.inspect(false));
    const chatContext = page.locator("#chat").getByRole("button",{name:"上下文 2%"});
    const checkRingHover = async (action) => {
      const model = page.locator("#chat button:has(> [data-model-label])");
      await model.hover();
      const modelFill = await model.evaluate(button => getComputedStyle(button).backgroundColor);
      if (action === "click") await chatContext.click();
      else await chatContext.hover();
      await panel.waitFor();
      const state = await chatContext.evaluate(button => {
        const hit = getComputedStyle(button);
        const fill = getComputedStyle(button, "::before");
        const tools = button.closest(".composer-model-tools");
        const bounds = element => {
          const { top, bottom } = element.getBoundingClientRect();
          return [top, bottom, getComputedStyle(element).borderRadius];
        };
        const swatch = document.createElement("span").style;
        swatch.color = hit.getPropertyValue("--theme-text-secondary");
        return {
          open: button.matches(':hover[aria-expanded="true"]'),
          target: [hit.width, hit.height, hit.backgroundColor],
          feedback: [fill.width, fill.height, fill.borderRadius, fill.backgroundColor],
          ring: bounds(button),
          model: bounds(tools.querySelector("button:has(> [data-model-label])")),
          send: bounds(tools.querySelector(".composer-send-btn")),
          track: getComputedStyle(button.querySelector(".CircularProgressbar-trail")).stroke,
          secondary: swatch.color,
        };
      });
      assert.ok(state.open);
      assert.deepEqual(state.target, ["32px", "32px", "rgba(0, 0, 0, 0)"], "only the icon feedback layer paints the hover");
      assert.deepEqual(state.feedback.slice(0, 3), ["32px", "32px", "10px"]);
      assert.deepEqual(state.ring, state.model, "the context and model controls share both edges and corner radius");
      assert.deepEqual(state.ring, state.send, "the context and send controls share both edges and corner radius");
      assert.notEqual(state.feedback[3], "rgba(0, 0, 0, 0)");
      assert.equal(state.feedback[3], modelFill, "the context and model controls use the same hover fill");
      assert.equal(state.track, state.secondary, "the ring track remains visible against the hover fill");
    };
    await checkRingHover("click");
    const checkAnchor = async () => {
      const ring = await chatContext.boundingBox();
      const box = await panel.locator("..").boundingBox();
      const gap = ring.y - (box.y + box.height);
      assert.ok(Math.abs(gap - 6) <= 1, "expected 6px from the usage ring, got " + gap);
    };
    await checkAnchor();
    await page.mouse.move(5,5);
    await captureUsage("context-light");
    const segments = panel.getByRole("img");
    const hint = page.locator('[data-slot="hover-card-content"][data-hover-info-continuous]');
    const checkHint = async (target, value) => {
      await target.hover();
      await hint.getByText(value, {exact:true}).waitFor();
      assert.equal(await hint.count(), 1, "a single shared hint follows the pointer");
      assert.equal(await hint.getAttribute("data-spring-tone"), "hint");
    };
    assert.equal(await panel.locator("[title]").count(), 0);
    assert.equal(await segments.count(), 4);
    await checkHint(segments.first(), "工具定义 · 10,530 tokens");
    await checkHint(segments.nth(1), "系统提示 · 3,320 tokens");
    await checkHint(segments.nth(2), "动态环境 · 3,512 tokens");
    await checkHint(segments.last(), "最近对话 · 38 tokens");
    await checkHint(panel.locator("li").first(), "工具定义 · 10,530 tokens");
    await page.mouse.move(5,5);
    await hint.waitFor({state:"hidden"});
    await button("明细").focus();
    await page.keyboard.press("Shift+Tab");
    await hint.getByText("最近对话 · 38 tokens", {exact:true}).waitFor();
    await page.keyboard.press("Tab");
    await button("明细").click();
    await panel.getByText("589.8k").waitFor();
    assert.equal(await panel.evaluate(el => el.getAnimations({subtree:true}).filter(a => a.transitionProperty === "height").length), 0);
    await page.mouse.move(5,5);
    await captureUsage("context-expanded");
    await checkAnchor();
    await page.emulateMedia({reducedMotion:"no-preference"});
    const resize = async (label) => {
      const frames = await button(label).evaluate(async toggle => {
        const popup = toggle.closest('[data-slot="popover-content"]');
        const samples = [];
        const sample = () => {
          const {height,bottom} = popup.getBoundingClientRect();
          samples.push([Math.round(height), Math.round(bottom)]);
        };
        sample();
        toggle.click();
        const start = performance.now();
        do {
          // Positioning runs in ResizeObserver, after the animation frame callback.
          await new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 0)));
          sample();
        } while (performance.now() - start < 380);
        return samples;
      });
      const heights = frames.map(frame => frame[0]);
      const delta = heights.at(-1) - heights[0];
      assert.ok(label === "明细" ? delta > 0 : delta < 0, JSON.stringify(frames));
      assert.ok(new Set(heights).size >= 4, "height must transition: " + JSON.stringify(frames));
      assert.ok(frames.every(([,y]) => Math.abs(y - frames[0][1]) <= 2), "moving anchor: " + JSON.stringify(frames));
      console.log(label, heights[0], "→", heights.at(-1), "px,", new Set(heights).size, "distinct heights");
    };
    await resize("收起");
    await resize("明细");
    await page.emulateMedia({reducedMotion:"reduce"});
    await page.keyboard.press("Escape");
    await panel.waitFor({state:"hidden"});
    await trigger.scrollIntoViewIfNeeded();
    await trigger.press("Enter");
    await page.waitForFunction(() => document.activeElement?.getAttribute("aria-pressed") === "true");
    await page.keyboard.press("Escape");
    await menu.waitFor({ state: "hidden" });
    await button("深色").click();
    await page.waitForFunction(() => document.documentElement.classList.contains("dark"));
    await trigger.click();
    await options.nth(0).waitFor();
    await page.screenshot({ path: path.join(out, "dark.png"), animations: "disabled" });
    await capturePanel("garden-dark.png");
    await page.keyboard.press("Escape");
    await menu.waitFor({ state: "hidden" });
    await page.locator("#chat textarea").fill("保留草稿");
    await checkRingHover("hover");
    await checkHint(segments.first(), "工具定义 · 10,530 tokens");
    const surface = await panel.locator("..").boundingBox();
    const chat = await page.locator("#chat [data-message-composer-surface]").boundingBox();
    assert.ok(surface.y + surface.height > chat.y, "panel may overlay the composer");
    const tip = await hint.boundingBox();
    assert.ok(tip.y + tip.height <= surface.y, "hint leaves the usage total visible");
    await page.screenshot({path:path.join(out,"context-hover-dark.png"),animations:"disabled",clip:{
      x:chat.x-24, y:tip.y-24, width:chat.width+48, height:chat.y+chat.height-tip.y+48,
    }});
    await button("明细").click();
    await panel.getByText("上次实际输入").waitFor();
    await captureUsage("context-dark");
    await button("压缩").click();
    await panel.waitFor({state:"hidden"});
    assert.equal(await page.evaluate(() => window.compacted), 1);
    assert.equal(await page.locator("#chat textarea").inputValue(), "保留草稿");
    await button("浅色").click();
    for (const width of [375, 768, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await trigger.click();
      await options.nth(0).waitFor();
      await page.screenshot({ path: path.join(out, "width-" + width + ".png"), animations: "disabled" });
      const box = await menu.boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= width + 1, JSON.stringify(box));
      assert.ok(await preview.evaluate(el => el.scrollWidth <= el.clientWidth + 1), "preview fits " + width);
      assert.ok(await trial.isVisible());
      await page.keyboard.press("Escape");
      await menu.waitFor({ state: "hidden" });
      await trial.click();
      const modelMenu = preview.locator(".morph-menu-expanded");
      await modelMenu.waitFor();
      const bounds = await modelMenu.boundingBox();
      assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= width + 1, "model menu fits " + width);
      await preview.locator('[data-menu-item="second"]').click({trial:true});
      await page.keyboard.press("Escape");
      await modelMenu.waitFor({state:"hidden"});
    }
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.evaluate(() => window.setTokens(720000));
    await live.scrollIntoViewIfNeeded();
    await page.locator("#chat canvas[data-phase=grow]").waitFor();
    await page.locator("#chat canvas[data-phase=idle]").waitFor();
    await button("上下文 72%").waitFor();
    await page.locator("#chat").screenshot({ path: path.join(out, "chat.png") });
    const frame = () => live.evaluate((c) => c.toDataURL());
    const first = await frame();
    await live.hover({ position: { x: 90, y: 27 } });
    await page.mouse.move(690, 825, { steps: 6 });
    assert.ok(first !== (await frame()), "idle animation");
    await page.evaluate(() => window.setTokens(150000));
    await page.locator("#chat canvas[data-phase=back]").waitFor();
    await page.locator("#chat canvas[data-phase=idle]").waitFor();
    await button("上下文 15%").waitFor();
    await page.evaluate(() => window.setTokens(0));
    await page.locator("#chat canvas[data-phase=back]").waitFor();
    await live.waitFor({ state: "detached" });
    await page.evaluate(() => window.setTokens(150000));
    await live.waitFor();
    await trigger.click();
    await menu.locator(".garden-off").click();
    assert.equal(await stored(), "off");
    assert.equal(await live.count(), 0);
    await button("上下文 15%").click();
    await panel.getByText("上下文", { exact: true }).waitFor();
    await panel.getByText("其他上下文", { exact: true }).waitFor();
    await page.evaluate(() => window.setTokens(168500));
    await button("明细").click();
    const amount = panel.locator("li .context-detail-value");
    await amount.filter({hasText:"168.5k"}).waitFor();
    await page.waitForFunction(() => !document.querySelector("[data-context-panel]").getAnimations({subtree:true}).some(a => a.transitionProperty === "max-width"));
    assert.ok(await amount.evaluate(el => el.scrollWidth <= el.clientWidth + 1), "full counts stay readable");
    await page.reload();
    await trigger.waitFor();
    assert.equal(await live.count(), 0);
    for (const language of require("./test-i18n.cjs").browserLanguages) {
      const messages = require(`../src/locales/${language}.json`);
      await page.evaluate(async lng => {
        const { default: i18n } = await import("/src/i18n.ts");
        await i18n.changeLanguage(lng);
      }, language);
      await page.locator("#chat").getByRole("button", { name: messages.contextCapacity.context + " 2%", exact: true }).waitFor();
      assert.equal(await trigger.getAttribute("aria-label"), messages.composer.garden.title + " · " + messages.composer.garden.off);
    }
    assert.deepEqual(errors, []);
    console.log(
      "Passed: real model preview, isolated selection, context breakdown, compact action, 6 gardens, 3 widths, light/dark, motion and persistence.",
    );
  } finally {
    await browser?.close();
    await server.close();
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
