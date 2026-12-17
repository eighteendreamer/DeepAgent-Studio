// Run against a local desktop Vite server. Only the data transport is simulated.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");
const origin = "http://localhost:1420";
const output = path.resolve(__dirname, "../target/knowledge-graph");

async function countPixels(canvas) {
  return canvas.evaluate(element => {
    const gl = element.getContext("webgl2");
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => reject(new Error("no WebGL frame after pointer movement")), 2500);
      const draw = gl.drawElements;
      gl.drawElements = function(...args) {
        const result = draw.apply(this, args);
        gl.drawElements = draw;
        queueMicrotask(() => {
          const pixels = new Uint8Array(element.width * element.height * 4);
          gl.readPixels(0, 0, element.width, element.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
          let count = 0;
          for (let i = 3; i < pixels.length; i += 4) if (pixels[i]) count++;
          clearTimeout(timeout);
          resolve(count);
        });
        return result;
      };
      element.dispatchEvent(new PointerEvent("pointermove", { bubbles: true }));
    });
  });
}

async function test() {
  fs.mkdirSync(output, { recursive: true });
  const browser = await chromium.launch({ headless: true, channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const errors = [];
    page.on("pageerror", error => { errors.push(error.message); console.error(error.message); });
    page.setDefaultTimeout(30000);
    await page.route("**/*", async route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      if (url.pathname !== "/") return route.continue();
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><meta charset="utf-8">
        <div id="root" class="h-screen"></div><script type="module">
        import RefreshRuntime from "/@react-refresh";
        RefreshRuntime.injectIntoGlobalHook(window);
        window.$RefreshReg$=()=>{};
        window.$RefreshSig$=()=>type=>type;
        </script><script type="module">
        localStorage.setItem("i18nextLng","zh");
        import React from "/node_modules/.vite-desktop/deps/react.js";
        import client from "/node_modules/.vite-desktop/deps/react-dom_client.js";
        import "/src/i18n.ts";
        import "/src/icons.ts";
        import "/src/styles.css";
        import {ThemeProvider} from "/src/theme/ThemeProvider.tsx";
        import {KnowledgeView} from "/src/components/KnowledgeView.tsx";
        window.calls = [];
        const row = i => ({id:"note:"+i,title:"Example "+i,kind:"note",tags:["shared","topic-"+(i%6)],updated_at:0});
        const rows = (n,start=0) => Array.from({length:n},(_,i)=>row(i+start));
        window.__TAURI_INTERNALS__ = {invoke: async (cmd, args) => {
          if (cmd === "kb_summaries") {
            window.calls.push([cmd,args.graph]);
            if (args.graph) return {entries:rows(10000),total:10000,draft_count:0};
            return args.query ? {entries:rows(30),total:10000,draft_count:0} : {entries:rows(22),total:22,draft_count:0};
          }
          if (cmd === "kb_graph_page") {
            window.calls.push([cmd,args.scope.type,args.page]);
            const entries = args.scope.type === "all" ? [] : rows(64,64*args.page);
            return {entries,kinds:{note:10000},has_tags:true,scoped_total:10000,page:args.page,page_count:args.scope.type==="all"?1:157};
          }
          if(cmd === "kb_get") return {...row(0),id:args.id,body:"fixture",scope:"global"};
          return null;
        }};
        window.draws=0;
        window.fullDraws=[];
        const proto = WebGL2RenderingContext.prototype, draw=proto.drawElements;
        const arrays=proto.drawArrays;
        proto.drawArrays=function(...args) {
          if(this.canvas.closest("[data-full-graph]") && args[0]===this.POINTS) window.fullDraws.push(["points",args[2]]);
          return arrays.apply(this,args);
        };
        proto.drawElements=function(...args) {
          const result=draw.apply(this,args);
          if(this.canvas.closest(".knowledge-view"))window.draws++;
          if(this.canvas.closest("[data-full-graph]") && args[0]===this.LINES) window.fullDraws.push(["lines",args[1]/2]);
          return result;
        };
        client.createRoot(document.getElementById("root")).render(React.createElement(ThemeProvider,null,React.createElement(KnowledgeView)));
        </script>` });
    });
    await page.goto(origin);
    const modes = page.locator(".knowledge-modes button");
    const region = page.locator(".knowledge-view [role=region]:visible");
    await page.locator(".knowledge-list button").first().waitFor();
    await modes.last().click();
    await page.waitForFunction(() => window.draws > 0);
    const canvas = await region.locator("canvas").elementHandle();
    await modes.first().click();
    await page.waitForTimeout(320);
    const draws = await page.evaluate(() => window.draws);
    await page.waitForTimeout(180);
    assert.equal(await page.evaluate(() => window.draws), draws);
    await modes.last().click();
    await page.waitForFunction(n => window.draws > n, draws);
    assert.ok(await canvas.evaluate(el => el === document.querySelector(".knowledge-view canvas")));
    await region.press("ArrowLeft");
    assert.match(await region.locator("[aria-live]").textContent(), /^#/);
    await region.press("Enter");
    assert.equal(await page.getByRole("button", {name:"返回上一级"}).count(), 0);
    assert.equal(await page.locator('[data-slot="arc-drawer"]').count(), 0);
    assert.deepEqual(await page.evaluate(() => window.calls), [["kb_summaries", false]]);
    for (const width of [1280, 420]) {
      await page.setViewportSize({ width, height: 780 });
      await page.waitForTimeout(400);
      const before = await countPixels(canvas);
      await page.getByRole("button", { name: "放大", exact: true }).click();
      await page.waitForTimeout(300);
      const after = await countPixels(canvas);
      assert.ok(before > 20 && after > 20 && before !== after, `invalid pixels at ${width}: ${before}, ${after}`);
      await page.screenshot({ path: path.join(output, `graph-${width}.png`) });
      console.log("zoom pixels", width, before, after);
    }
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.locator(".knowledge-search input").fill("large");
    await page.getByText(/笔记 · 10000/).first().waitFor();
    await page.screenshot({ path: path.join(output, "overview.png") });
    await page.locator('[data-graph-mode=full]').click();
    await page.waitForFunction(() => window.fullDraws.length >= 2);
    assert.deepEqual(await page.evaluate(() => window.fullDraws.slice(0,2)), [["lines",20000],["points",10007]]);
    const full = page.locator("[data-full-graph]");
    await full.getByRole("button", {name:"放大", exact:true}).click();
    await full.getByText("140%").waitFor();
    await region.press("ArrowLeft");
    const tag = full.locator("[aria-live]");
    assert.match(await tag.textContent(), /^#/);
    await region.press("Space");
    assert.ok(await full.isVisible());
    const position = await tag.evaluate(el => ({
      x: parseFloat(el.style.left) - 8, y: parseFloat(el.style.top) - 8,
    }));
    await full.locator("canvas").hover({position});
    await page.waitForTimeout(100);
    assert.match(await tag.textContent(), /^#/);
    await page.mouse.down();
    await page.mouse.up();
    assert.ok(await full.isVisible());
    assert.equal(await page.locator('[data-slot="arc-drawer"]').count(), 0);
    assert.equal(await page.evaluate(() => window.calls.some(call => call[1] === "tag")), false);
    await full.getByRole("region").press("ArrowRight");
    await full.getByText("Example 0", {exact:true}).waitFor();
    await full.getByRole("region").press("Enter");
    await page.locator('[data-slot="arc-drawer"]').waitFor();
    await page.waitForFunction(() => document.querySelector('[data-slot="arc-drawer"]')?.contains(document.activeElement));
    await page.keyboard.press("Escape");
    await page.locator('[data-slot="arc-drawer"]').waitFor({state:"detached"});
    const fullCanvas = await full.locator("canvas").elementHandle();
    await page.locator('[data-graph-mode=groups]').click();
    await page.getByText(/笔记 · 10000/).first().waitFor();
    await full.waitFor({state:"hidden"});
    const paused = await page.evaluate(() => window.fullDraws.length);
    await page.waitForTimeout(150);
    assert.equal(await page.evaluate(() => window.fullDraws.length), paused);
    await page.locator('[data-graph-mode=full]').click();
    await page.waitForFunction(n => window.fullDraws.length > n, paused);
    assert.ok(await fullCanvas.evaluate(el => el === document.querySelector("[data-full-graph] canvas")));
    await full.getByText("140%").waitFor();
    await page.locator('[data-graph-mode=groups]').click();
    await page.getByText(/笔记 · 10000/).first().waitFor();
    await region.press("ArrowRight");
    await region.press("Enter");
    await page.getByText("1/157", { exact: true }).waitFor();
    await page.getByRole("button", { name: "下一页" }).click();
    await page.getByText("2/157", { exact: true }).waitFor();
    await page.locator(".knowledge-view [role=status]").waitFor({ state: "hidden" });
    await region.press("ArrowRight");
    await region.press("Enter");
    await page.locator('[data-slot="arc-drawer"]').waitFor();
    assert.deepEqual(await page.evaluate(() => window.calls.slice(1)), [
      ["kb_summaries", false], ["kb_graph_page", "all", 0], ["kb_summaries", true],
      ["kb_graph_page", "kind", 0], ["kb_graph_page", "kind", 1],
    ]);
    await page.keyboard.press("Escape");
    await page.locator('[data-slot="arc-drawer"]').waitFor({state:"detached"});
    await page.locator(".knowledge-search input").fill("");
    await full.waitFor({state:"detached"});
    assert.equal(await fullCanvas.evaluate(el => el.isConnected), false);
    assert.deepEqual(errors, []);
    console.log("PASS WebGL draw, pause, reuse, bounded overview, drill-down, second page and drawer");
  } finally {
    await browser.close();
  }
}
test().catch(error => { console.error(error); process.exitCode = 1; });
