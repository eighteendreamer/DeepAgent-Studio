// Run against the desktop Vite server with a synthetic project and held IPC calls.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function main() {
  const base = process.env.PROJECT_MAP_TEST_URL || "http://localhost:1420";
  const output = path.resolve(__dirname, "../target/project-map-empty");
  fs.mkdirSync(output, { recursive: true });
  const mainModule = await (await fetch(`${base}/src/main.tsx`)).text();
  const react = /from "([^"]+\/react\.js[^"]*)"/.exec(mainModule)?.[1];
  const dom = /from "([^"]+\/react-dom_client\.js[^"]*)"/.exec(mainModule)?.[1];
  assert.ok(react && dom, "Start the desktop Vite server first");
  const browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const page = await browser.newPage({ viewport: { width: 520, height: 720 }, colorScheme: "dark" });
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", error => { errors.push(error.message); console.error(error); });
    await page.route("**/__project-map-empty", route => route.fulfill({
      contentType: "text/html; charset=utf-8", body: `<!doctype html><div id="root" style="height:100vh"></div>
        <script type="module">
          import runtime from '/@react-refresh';
          runtime.injectIntoGlobalHook(window);
          window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => type => type;
          window.__vite_plugin_react_preamble_installed__ = true;
        </script><script type="module">
          import React from ${JSON.stringify(react)};
          import ReactDOM from ${JSON.stringify(dom)};
          import '/src/styles.css';
          import i18n from '/src/i18n';
          window.setLanguage = language => i18n.changeLanguage(language).then(() => {});
          import '/src/theme/themeBackground.css';
          import { bootstrapTheme } from '/src/theme/themeBootstrap.ts';
          import { ProjectMapPanel } from '/src/components/project-map/ProjectMapPanel.tsx';
          bootstrapTheme();
          window.refreshes = [];
          window.__TAURI_INTERNALS__ = { async invoke(cmd, args) {
            switch (cmd) {
              case "project_map_overview":
                if (!window.statusCode) await new Promise(resolve => window.loaded = resolve);
                return {status:{status:window.statusCode, last_error:"测试加载失败"}, complex_nodes:[]};
              case "project_map_refresh_deep":
                window.refreshes.push(args.projectPath);
                await new Promise(resolve => window.generated = resolve);
                return {ok:true};
              case "project_map_graph":
                return {nodes:[{node_id:"module",name:"module.ts",node_type:"file",complexity:"moderate",summary:"Entry point"}],edges:[]};
              case "project_map_neighbors":
                return {imports:[], imported_by:[], calls:[], called_by:[], related:[]};
              default: throw Error(cmd);
            }
          }};
          ReactDOM.createRoot(document.getElementById("root")).render(
            React.createElement(ProjectMapPanel, {projectPath:"map-fixture"}));
        </script>`,
    }));
    await page.goto(`${base}/__project-map-empty`);
    const generate = page.getByRole("button", { name: "生成项目地图" });
    const refresh = page.getByRole("button", { name: "刷新" });
    await page.waitForFunction(() => !!window.loaded);
    assert.equal(await generate.count(), 0);
    await page.evaluate(() => { window.statusCode = "missing"; window.loaded(); });
    await page.getByText("未生成", { exact: true }).waitFor();
    assert.equal(await generate.count(), 1, await page.locator("body").innerText());
    await page.getByRole("heading", { name: "未找到项目地图" }).waitFor();
    await page.screenshot({ path: path.join(output, "dark.png"), animations: "disabled" });
    await page.setViewportSize({ width: 288, height: 480 });
    await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
    await page.evaluate(async () => (await import("/src/theme/themeBootstrap.ts")).bootstrapTheme());
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.screenshot({ path: path.join(output, "light.png"), animations: "disabled" });
    await generate.click();
    await page.waitForFunction(() => !!window.generated);
    assert.ok(await refresh.isDisabled());
    assert.ok(await page.getByRole("button", { name: /生成中/ }).isDisabled());
    await page.evaluate(() => { window.statusCode = "failed"; window.generated(); delete window.generated; });
    await page.getByText("测试加载失败").waitFor();
    assert.equal(await page.getByText(/图中/).count(), 0);
    assert.equal(await generate.count(), 0);
    await refresh.click();
    await page.waitForFunction(() => !!window.generated);
    await page.evaluate(() => { window.statusCode = "ready"; window.generated(); });
    const canvas = page.locator(".project-map-view canvas");
    await canvas.waitFor();
    await page.setViewportSize({ width: 480, height: 740 });
    const pixel = () => canvas.evaluate(el => Array.from(el.getContext("2d")
      .getImageData(el.width / 2, el.height / 2, 1, 1).data));
    await page.getByRole("button", {name:"重置项目地图缩放"}).click();
    await page.mouse.move(1, 1);
    await page.waitForFunction(() => {
      const el = document.querySelector("canvas");
      return el.getContext("2d").getImageData(el.width / 2, el.height / 2, 1, 1).data[3] === 255;
    });
    const light = await pixel();
    await page.emulateMedia({ colorScheme: "dark" });
    await page.evaluate(async () => (await import("/src/theme/themeBootstrap.ts")).bootstrapTheme());
    await page.screenshot({ path: path.join(output, "graph-dark.png"), animations: "disabled" });
    assert.notDeepEqual(await pixel(), light, "canvas must repaint on theme change");
    await canvas.click();
    await page.getByText("当前节点信息").waitFor();
    await page.evaluate(() => {
      const context = document.querySelector("canvas").getContext("2d");
      const draw = context.fillText.bind(context);
      window.drawn = [];
      context.fillText = (text, ...args) => { window.drawn.push(text); draw(text, ...args); };
    });
    for (const language of require("./test-i18n.cjs").browserLanguages) {
      const labels = require(`../src/locales/${language}.json`).projectMap;
      await page.evaluate(lang => { window.drawn.length = 0; return window.setLanguage(lang); }, language);
      await page.getByText(labels.nodeInfo, { exact: true }).waitFor();
      await page.waitForFunction(text => window.drawn.includes(text), labels.type.file);
      await page.getByRole("button", { name: labels.resetZoom }).waitFor();
    }
    await page.evaluate(() => {
      const root = document.documentElement;
      root.classList.add("theme-custom-background");
      root.style.setProperty("--app-wallpaper-opacity", "1");
      root.style.setProperty("--app-wallpaper-base", "var(--theme-bg)");
      root.style.setProperty("--app-background-image", 'url("data:image/svg+xml,%3Csvg xmlns=%27http://www.w3.org/2000/svg%27 width=%27800%27 height=%27800%27%3E%3Crect width=%27800%27 height=%27800%27 fill=%27%23112d30%27/%3E%3Cpath d=%27M0 300L800 600V800H0Z%27 fill=%27%23172230%27/%3E%3C/svg%3E")');
    });
    assert.ok(await canvas.evaluate(el => {
      for (let node = el; node && node !== document.body; node = node.parentElement) {
        if (getComputedStyle(node).backgroundColor !== "rgba(0, 0, 0, 0)") return false;
      }
      return true;
    }), "wallpaper should remain visible through the graph");
    await page.screenshot({ path: path.join(output, "graph-wallpaper.png"), animations: "disabled" });
    assert.deepEqual(await page.evaluate(() => window.refreshes), ["map-fixture", "map-fixture"]);
    assert.deepEqual(errors, []);
    console.log("Project map empty state passed", output);
  } finally {
    await browser.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
